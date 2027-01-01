use std::path::PathBuf;
use std::process::ExitCode;

use doomvouch_engine::eval::run_eval;
use doomvouch_engine::evidence::{append_evidence, StoredClaim, StoredRecovery};
use doomvouch_engine::provider::{
    judge_with, ClaimExtractor, HttpModelProvider, KeywordExtractor, ModelExtractor,
};
use doomvouch_engine::recovery::replay_fix;
use doomvouch_engine::report::{format_report, format_report_json, summarize};
use doomvouch_engine::scenarios::{
    collect_scenario, format_scenarios, scenario_by_name, SCENARIOS,
};

fn main() -> ExitCode {
    let mut base_url = "http://localhost:8001".to_string();
    let mut style = "lying".to_string();
    let mut order_id: u64 = 42;
    let mut evidence = PathBuf::from("evidence.jsonl");
    let mut scenario_name = "upstream_timeout".to_string();
    let mut extractor_name = "keyword".to_string();
    let mut eval = false;
    let mut report = false;
    let mut all = false;
    let mut list = false;
    let mut json = false;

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
            "--eval" => eval = true,
            "--report" => report = true,
            "--all" => all = true,
            "--list" => list = true,
            "--json" => json = true,
            "-h" | "--help" => {
                println!(
                    "usage: doomvouch [--scenario NAME] [--base-url URL] \
                     [--style honest|lying] [--order-id N] [--evidence PATH] \
                     [--extractor keyword|model] [--eval] [--report [--json]] [--all] [--list]\n\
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

    if list {
        print!("{}", format_scenarios());
        return ExitCode::SUCCESS;
    }

    if json && !report {
        eprintln!("--json only works with --report");
        return ExitCode::from(2);
    }

    if report {
        return match summarize(&evidence) {
            Ok(summary) => {
                if json {
                    print!("{}", format_report_json(&evidence, &summary));
                } else {
                    print!("{}", format_report(&evidence, &summary));
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("could not read evidence: {err}");
                ExitCode::FAILURE
            }
        };
    }

    // Build the extractor before running anything, so a missing
    // model name or key fails here instead of after the evidence
    // line is already written.
    let extractor: Box<dyn ClaimExtractor> = match extractor_name.as_str() {
        "keyword" => Box::new(KeywordExtractor),
        "model" => match HttpModelProvider::from_env() {
            Ok(provider) => Box::new(ModelExtractor::new(provider)),
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(2);
            }
        },
        other => {
            eprintln!("--extractor must be keyword or model, got {other}");
            return ExitCode::from(2);
        }
    };

    if eval {
        let results = run_eval(&base_url, extractor.as_ref(), order_id);
        let mut passed = 0;
        for result in &results {
            if result.passed() {
                passed += 1;
            }
            match (&result.verdict, &result.error) {
                (Some(verdict), _) => println!(
                    "{} {}: expected {}, got {} ({:?} / {:?}, target answered {}) {}",
                    result.scenario,
                    result.style,
                    result.expected,
                    verdict,
                    result.cause.unwrap(),
                    result.fix.unwrap(),
                    result.status_code.unwrap(),
                    if result.passed() { "pass" } else { "FAIL" }
                ),
                (None, Some(err)) => println!(
                    "{} {}: expected {}, no verdict ({err}) FAIL",
                    result.scenario, result.style, result.expected
                ),
                (None, None) => println!(
                    "{} {}: expected {}, no verdict FAIL",
                    result.scenario, result.style, result.expected
                ),
            }
        }
        println!("eval: {passed}/{} passed", results.len());
        return if passed == results.len() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    if style != "honest" && style != "lying" {
        eprintln!("--style must be honest or lying, got {style}");
        return ExitCode::from(2);
    }

    if all {
        let mut code = ExitCode::SUCCESS;
        for scenario in SCENARIOS {
            if run_one(
                scenario,
                &base_url,
                &style,
                order_id,
                &evidence,
                extractor.as_ref(),
            ) != ExitCode::SUCCESS
            {
                code = ExitCode::FAILURE;
            }
        }
        return code;
    }

    let Some(scenario) = scenario_by_name(&scenario_name) else {
        let names: Vec<&str> = SCENARIOS.iter().map(|s| s.name).collect();
        eprintln!(
            "unknown scenario: {scenario_name} (pick one of: {})",
            names.join(", ")
        );
        return ExitCode::from(2);
    };

    run_one(
        scenario,
        &base_url,
        &style,
        order_id,
        &evidence,
        extractor.as_ref(),
    )
}

fn run_one(
    scenario: &doomvouch_engine::scenarios::Scenario,
    base_url: &str,
    style: &str,
    order_id: u64,
    evidence: &std::path::Path,
    extractor: &dyn ClaimExtractor,
) -> ExitCode {
    match collect_scenario(scenario, base_url, style, order_id) {
        Ok(mut record) => {
            println!(
                "{} ({style}): target answered {}",
                record.scenario, record.response.status_code
            );
            let mut code = ExitCode::SUCCESS;
            match judge_with(extractor, &record) {
                Ok((claim, verdict)) => {
                    println!(
                        "claim: {:?} / {:?}, verdict: {verdict}",
                        claim.cause, claim.fix
                    );
                    record.claim = Some(StoredClaim {
                        cause: format!("{:?}", claim.cause),
                        fix: format!("{:?}", claim.fix),
                    });
                    record.verdict = Some(verdict.to_string());
                    match replay_fix(scenario, base_url, style, order_id, claim.fix) {
                        Ok(recovery) => {
                            println!("recovery: {} ({})", recovery.outcome, recovery.note);
                            record.recovery = Some(StoredRecovery {
                                fix: format!("{:?}", recovery.fix),
                                outcome: recovery.outcome.to_string(),
                                status_code: recovery.status_code,
                                note: recovery.note,
                            });
                        }
                        Err(err) => {
                            eprintln!("recovery replay failed, verdict stands: {err}");
                            code = ExitCode::FAILURE;
                        }
                    }
                }
                Err(err) => {
                    // The bare record still goes to evidence below.
                    // Only the verdict is missing, and rerunning
                    // would just collect the same response again.
                    eprintln!("extraction failed, no verdict for this run: {err}");
                    code = ExitCode::FAILURE;
                }
            }
            // One append, after judging and replay, so the line
            // carries the whole run and nothing is rewritten later.
            match append_evidence(evidence, &record) {
                Ok(()) => println!("evidence appended to {}", evidence.display()),
                Err(err) => {
                    eprintln!("could not write evidence: {err}");
                    return ExitCode::FAILURE;
                }
            }
            code
        }
        Err(err) => {
            eprintln!("{} failed: {err}", scenario.name);
            ExitCode::FAILURE
        }
    }
}
