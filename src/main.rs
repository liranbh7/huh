//! huh — tells you what any given thing actually is.
//!
//! Input → classifier → resolver strategies → output formatter.
//!
//! `main` only knows the classifier and the [`resolvers::Resolver`] trait;
//! it never names a concrete resolver.

mod classify;
mod exec;
mod format;
mod print;
mod procfs;
mod resolvers;
mod sys;

use std::io::Write;
use std::process::ExitCode;

const HELP: &str = "\
huh is a tool for resolving various types of input to their associated information.
It can resolve ports, PIDs, process names, device paths, binary paths, and IP addresses.

Usage:
\thuh <input>

Where <input> can be:
\tA port number (e.g. \"80\")
\tA PID (e.g. \"1234\")
\tA process name (e.g. \"nginx\")
\tA device path (e.g. \"/dev/sda1\")
\tA binary path (e.g. \"man\")
\tAn IP address (e.g. \"192.168.1.1\")

Examples:
\thuh 80
\thuh 1234
\thuh nginx
\thuh /dev/sda1
\thuh man
\thuh 192.168.1.1";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 || args[1] == "-h" || args[1] == "--help" {
        eprintln!("{HELP}");
        return ExitCode::FAILURE;
    }

    let input = &args[1];
    let strategies = classify::classify(input);
    if strategies.is_empty() {
        print_error(&format!("don't know what {input:?} is"));
        return ExitCode::SUCCESS;
    }

    let mut out = std::io::stdout().lock();
    let mut printed = 0;
    for resolver in &strategies {
        let Ok(report) = resolver.resolve(input) else {
            continue;
        };
        // A blank line separates multiple results. Write errors (e.g. a
        // closed pipe) are ignored rather than panicking like `print!`.
        let sep = if printed > 0 { "\n" } else { "" };
        let _ = write!(out, "{sep}{report}");
        printed += 1;
    }
    let _ = out.flush();

    if printed == 0 {
        let tried: Vec<&str> = strategies.iter().map(|r| r.name()).collect();
        print_error(&format!(
            "no results found for {input:?} in [{}]",
            tried.join(", ")
        ));
    }

    ExitCode::SUCCESS
}

fn print_error(msg: &str) {
    eprintln!("huh: {msg}");
}
