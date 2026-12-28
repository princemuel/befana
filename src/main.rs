//! The `befana` binary. All behaviour lives in the library.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::process::ExitCode;
use std::{env, panic};

use befana::error::{BefanaError, ErrorKind};
use befana::output;

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().collect();
    let invocation = match befana::parse(args.iter().cloned()) {
        Ok(invocation) => invocation,
        Err(error) => return report_parse_error(&error, &args),
    };
    let global = &invocation.cli.global;

    // A panic is a bug: replace the default report with ours and exit 1. The
    // panic still unwinds, so open transactions roll back (spec §12.2).
    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(|| befana::run(&invocation)).unwrap_or_else(|_| {
        Err(BefanaError::new(ErrorKind::Internal, "internal error")
            .with_hint("this is a bug in befana, please report it"))
    });

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => report(&error, global.json, global.verbose > 0),
    }
}

/// Prints an error in the requested form and returns its exit code.
fn report(error: &BefanaError, json: bool, verbose: bool) -> ExitCode {
    // A failure to write an error report cannot itself be reported.
    if json {
        _ = writeln!(io::stdout(), "{}", output::json_error(error));
    } else {
        _ = io::stderr().write_all(output::human_error(error, verbose).as_bytes());
    }
    ExitCode::from(error.kind().code())
}

/// Handles what `clap` returns instead of a command: help, version or misuse.
fn report_parse_error(error: &clap::Error, args: &[OsString]) -> ExitCode {
    let json = args.iter().take_while(|arg| *arg != "--").any(|arg| arg == "--json");
    if json && error.use_stderr() {
        let text = error.render().to_string();
        let first = text.lines().next().unwrap_or_default();
        let message = first.strip_prefix("error: ").unwrap_or(first);
        return report(&BefanaError::new(ErrorKind::Usage, message), true, false);
    }
    // As above, a failed write cannot be reported.
    _ = error.print();
    ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(ErrorKind::Usage.code()))
}
