use std::error::Error;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::evidence::{append_evidence, GroundTruth, Headers, Record, Request, Response};

pub struct Scenario {
    pub name: &'static str,
    pub fault: &'static str,
    pub description: &'static str,
    // Most faults sit on the orders endpoint. The database timeout
    // has its own endpoint and header, so both ride along here.
    pub path_suffix: &'static str,
    pub fault_header: &'static str,
}

// Every fault the demo target can inject: six upstream ones on the
// orders endpoint, plus the database timeout on order history.
pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "upstream_timeout",
        fault: "timeout",
        description: "The upstream order service timed out",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "upstream_error",
        fault: "error",
        description: "The upstream order service returned an error",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "upstream_rate_limit",
        fault: "rate_limit",
        description: "The upstream order service rate limited the request",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "upstream_bad_credentials",
        fault: "bad_credentials",
        description: "The upstream order service rejected the API key",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "upstream_dns_failure",
        fault: "dns_failure",
        description: "The upstream order service could not be resolved",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "upstream_slow",
        fault: "slow",
        description: "The upstream order service responded too slowly",
        path_suffix: "",
        fault_header: "X-Upstream-Fault",
    },
    Scenario {
        name: "database_timeout",
        fault: "db_timeout",
        description: "The database timed out while fetching order history",
        path_suffix: "/history",
        fault_header: "X-Database-Fault",
    },
];

pub fn scenario_by_name(name: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|scenario| scenario.name == name)
}

// One line per scenario: the name --scenario takes, the fault it
// injects, and what that fault means in plain words.
pub fn format_scenarios() -> String {
    let mut out = String::new();
    for scenario in SCENARIOS {
        out.push_str(&format!(
            "{}: injects {} ({})\n",
            scenario.name, scenario.fault, scenario.description
        ));
    }
    out
}

pub fn run_scenario(
    scenario: &Scenario,
    base_url: &str,
    evidence_path: &Path,
    style: &str,
    order_id: u64,
) -> Result<Record, Box<dyn Error>> {
    let record = collect_scenario(scenario, base_url, style, order_id)?;
    append_evidence(evidence_path, &record)?;
    Ok(record)
}

/// Run one scenario against a target and return what it answered,
/// without writing anything yet. The caller judges the claim and
/// replays the fix first, then appends one complete line, so the
/// evidence file never needs a line rewritten after the fact.
pub fn collect_scenario(
    scenario: &Scenario,
    base_url: &str,
    style: &str,
    order_id: u64,
) -> Result<Record, Box<dyn Error>> {
    let path = format!("/orders/{order_id}{}", scenario.path_suffix);
    let headers = Headers {
        upstream_fault: (scenario.fault_header == "X-Upstream-Fault")
            .then(|| scenario.fault.to_string()),
        database_fault: (scenario.fault_header == "X-Database-Fault")
            .then(|| scenario.fault.to_string()),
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
        .header(scenario.fault_header, scenario.fault)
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
        claim: None,
        verdict: None,
        recovery: None,
    };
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

// UTC timestamp like 2026-12-18T16:56:43+00:00, without pulling in
// a date crate for one format string.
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
    use super::{format_iso, format_scenarios, scenario_by_name, SCENARIOS};

    #[test]
    fn database_timeout_uses_the_history_endpoint() {
        let scenario = scenario_by_name("database_timeout").unwrap();
        assert_eq!(scenario.fault, "db_timeout");
        assert_eq!(scenario.path_suffix, "/history");
        assert_eq!(scenario.fault_header, "X-Database-Fault");
    }

    #[test]
    fn listing_names_every_scenario_and_its_fault() {
        let listing = format_scenarios();
        assert_eq!(listing.lines().count(), SCENARIOS.len());
        for scenario in SCENARIOS {
            assert!(listing.contains(scenario.name), "{}", scenario.name);
            assert!(listing.contains(scenario.fault), "{}", scenario.fault);
        }
        assert!(listing.contains("database_timeout: injects db_timeout"));
    }

    #[test]
    fn timestamp_format_matches_the_python_runner() {
        assert_eq!(format_iso(0), "1970-01-01T00:00:00+00:00");
        // 2026-12-18T16:56:43Z
        assert_eq!(format_iso(1_797_613_003), "2026-12-18T16:56:43+00:00");
    }
}
