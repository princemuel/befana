//! Command dispatch. Each command gets its own module when it is built.

mod trust;
mod version;

use std::io;

use crate::cli::{Cli, Command};
use crate::error::{BefanaError, ErrorKind};

/// Runs a parsed command line. `name` is the command path, such as `auth login`.
///
/// # Errors
///
/// Returns a usage error for flag combinations that `clap` cannot reject, and
/// an internal error for every command that is not built yet, or when output
/// cannot be written.
pub(crate) fn dispatch(cli: &Cli, name: &str) -> Result<(), BefanaError> {
    check_globals(cli)?;
    match cli.command {
        Command::Version => version::run(cli.global.json, &mut io::stdout().lock()),
        Command::Trust(ref args) => trust::run(&cli.global, args.hash.as_deref()),
        _ => {
            Err(BefanaError::new(ErrorKind::Internal, format!("'befana {name}' is not built yet")))
        }
    }
}

/// Checks rules that involve global options, which may sit on either side of
/// the subcommand and so are not visible to `clap`'s conflict checks.
fn check_globals(cli: &Cli) -> Result<(), BefanaError> {
    let usage = |message: &str| Err(BefanaError::new(ErrorKind::Usage, message));
    let global = &cli.global;
    if global.quiet && global.verbose > 0 {
        return usage("--quiet and --verbose cannot be used together");
    }
    if global.lang.len() > 1 && !matches!(cli.command, Command::Init(_)) {
        return usage("only 'init' accepts more than one --lang");
    }
    if let Command::Config(args) = &cli.command
        && args.user
        && args.project
    {
        return usage("--user and --project cannot be used together");
    }
    // `leaderboard 2024 add` would otherwise drop the 2024 without a word.
    if let Command::Leaderboard(args) = &cli.command
        && args.command.is_some()
        && (args.scope.is_some()
            || args.id.is_some()
            || args.sort.is_some()
            || args.top.is_some()
            || args.refresh)
    {
        return usage("leaderboard options cannot be used with a subcommand");
    }
    if let Command::Verify(args) = &cli.command
        && args.all_langs
        && !global.lang.is_empty()
    {
        return usage("--lang and --all-langs cannot be used together");
    }
    Ok(())
}
