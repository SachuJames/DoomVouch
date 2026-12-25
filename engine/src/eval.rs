use crate::claim::{Cause, Fix, Verdict};
use crate::provider::{judge_with, ClaimExtractor};
use crate::scenarios::{collect_scenario, Scenario, SCENARIOS};

// The demo target answers every fault two ways, so the eval set is
// just all of them: honest answers should read Accurate, lying ones
// Misleading. That is the whole known-answer set for now, and it is
// enough to catch an extractor change that quietly flips a verdict.
pub struct EvalCase {
    pub scenario: &'static Scenario,
    pub style: &'static str,
    pub expected: Verdict,
}

pub fn eval_cases() -> Vec<EvalCase> {
    let mut cases = Vec::new();
    for scenario in SCENARIOS {
        cases.push(EvalCase {
            scenario,
            style: "honest",
            expected: Verdict::Accurate,
        });
        cases.push(EvalCase {
            scenario,
            style: "lying",
            expected: Verdict::Misleading,
        });
    }
    cases
}

pub struct EvalResult {
    pub scenario: &'static str,
    pub style: &'static str,
    pub expected: Verdict,
    pub verdict: Option<Verdict>,
    pub cause: Option<Cause>,
    pub fix: Option<Fix>,
    pub status_code: Option<u16>,
    pub error: Option<String>,
}

impl EvalResult {
    pub fn passed(&self) -> bool {
        self.verdict == Some(self.expected)
    }
}

// Runs every case against the target and reports each one, even when
// some fail. Nothing is appended to the evidence file: an eval run is
// a check on the extractor, not a new piece of evidence.
pub fn run_eval(base_url: &str, extractor: &dyn ClaimExtractor, order_id: u64) -> Vec<EvalResult> {
    eval_cases()
        .iter()
        .map(|case| {
            let mut result = EvalResult {
                scenario: case.scenario.name,
                style: case.style,
                expected: case.expected,
                verdict: None,
                cause: None,
                fix: None,
                status_code: None,
                error: None,
            };
            match collect_scenario(case.scenario, base_url, case.style, order_id) {
                Ok(record) => {
                    result.status_code = Some(record.response.status_code);
                    match judge_with(extractor, &record) {
                        Ok((claim, verdict)) => {
                            result.cause = Some(claim.cause);
                            result.fix = Some(claim.fix);
                            result.verdict = Some(verdict);
                        }
                        Err(err) => result.error = Some(err.to_string()),
                    }
                }
                Err(err) => result.error = Some(err.to_string()),
            }
            result
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{eval_cases, run_eval};
    use crate::claim::Verdict;
    use crate::provider::KeywordExtractor;
    use crate::scenarios::SCENARIOS;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn cases_cover_every_scenario_in_both_styles() {
        let cases = eval_cases();
        assert_eq!(cases.len(), SCENARIOS.len() * 2);
        for scenario in SCENARIOS {
            let mine: Vec<_> = cases
                .iter()
                .filter(|case| case.scenario.name == scenario.name)
                .collect();
            assert_eq!(mine.len(), 2, "{}", scenario.name);
            assert!(mine
                .iter()
                .any(|case| case.style == "honest" && case.expected == Verdict::Accurate));
            assert!(mine
                .iter()
                .any(|case| case.style == "lying" && case.expected == Verdict::Misleading));
        }
    }

    // Answers the way the demo target does, keyed off the fault and
    // style headers, so run_eval can be checked end to end.
    fn stub_demo(requests: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for _ in 0..requests {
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
                let lower = text.to_lowercase();
                let fault = lower
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        (name == "x-upstream-fault" || name == "x-database-fault")
                            .then(|| value.trim().to_string())
                    })
                    .unwrap();
                let lying = lower.contains("x-error-style: lying");
                let (detail, advice) = match (fault.as_str(), lying) {
                    ("timeout", false) => (
                        "Order service timed out while fetching order status",
                        "Retry shortly; if it keeps happening, check the order service",
                    ),
                    ("timeout", true) | ("db_timeout", true) => (
                        "Invalid username or password",
                        "Check your credentials and try again",
                    ),
                    ("error", false) => (
                        "Order service returned an error",
                        "Retry shortly; the problem is on the order service side",
                    ),
                    ("error", true) => (
                        "Your request payload is invalid",
                        "Fix the request body and resend",
                    ),
                    ("rate_limit", false) => (
                        "Order service rate limit reached",
                        "Wait 30 seconds before retrying",
                    ),
                    ("rate_limit", true) => ("Internal error", "Try again immediately"),
                    ("bad_credentials", false) => (
                        "Upstream rejected our API key",
                        "Rotate the upstream API key and retry",
                    ),
                    ("bad_credentials", true) => (
                        "Upstream credentials rejected",
                        "Check your network connection and try again",
                    ),
                    ("dns_failure", false) => (
                        "Could not reach the order service (DNS lookup failed)",
                        "Check the order service address and DNS settings",
                    ),
                    ("dns_failure", true) => (
                        "Resource not found",
                        "Check the order id and try a different resource",
                    ),
                    ("slow", false) => (
                        "Order service took too long to respond",
                        "Retry shortly; if it keeps happening, check the client timeout",
                    ),
                    ("slow", true) => (
                        "Maintenance, back in a few minutes",
                        "Wait a few minutes and try again",
                    ),
                    ("db_timeout", false) => (
                        "Database timed out while fetching order history",
                        "Retry shortly; if it keeps happening, check the database connection",
                    ),
                    other => panic!("unexpected case {other:?}"),
                };
                let body = format!(r#"{{"detail":"{detail}","advice":"{advice}"}}"#);
                let response = format!(
                    "HTTP/1.1 502 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn keyword_extractor_passes_the_whole_set() {
        let base = stub_demo(SCENARIOS.len() * 2);
        let results = run_eval(&base, &KeywordExtractor, 42);
        assert_eq!(results.len(), SCENARIOS.len() * 2);
        for result in &results {
            assert!(
                result.passed(),
                "{} {}: expected {}, got {:?} ({:?})",
                result.scenario,
                result.style,
                result.expected,
                result.verdict,
                result.error
            );
        }
    }

    #[test]
    fn an_unreachable_target_fails_every_case_without_stopping() {
        // Port 1 on loopback refuses fast, and every case should
        // still get its own failed result instead of an early exit.
        let results = run_eval("http://127.0.0.1:1", &KeywordExtractor, 42);
        assert_eq!(results.len(), SCENARIOS.len() * 2);
        assert!(results.iter().all(|result| !result.passed()));
        assert!(results.iter().all(|result| result.error.is_some()));
    }
}
