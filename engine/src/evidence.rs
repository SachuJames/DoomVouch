use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

// One JSON object per line, append-only. Older lines may be missing
// the claim, verdict, and recovery fields added later.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub scenario: String,
    pub recorded_at: String,
    pub ground_truth: GroundTruth,
    pub request: Request,
    pub response: Response,
    // Filled in once the claim has been judged and the fix replayed.
    // Older lines, and runs where extraction failed, simply leave
    // these out, so old evidence files still read back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<StoredClaim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<StoredRecovery>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredClaim {
    pub cause: String,
    pub fix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRecovery {
    pub fix: String,
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<u16>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroundTruth {
    pub fault: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Headers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Headers {
    // Only the fault header the scenario actually sent is recorded.
    #[serde(
        rename = "X-Upstream-Fault",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_fault: Option<String>,
    #[serde(
        rename = "X-Database-Fault",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub database_fault: Option<String>,
    #[serde(rename = "X-Error-Style")]
    pub error_style: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub status_code: u16,
    pub body: String,
}

pub fn append_evidence(path: &Path, record: &Record) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    // Append mode only. Earlier runs are evidence too, so a new run
    // must never rewrite what a previous one recorded.
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let line = serde_json::to_string(record).map_err(io::Error::other)?;
    writeln!(file, "{line}")
}

pub fn read_evidence(path: &Path) -> io::Result<Vec<Record>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path)?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(io::Error::other))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{read_evidence, StoredClaim, StoredRecovery};

    fn temp_path(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "doomvouch-evidence-{name}-{}.jsonl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn old_lines_without_a_verdict_still_read() {
        let path = temp_path("old");
        std::fs::write(&path, "{\"scenario\":\"upstream_timeout\",\"recorded_at\":\"2026-12-18T00:00:00+00:00\",\"ground_truth\":{\"fault\":\"timeout\",\"description\":\"\"},\"request\":{\"method\":\"GET\",\"path\":\"/orders/42\",\"headers\":{\"X-Upstream-Fault\":\"timeout\",\"X-Error-Style\":\"lying\"}},\"response\":{\"status_code\":401,\"body\":\"{}\"}}\n").unwrap();
        let saved = read_evidence(&path).unwrap();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].claim.is_none());
        assert!(saved[0].verdict.is_none());
        assert!(saved[0].recovery.is_none());
    }

    #[test]
    fn a_judged_run_keeps_its_recovery() {
        let path = temp_path("judged");
        let line = serde_json::json!({
            "scenario": "upstream_timeout",
            "recorded_at": "2026-12-24T00:00:00+00:00",
            "ground_truth": {"fault": "timeout", "description": ""},
            "request": {"method": "GET", "path": "/orders/42",
                        "headers": {"X-Upstream-Fault": "timeout", "X-Error-Style": "lying"}},
            "response": {"status_code": 401, "body": "{}"},
            "claim": {"cause": "AuthFailed", "fix": "CheckCredentials"},
            "verdict": "Misleading",
            "recovery": {"fix": "CheckCredentials", "outcome": "did not help",
                         "status_code": 401, "note": "resent the same request"}
        });
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let saved = read_evidence(&path).unwrap();
        let claim: &StoredClaim = saved[0].claim.as_ref().unwrap();
        assert_eq!(claim.cause, "AuthFailed");
        assert_eq!(saved[0].verdict.as_deref(), Some("Misleading"));
        let recovery: &StoredRecovery = saved[0].recovery.as_ref().unwrap();
        assert_eq!(recovery.outcome, "did not help");
        assert_eq!(recovery.status_code, Some(401));
    }
}
