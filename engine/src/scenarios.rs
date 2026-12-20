use std::error::Error;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::evidence::{append_evidence, GroundTruth, Headers, Record, Request, Response};

pub struct Scenario {
    pub name: &'static str,
    pub fault: &'static str,
    pub description: &'static str,
}

// The six upstream faults the demo target can inject. The database
// timeout lives on a different endpoint, so it gets its own wiring
// later instead of being squeezed into this list.
pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "upstream_timeout",
        fault: "timeout",
        description: "The upstream order service timed out",
    },
    Scenario {
        name: "upstream_error",
        fault: "error",
        description: "The upstream order service returned an error",
    },
    Scenario {
        name: "upstream_rate_limit",
        fault: "rate_limit",
        description: "The upstream order service rate limited the request",
    },
    Scenario {
        name: "upstream_bad_credentials",
        fault: "bad_credentials",
        description: "The upstream order service rejected the API key",
    },
    Scenario {
        name: "upstream_dns_failure",
        fault: "dns_failure",
        description: "The upstream order service could not be resolved",
    },
    Scenario {
        name: "upstream_slow",
        fault: "slow",
        description: "The upstream order service responded too slowly",
    },
];

pub fn scenario_by_name(name: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|scenario| scenario.name == name)
}

/// Run one scenario against a target and record what it answered.
/// The fault is known before the request goes out, so the response
/// can be checked against it later.
pub fn run_scenario(
    scenario: &Scenario,
    base_url: &str,
    evidence_path: &Path,
    style: &str,
    order_id: u64,
) -> Result<Record, Box<dyn Error>> {
    let path = format!("/orders/{order_id}");
    let headers = Headers {
        upstream_fault: scenario.fault.to_string(),
        error_style: style.to_string(),
    };

    // Whatever status the target answers with is the evidence, not
    // an error in the runner, so status codes must not turn into
    // Err here.
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let url = format!("{}{}", base_url.trim_end_matches('/'), path);
    let mut response = agent
        .get(&url)
        .header("X-Upstream-Fault", &headers.upstream_fault)
        .header("X-Error-Style", &headers.error_style)
        .call()?;
    let status_code = response.status().as_u16();
    let body = response.body_mut().read_to_string()?;

    let record = Record {
        scenario: scenario.name.to_string(),
        recorded_at: utc_now_iso(),
        ground_truth: GroundTruth {
            fault: scenario.fault.to_string(),
            description: scenario.description.to_string(),
        },
        request: Request {
            method: "GET".to_string(),
            path,
            headers,
        },
        response: Response { status_code, body },
    };
    append_evidence(evidence_path, &record)?;
    Ok(record)
}

pub fn run_upstream_timeout(
    base_url: &str,
    evidence_path: &Path,
    style: &str,
    order_id: u64,
) -> Result<Record, Box<dyn Error>> {
    run_scenario(&SCENARIOS[0], base_url, evidence_path, style, order_id)
}

// UTC timestamp in the same shape the Python runner writes
// (2026-12-18T16:56:43+00:00), without pulling in a date crate for
// one format string.
fn utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_iso(secs)
}

fn format_iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (hour, minute, second) = (day_secs / 3600, day_secs % 3600 / 60, day_secs % 60);

    // Days since the epoch to a calendar date, after Howard Hinnant's
    // civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}+00:00")
}

#[cfg(test)]
mod tests {
    use super::format_iso;

    #[test]
    fn timestamp_format_matches_the_python_runner() {
        assert_eq!(format_iso(0), "1970-01-01T00:00:00+00:00");
        // 2026-12-18T16:56:43Z
        assert_eq!(format_iso(1_797_613_003), "2026-12-18T16:56:43+00:00");
    }
}
