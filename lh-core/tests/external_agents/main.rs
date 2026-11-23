#![allow(clippy::unwrap_used, clippy::expect_used)]

//! External harness agent checks: the test binary re-execs itself as the
//! fixture ACP agent (`agent <profile>` mode) so every turn runs against a
//! real adapter subprocess over stdio, in both negotiated versions.

mod agent;
mod checks;
mod harness;

use checks::CHECKS;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("agent") => agent::run(args.get(1).map(String::as_str).unwrap_or("v2")).await,
        _ => run_checks().await,
    }
}

async fn run_checks() {
    let filter = std::env::var("LH_CHECK_FILTER").unwrap_or_default();
    let mut failures = 0;
    let mut ran = 0;
    for (name, check) in CHECKS {
        if !filter.is_empty() && !name.contains(&filter) {
            continue;
        }
        ran += 1;
        match check().await {
            Ok(()) => eprintln!("passed: {name}"),
            Err(failure) => {
                failures += 1;
                eprintln!("FAILED: {name}: {failure}");
            }
        }
    }
    if failures == 0 {
        println!("all {ran} checks passed");
    } else {
        println!("{failures} of {ran} check(s) failed");
        std::process::exit(1);
    }
}