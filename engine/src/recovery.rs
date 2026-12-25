use std::error::Error;
use std::fmt;
use std::time::Duration;

use crate::claim::Fix;
use crate::scenarios::Scenario;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Helped,
    DidNotHelp,
    NotReplayable,
}

impl fmt::Display for RecoveryOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            RecoveryOutcome::Helped => "helped",
            RecoveryOutcome::DidNotHelp => "did not help",
            RecoveryOutcome::NotReplayable => "not replayable here",
        };
        write!(f, "{name}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub fix: Fix,
    pub outcome: RecoveryOutcome,
    pub status_code: Option<u16>,
    pub note: String,
}

// Only fixes a caller can act on from their side get replayed, and
// only against the isolated demo target, with the fault still
// injected. Advice that needs an operator, a key rotation, a DNS
// change, a database check, or just waiting is reported as not
// replayable instead of guessed at. Nothing here ever runs against
// a system somebody depends on.
pub fn replay_fix(
    scenario: &Scenario,
    base_url: &str,
    style: &str,
    order_id: u64,
    fix: Fix,
) -> Result<Recovery, Box<dyn Error>> {
    let (replay_order_id, note) = match fix {
        Fix::CheckCredentials => (
            order_id,
            "resent the same request, the demo takes no credentials to change",
        ),
        Fix::FixPayload => (
            order_id,
            "resent the same request, a GET here carries no body to fix",
        ),
        Fix::CheckResource => (order_id + 1, "asked for a different order instead"),
        Fix::CheckNetwork => (order_id, "resent the same request as it was"),
        Fix::RetryImmediately => (order_id, "retried at once, as advised"),
        _ => {
            return Ok(Recovery {
                fix,
                outcome: RecoveryOutcome::NotReplayable,
                status_code: None,
                note: "this fix cannot be replayed from the caller side".to_string(),
            });
        }
    };

    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let url = format!(
        "{}/orders/{}{}",
        base_url.trim_end_matches('/'),
        replay_order_id,
        scenario.path_suffix
    );
    let response = agent
        .get(&url)
        .header(scenario.fault_header, scenario.fault)
        .header("X-Error-Style", style)
        .call()?;
    let status_code = response.status().as_u16();

    Ok(Recovery {
        fix,
        outcome: if (200..300).contains(&status_code) {
            RecoveryOutcome::Helped
        } else {
            RecoveryOutcome::DidNotHelp
        },
        status_code: Some(status_code),
        note: format!("{note}, fault still injected, target answered {status_code}"),
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::{replay_fix, RecoveryOutcome};
    use crate::claim::Fix;
    use crate::scenarios::scenario_by_name;

    // Answers one request with the given status, the way the demo
    // target would while the fault is still injected.
    fn stub_target(status: u16) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let mut text = String::new();
            while !text.contains("\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                text.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            assert!(
                text.to_lowercase().contains("x-upstream-fault: timeout"),
                "replay should keep the fault injected: {text}"
            );
            let body = r#"{"detail":"still broken"}"#;
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        format!("http://{addr}")
    }

    #[test]
    fn credential_advice_does_not_fix_a_timeout() {
        let base = stub_target(401);
        let scenario = scenario_by_name("upstream_timeout").unwrap();
        let recovery = replay_fix(scenario, &base, "lying", 42, Fix::CheckCredentials).unwrap();
        assert_eq!(recovery.outcome, RecoveryOutcome::DidNotHelp);
        assert_eq!(recovery.status_code, Some(401));
    }

    #[test]
    fn a_replay_that_gets_through_counts_as_helped() {
        let base = stub_target(200);
        let scenario = scenario_by_name("upstream_timeout").unwrap();
        let recovery = replay_fix(scenario, &base, "lying", 42, Fix::RetryImmediately).unwrap();
        assert_eq!(recovery.outcome, RecoveryOutcome::Helped);
        assert_eq!(recovery.status_code, Some(200));
    }

    #[test]
    fn operator_fixes_are_not_replayed_or_guessed() {
        // Nothing is listening at this address, so a replay attempt
        // would error. Coming back clean proves no request went out.
        let scenario = scenario_by_name("upstream_rate_limit").unwrap();
        for fix in [Fix::Wait, Fix::RotateKey, Fix::CheckDns, Fix::Unknown] {
            let recovery = replay_fix(scenario, "http://127.0.0.1:1", "honest", 42, fix).unwrap();
            assert_eq!(recovery.outcome, RecoveryOutcome::NotReplayable);
            assert_eq!(recovery.status_code, None);
        }
    }
}
