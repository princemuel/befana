//! `befana`: a language-agnostic command-line tool for Advent of Code.

use std::ffi::OsString;

use clap::{ArgMatches, Args as _, CommandFactory as _, FromArgMatches as _};

pub mod cli;
pub mod clock;
mod cmd;
pub mod config;
pub mod error;
pub mod output;
pub mod target;
pub mod trust;
pub mod workspace;

/// A parsed command line together with the name of the chosen command.
#[derive(Debug)]
pub struct Invocation {
    /// The parsed arguments.
    pub cli: cli::Cli,
    /// The command path, such as `auth login`.
    pub name: String,
}

/// Parses a full argument list, including the program name.
///
/// # Errors
///
/// Returns the `clap` error for bad arguments, and also for `--help` and
/// `--version`, whose text it carries.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, clap::Error> {
    let args: Vec<OsString> = args.into_iter().collect();
    let matches = cli::Cli::command().try_get_matches_from(&args)?;
    let mut cli = cli::Cli::from_arg_matches(&matches)?;
    keep_outer_langs(&mut cli.global.lang, args)?;
    Ok(Invocation { cli, name: command_name(&matches) })
}

/// Runs a parsed command line.
///
/// # Errors
///
/// Returns the failure to report, whose kind decides the exit code.
pub fn run(invocation: &Invocation) -> Result<(), error::BefanaError> {
    cmd::dispatch(&invocation.cli, &invocation.name)
}

/// Restores the `--lang` values written before the subcommand.
///
/// `clap` keeps only the innermost values of a global argument, so
/// `--lang a init --lang b` would lose `a`. Parsing the global options alone,
/// with everything from the subcommand on left unread, recovers them.
fn keep_outer_langs(lang: &mut Vec<String>, args: Vec<OsString>) -> Result<(), clap::Error> {
    let outer = cli::GlobalArgs::augment_args(clap::Command::new("befana"))
        .allow_external_subcommands(true)
        .try_get_matches_from(args)?;
    let outer: Vec<String> = outer.get_many("lang").into_iter().flatten().cloned().collect();
    if *lang != outer {
        lang.splice(0..0, outer);
    }
    Ok(())
}

/// Joins the chain of chosen subcommands with spaces.
fn command_name(mut matches: &ArgMatches) -> String {
    let mut names = Vec::new();
    while let Some((name, inner)) = matches.subcommand() {
        names.push(name);
        matches = inner;
    }
    names.join(" ")
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::{Invocation, parse, run};
    use crate::cli::Cli;
    use crate::error::ErrorKind;

    /// Spec Appendix A, each with the arguments it cannot be parsed without.
    const COMMANDS: &[(&str, &str)] = &[
        ("init", ""),
        ("auth login", ""),
        ("auth status", ""),
        ("auth logout", ""),
        ("lang list", ""),
        ("lang show", "x"),
        ("lang add", "x"),
        ("lang edit", "x"),
        ("lang remove", "x"),
        ("lang check", ""),
        ("config get", "k"),
        ("config set", "k v"),
        ("config unset", "k"),
        ("config list", ""),
        ("config edit", ""),
        ("config path", ""),
        ("config migrate", ""),
        ("doctor", ""),
        ("fetch", ""),
        ("show", ""),
        ("open", ""),
        ("examples list", ""),
        ("examples show", "1"),
        ("examples add", "--expect 1"),
        ("examples edit", "1"),
        ("examples remove", "1"),
        ("examples extract", ""),
        ("new", ""),
        ("start", ""),
        ("run", ""),
        ("test", ""),
        ("bench", ""),
        ("watch", ""),
        ("clean", ""),
        ("submit", ""),
        ("answers", ""),
        ("cooldown", ""),
        ("status", ""),
        ("sync", ""),
        ("stats", ""),
        ("verify", ""),
        ("countdown", ""),
        ("leaderboard", ""),
        ("leaderboard add", "name 1"),
        ("leaderboard remove", "name"),
        ("leaderboard list", ""),
        ("cache info", ""),
        ("cache clear", ""),
        ("archive", ""),
        ("state export", ""),
        ("state import", "file"),
        ("state path", ""),
        ("state check", ""),
        ("state vacuum", ""),
        ("state reset", "--confirm-delete-history"),
        ("completions", "bash"),
        ("man", ""),
        ("version", ""),
        ("trust", ""),
    ];

    fn parse_line(line: &str) -> Result<Invocation, clap::Error> {
        parse(line.split_whitespace().map(Into::into))
    }

    #[test]
    fn command_tree_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn help_lists_every_command() {
        let help = Cli::command().render_help().to_string();
        for (command, _) in COMMANDS {
            let (first, second) = command.split_once(' ').unwrap_or((command, ""));
            let line = help
                .lines()
                .find(|line| line.split_whitespace().next() == Some(first))
                .unwrap_or_else(|| panic!("{first} is missing from --help"));
            assert!(line.contains(second), "{command} is missing from --help");
        }
    }

    #[test]
    fn every_command_parses_to_its_own_name() {
        for (command, args) in COMMANDS {
            let invocation = parse_line(&format!("befana {command} {args}")).unwrap();
            assert_eq!(invocation.name, *command);
        }
    }

    #[test]
    fn global_options_work_on_both_sides_of_the_subcommand() {
        for line in ["befana --json -y 2024 run", "befana run --json -y 2024"] {
            let global = parse_line(line).unwrap().cli.global;
            assert!(global.json);
            assert_eq!(global.year.as_deref(), Some("2024"));
        }
        for line in [
            "befana --lang a --lang b --lang c init",
            "befana --lang a init --lang b --lang c",
            "befana --lang a --lang b init --lang c",
            "befana init -l a -l b -l c",
        ] {
            assert_eq!(parse_line(line).unwrap().cli.global.lang, ["a", "b", "c"], "{line}");
        }
    }

    #[test]
    fn conflicting_options_are_usage_errors() {
        for line in [
            "befana -q doctor -v",
            "befana run -l a -l b",
            "befana --lang a run --lang b",
            "befana verify --all-langs -l a",
            "befana config --user get k --project",
            "befana leaderboard 2024 add name 1",
            "befana leaderboard --top 3 list",
        ] {
            let error = run(&parse_line(line).unwrap()).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::Usage, "{line}");
        }
        for line in [
            "befana auth login --stdin --from-browser firefox",
            "befana open --puzzle --input",
            "befana cache clear --pages --all",
            "befana cooldown --wait --check",
            "befana submit --run --answer 1",
            "befana leaderboard --force",
            "befana state reset",
        ] {
            assert_eq!(parse_line(line).unwrap_err().exit_code(), 2, "{line}");
        }
    }
}
