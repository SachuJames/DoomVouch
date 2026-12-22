use std::path::PathBuf;
use std::process::ExitCode;

use doomvouch_engine::provider::{judge_with, KeywordExtractor};
use doomvouch_engine::scenarios::{run_scenario, scenario_by_name, SCENARIOS};

fn main() -> ExitCode {
    let mut base_url = "http://localhost:8001".to_string();
    let mut style = "lying".to_string();
    let mut order_id: u64 = 42;
    let mut evidence = PathBuf::from("evidence.jsonl");
    let mut scenario_name = "upstream_timeout".to_string();
    let mut extractor_name = "keyword".to_string();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| match args.next() {
            Some(v) => v,
            None => {
                eprintln!("{name} needs a value");
                std::process::exit(2);
            }
        };
        match arg.as_str() {
            "--base-url" => base_url = value("--base-url"),
            "--style" => style = value("--style"),
            "--order-id" => {
                let raw = value("--order-id");
                order_id = raw.parse().unwrap_or_else(|_| {
                    eprintln!("--order-id must be a number, got {raw}");
                    std::process::exit(2);
                });
            }
            "--evidence" => evidence = PathBuf::from(value("--evidence")),
            "--scenario" => scenario_name = value("--scenario"),
            "--extractor" => extractor_name = value("--extractor"),
            "-h" | "--help" => {
                println!(
                    "usage: doomvouch [--scenario NAME] [--base-url URL] \
                     [--style honest|lying] [--order-id N] [--evidence PATH] \
                     [--extractor keyword]\n\
                     scenarios: upstream_timeout, upstream_error, \
                     upstream_rate_limit, upstream_bad_credentials, \
                     upstream_dns_failure, upstream_slow, \
                     database_timeout"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    if extractor_name != "keyword" {
        // The model extractor exists behind the provider trait, but
        // no backend is wired up yet, so say that instead of faking it.
        eprintln!("--extractor {extractor_name} is not available yet, only keyword");
        return ExitCode::from(2);
    }

    if style != "honest" && style != "lying" {
        eprintln!("--style must be honest or lying, got {style}");
        return ExitCode::from(2);
    }

    let Some(scenario) = scenario_by_name(&scenario_name) else {
        let names: Vec<&str> = SCENARIOS.iter().map(|s| s.name).collect();
        eprintln!(
            "unknown scenario: {scenario_name} (pick one of: {})",
            names.join(", ")
        );
        return ExitCode::from(2);
    };

    match run_scenario(scenario, &base_url, &evidence, &style, order_id) {
        Ok(record) => {
            let (claim, verdict) =
                judge_with(&KeywordExtractor, &record).expect("keyword extraction does not fail");
            println!(
                "{} ({style}): target answered {}, evidence appended to {}",
                record.scenario,
                record.response.status_code,
                evidence.display()
            );
            println!(
                "claim: {:?} / {:?}, verdict: {verdict}",
                claim.cause, claim.fix
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("scenario failed: {err}");
            ExitCode::FAILURE
        }
    }
}
