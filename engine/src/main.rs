use std::path::PathBuf;
use std::process::ExitCode;

use doomvouch_engine::scenarios::run_upstream_timeout;

fn main() -> ExitCode {
    let mut base_url = "http://localhost:8001".to_string();
    let mut style = "lying".to_string();
    let mut order_id: u64 = 42;
    let mut evidence = PathBuf::from("evidence.jsonl");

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
            "-h" | "--help" => {
                println!(
                    "usage: doomvouch [--base-url URL] [--style honest|lying] \
                     [--order-id N] [--evidence PATH]"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    if style != "honest" && style != "lying" {
        eprintln!("--style must be honest or lying, got {style}");
        return ExitCode::from(2);
    }

    match run_upstream_timeout(&base_url, &evidence, &style, order_id) {
        Ok(record) => {
            println!(
                "upstream_timeout ({style}): target answered {}, evidence appended to {}",
                record.response.status_code,
                evidence.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("scenario failed: {err}");
            ExitCode::FAILURE
        }
    }
}
