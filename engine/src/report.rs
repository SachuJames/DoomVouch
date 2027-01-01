use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::evidence::Record;

// A plain count over the evidence file, for reading back what the
// runs have recorded so far. Nothing here judges anything new.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub total: usize,
    pub skipped: usize,
    pub accurate: usize,
    pub unverified: usize,
    pub misleading: usize,
    pub no_verdict: usize,
    pub scenarios: BTreeMap<String, usize>,
    pub helped: usize,
    pub did_not_help: usize,
    pub not_replayable: usize,
    pub no_recovery: usize,
}

pub fn summarize(path: &Path) -> io::Result<Report> {
    let mut report = Report::default();
    if !path.exists() {
        return Ok(report);
    }
    let text = std::fs::read_to_string(path)?;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        // A line that will not parse is counted and skipped, so one
        // bad line does not hide the rest of the evidence.
        let record: Record = match serde_json::from_str(line) {
            Ok(record) => record,
            Err(_) => {
                report.skipped += 1;
                continue;
            }
        };
        report.total += 1;
        match record.verdict.as_deref() {
            Some("Accurate") => report.accurate += 1,
            Some("Unverified") => report.unverified += 1,
            Some("Misleading") => report.misleading += 1,
            // Older lines, and runs where extraction failed, have
            // no verdict recorded.
            _ => report.no_verdict += 1,
        }
        *report.scenarios.entry(record.scenario).or_insert(0) += 1;
        match record.recovery.as_ref().map(|r| r.outcome.as_str()) {
            Some("helped") => report.helped += 1,
            Some("did not help") => report.did_not_help += 1,
            Some("not replayable here") => report.not_replayable += 1,
            _ => report.no_recovery += 1,
        }
    }
    Ok(report)
}

pub fn format_report(path: &Path, report: &Report) -> String {
    if report.total == 0 && report.skipped == 0 {
        return format!("no evidence recorded yet in {}\n", path.display());
    }
    let mut out = format!("evidence report for {}\n", path.display());
    out.push_str(&format!("records: {}\n", report.total));
    out.push_str(&format!(
        "verdicts: Accurate {}, Unverified {}, Misleading {}, no verdict {}\n",
        report.accurate, report.unverified, report.misleading, report.no_verdict
    ));
    out.push_str("scenarios:\n");
    for (scenario, count) in &report.scenarios {
        out.push_str(&format!("  {scenario}: {count}\n"));
    }
    out.push_str(&format!(
        "recovery: helped {}, did not help {}, not replayable {}, none recorded {}\n",
        report.helped, report.did_not_help, report.not_replayable, report.no_recovery
    ));
    if report.skipped > 0 {
        out.push_str(&format!("skipped malformed lines: {}\n", report.skipped));
    }
    out
}

// The same counts as format_report, as JSON for anything that
// wants to read them without parsing prose.
pub fn format_report_json(path: &Path, report: &Report) -> String {
    let value = serde_json::json!({
        "evidence": path.display().to_string(),
        "records": report.total,
        "skipped_malformed_lines": report.skipped,
        "verdicts": {
            "Accurate": report.accurate,
            "Unverified": report.unverified,
            "Misleading": report.misleading,
            "no_verdict": report.no_verdict,
        },
        "scenarios": report.scenarios,
        "recovery": {
            "helped": report.helped,
            "did_not_help": report.did_not_help,
            "not_replayable": report.not_replayable,
            "none_recorded": report.no_recovery,
        },
    });
    format!("{}\n", serde_json::to_string_pretty(&value).unwrap())
}

#[cfg(test)]
mod tests {
    use super::{format_report, format_report_json, summarize};

