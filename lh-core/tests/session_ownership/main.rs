mod checks;
mod child;
mod harness;

use checks::CHECKS;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hold") => child::hold(&args[1], &args[2], &args[3]),
        Some("probe") => child::probe(&args[1], &args[2], &args[3]),
        Some("blocked") => child::blocked(&args[1], &args[2], &args[3]),
        Some("tool-crash") => child::tool_crash(&args[1], &args[2], &args[3]),
        _ => run_checks(),
    }
}

fn run_checks() {
    let mut failures = 0;
    for (name, check) in CHECKS {
        match check() {
            Ok(()) => println!("passed: {name}"),
            Err(failure) => {
                failures += 1;
                println!("FAILED: {name}: {failure}");
            }
        }
    }
    if failures == 0 {
        println!("all {} checks passed", CHECKS.len());
    } else {
        println!("{failures} check(s) failed");
        std::process::exit(1);
    }
}
