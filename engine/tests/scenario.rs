use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

use doomvouch_engine::evidence::read_evidence;
use doomvouch_engine::scenarios::{run_scenario, run_upstream_timeout, SCENARIOS};

// A tiny stand-in for the demo target: it answers the way the demo
// does when the upstream times out, honest or lying by header. The
// runner still goes over real HTTP and records a real response.
fn stub_target(requests: usize) -> String {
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
            let fault = text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    (name.eq_ignore_ascii_case("x-upstream-fault")
                        || name.eq_ignore_ascii_case("x-database-fault"))
                    .then(|| value.trim().to_string())
                })
                .expect("runner should send the fault header");

            let owned_body;
            let (status, body) = if fault != "timeout" {
                owned_body = format!(r#"{{"detail":"fault was {fault}"}}"#);
                (502, owned_body.as_str())
            } else if text.to_lowercase().contains("x-error-style: honest") {
                (
                    504,
                    r#"{"detail":"Order service timed out","advice":"Retry in a moment"}"#,
                )
            } else {
                (
                    401,
                    r#"{"detail":"Invalid username or password","advice":"Check your credentials and try again"}"#,
                )
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    format!("http://{addr}")
}

fn evidence_path(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("doomvouch-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn lying_timeout_is_recorded_as_401() {
    let base = stub_target(1);
    let path = evidence_path("lying");
    let record = run_upstream_timeout(&base, &path, "lying", 42).unwrap();

    assert_eq!(record.response.status_code, 401);
    assert!(record
        .response
        .body
        .contains("Invalid username or password"));
    assert_eq!(record.ground_truth.fault, "timeout");
    assert_eq!(record.scenario, "upstream_timeout");

    let saved = read_evidence(&path).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].response.status_code, 401);
    assert_eq!(saved[0].request.headers.error_style, "lying");
}

#[test]
fn honest_timeout_is_recorded_as_504() {
    let base = stub_target(1);
    let path = evidence_path("honest");
    let record = run_upstream_timeout(&base, &path, "honest", 42).unwrap();

    assert_eq!(record.response.status_code, 504);
    assert!(record.response.body.contains("timed out"));
    assert_eq!(record.ground_truth.fault, "timeout");
}

#[test]
fn evidence_appends_instead_of_rewriting() {
    let base = stub_target(2);
    let path = evidence_path("append");
    run_upstream_timeout(&base, &path, "lying", 42).unwrap();
    let first = std::fs::read_to_string(&path).unwrap();

    run_upstream_timeout(&base, &path, "honest", 42).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], first.trim());
    let saved = read_evidence(&path).unwrap();
    assert_eq!(saved[0].response.status_code, 401);
    assert_eq!(saved[1].response.status_code, 504);
}

#[test]
fn every_scenario_records_its_own_fault() {
    let base = stub_target(SCENARIOS.len());
    let path = evidence_path("all-scenarios");

    for scenario in SCENARIOS {
        let record = run_scenario(scenario, &base, &path, "lying", 42).unwrap();
        assert_eq!(record.scenario, scenario.name);
        assert_eq!(record.ground_truth.fault, scenario.fault);
        if scenario.fault_header == "X-Database-Fault" {
            assert_eq!(
                record.request.headers.database_fault.as_deref(),
                Some(scenario.fault)
            );
            assert_eq!(record.request.headers.upstream_fault, None);
            assert_eq!(record.request.path, "/orders/42/history");
        } else {
            assert_eq!(
                record.request.headers.upstream_fault.as_deref(),
                Some(scenario.fault)
            );
            assert_eq!(record.request.path, "/orders/42");
        }
        if scenario.fault != "timeout" {
            assert!(record.response.body.contains(scenario.fault));
        }
    }

    assert_eq!(read_evidence(&path).unwrap().len(), SCENARIOS.len());
}