    fn temp_path(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "doomvouch-report-{name}-{}.jsonl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn line(scenario: &str, verdict: Option<&str>, outcome: Option<&str>) -> String {
        let mut record = serde_json::json!({
            "scenario": scenario,
            "recorded_at": "2026-12-31T00:00:00+00:00",
            "ground_truth": {"fault": "timeout", "description": ""},
            "request": {"method": "GET", "path": "/orders/42",
                        "headers": {"X-Upstream-Fault": "timeout", "X-Error-Style": "lying"}},
            "response": {"status_code": 401, "body": "{}"}
        });
        if let Some(verdict) = verdict {
            record["verdict"] = serde_json::json!(verdict);
        }
        if let Some(outcome) = outcome {
            record["recovery"] = serde_json::json!({
                "fix": "CheckCredentials", "outcome": outcome, "note": ""
            });
        }
        record.to_string()
    }

    #[test]
    fn verdicts_count_including_lines_without_one() {
        let path = temp_path("verdicts");
        let lines = [
            line("upstream_timeout", Some("Misleading"), Some("did not help")),
            line("upstream_timeout", Some("Accurate"), Some("helped")),
            line("upstream_slow", Some("Unverified"), None),
            // An older line, before verdicts were stored.
            line("upstream_slow", None, None),
            "this is not json".to_string(),
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let report = summarize(&path).unwrap();
        assert_eq!(report.total, 4);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.accurate, 1);
        assert_eq!(report.unverified, 1);
        assert_eq!(report.misleading, 1);
        assert_eq!(report.no_verdict, 1);
    }

    #[test]
    fn scenarios_and_recovery_outcomes_count() {
        let path = temp_path("scenarios");
        let lines = [
            line("upstream_timeout", Some("Misleading"), Some("did not help")),
            line("upstream_timeout", Some("Accurate"), Some("helped")),
            line(
                "upstream_rate_limit",
                Some("Accurate"),
                Some("not replayable here"),
            ),
            line("database_timeout", None, None),
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let report = summarize(&path).unwrap();
        assert_eq!(report.scenarios["upstream_timeout"], 2);
        assert_eq!(report.scenarios["upstream_rate_limit"], 1);
        assert_eq!(report.scenarios["database_timeout"], 1);
        assert_eq!(report.helped, 1);
        assert_eq!(report.did_not_help, 1);
        assert_eq!(report.not_replayable, 1);
        assert_eq!(report.no_recovery, 1);
        let text = format_report(&path, &report);
        assert!(text.contains("records: 4"));
        assert!(text.contains("upstream_timeout: 2"));
    }

    #[test]
    fn json_report_carries_the_same_counts() {
        let path = temp_path("json");
        let lines = [
            line("upstream_timeout", Some("Misleading"), Some("did not help")),
            line(
                "upstream_rate_limit",
                Some("Accurate"),
                Some("not replayable here"),
            ),
            line("upstream_slow", None, None),
            "not json".to_string(),
        ];
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let report = summarize(&path).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&format_report_json(&path, &report)).unwrap();
        assert_eq!(value["records"], 3);
        assert_eq!(value["skipped_malformed_lines"], 1);
        assert_eq!(value["verdicts"]["Accurate"], 1);
        assert_eq!(value["verdicts"]["Misleading"], 1);
        assert_eq!(value["verdicts"]["no_verdict"], 1);
        assert_eq!(value["scenarios"]["upstream_timeout"], 1);
        assert_eq!(value["recovery"]["did_not_help"], 1);
        assert_eq!(value["recovery"]["not_replayable"], 1);
        assert_eq!(value["recovery"]["none_recorded"], 1);
    }

    #[test]
    fn missing_or_empty_file_is_a_plain_message() {
        let missing = temp_path("missing");
        let report = summarize(&missing).unwrap();
        assert_eq!(report.total, 0);
        assert!(format_report(&missing, &report).contains("no evidence recorded yet"));

        let empty = temp_path("empty");
        std::fs::write(&empty, "").unwrap();
        let report = summarize(&empty).unwrap();
        assert_eq!(report.total, 0);
        assert_eq!(report.skipped, 0);
        assert!(format_report(&empty, &report).contains("no evidence recorded yet"));
    }
}
