use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

// Same JSON shape the Python runner writes, so evidence files stay
// readable no matter which runner produced a line.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub scenario: String,
    pub recorded_at: String,
    pub ground_truth: GroundTruth,
    pub request: Request,
    pub response: Response,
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
