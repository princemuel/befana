//! `befana trust`

use std::env;
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal as _, Write};

use crate::cli::GlobalArgs;
use crate::error::{BefanaError, ErrorKind};
use crate::workspace::Workspace;
use crate::{output, trust};

/// The streams of one invocation, so that the prompt can be tested.
struct Console<'a> {
    /// Whether someone is there to answer.
    interactive: bool,
    input: &'a mut dyn BufRead,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
}

/// Shows the repository's commands and records the approval.
pub(super) fn run(global: &GlobalArgs, hash: Option<&str>) -> Result<(), BefanaError> {
    let mut console = Console {
        interactive: io::stdin().is_terminal() && io::stderr().is_terminal(),
        input: &mut io::stdin().lock(),
        out: &mut io::stdout().lock(),
        err: &mut io::stderr().lock(),
    };
    approve(global, hash, &|name| env::var_os(name), &mut console)
}

fn approve(
    global: &GlobalArgs,
    hash: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
    console: &mut Console<'_>,
) -> Result<(), BefanaError> {
    let start = match &global.dir {
        Some(dir) => dir.clone(),
        None => env::current_dir().map_err(|error| {
            BefanaError::new(ErrorKind::Config, "cannot read the current directory")
                .with_source(error)
        })?,
    };
    let workspace = Workspace::open(&start, global.config.as_deref(), env)?;
    for warning in &workspace.loaded.warnings {
        // The path in it may come from the repository.
        write(console.err, &format!("warning: {}\n", output::escape_controls(warning)))?;
    }
    let review = trust::review(&workspace, env)?;

    let mut listing = format!(
        "workspace: {}\ncommands from this repository:\n",
        trust::printable(&workspace.root.to_string_lossy())
    );
    for command in &review.commands {
        listing.push_str("  ");
        listing.push_str(command);
        listing.push('\n');
    }
    if review.commands.is_empty() {
        listing.push_str("  (none)\n");
    }
    listing.push_str("hash: ");
    listing.push_str(&review.hash);
    listing.push('\n');

    let asking = hash.is_none() && !global.dry_run && console.interactive;
    // With `--json`, stdout holds only the result; a prompt still needs the list.
    // With `-q`, `--hash` has already said what is approved.
    let silent = global.quiet && hash.is_some();
    if !global.json && !silent {
        write(console.out, &listing)?;
        console.out.flush().map_err(output_error)?;
    }
    if global.json && asking {
        write(console.err, &listing)?;
    }

    let approved = match hash {
        Some(given) if given.eq_ignore_ascii_case(&review.hash) => true,
        Some(_) => {
            let message = "--hash does not match the current configuration and templates";
            return Err(BefanaError::new(ErrorKind::Config, message)
                .with_hint("review the changes with 'befana trust --dry-run'"));
        }
        None if global.dry_run => false,
        None if asking => {
            if !confirmed(console)? {
                return Err(BefanaError::new(ErrorKind::Usage, "the workspace was not trusted"));
            }
            true
        }
        None => {
            return Err(BefanaError::new(ErrorKind::Usage, "confirmation required")
                .with_hint("review with 'befana trust --dry-run', then pass --hash"));
        }
    };
    let recorded = approved && !global.dry_run;
    if recorded {
        trust::record(&workspace.root, &review.hash, env)?;
    }

    if global.json {
        let result = serde_json::json!({
            "workspace": workspace.root.to_string_lossy(),
            "hash": review.hash,
            "trusted": recorded,
            "commands": review.commands,
        });
        write(console.out, &format!("{result}\n"))
    } else if recorded && !global.quiet {
        write(console.out, "trusted\n")
    } else {
        Ok(())
    }
}

fn confirmed(console: &mut Console<'_>) -> Result<bool, BefanaError> {
    write(console.err, "Trust these commands? [y/N] ")?;
    console.err.flush().map_err(output_error)?;
    let mut answer = String::new();
    console.input.read_line(&mut answer).map_err(|error| {
        BefanaError::new(ErrorKind::Internal, "cannot read the answer").with_source(error)
    })?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

/// A reader that closes the pipe early is not an error.
fn write(out: &mut dyn Write, text: &str) -> Result<(), BefanaError> {
    match out.write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(output_error(error)),
        _ => Ok(()),
    }
}

fn output_error(error: io::Error) -> BefanaError {
    BefanaError::new(ErrorKind::Internal, "cannot write output").with_source(error)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;

    use super::{Console, approve};
    use crate::error::ErrorKind;
    use crate::workspace::Workspace;

    #[test]
    fn only_a_yes_at_the_prompt_approves() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("befana.toml"), "").unwrap();
        let home = temp.path().join("home");
        let env = |name: &str| (name == "HOME").then(|| OsString::from(&home));
        let mut invocation = crate::parse(["befana", "trust"].map(OsString::from)).unwrap();
        invocation.cli.global.dir = Some(temp.path().to_owned());
        // `--yes` is not consent to run a repository's commands.
        invocation.cli.global.yes = true;
        // Nor may `-q` hide what the prompt asks about.
        invocation.cli.global.quiet = true;

        for (answer, accepted) in [("\n", false), ("n\n", false), ("", false), ("Y\n", true)] {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let mut input = answer.as_bytes();
            let mut console =
                Console { interactive: true, input: &mut input, out: &mut out, err: &mut err };
            let result = approve(&invocation.cli.global, None, &env, &mut console);
            assert!(String::from_utf8_lossy(&out).contains("commands from this repository"));
            assert_eq!(result.is_ok(), accepted, "{answer:?}");
            if let Err(error) = result {
                assert_eq!(error.kind(), ErrorKind::Usage);
            }
            let workspace = Workspace::open(temp.path(), None, &env).unwrap();
            assert_eq!(crate::trust::require(&workspace, &env).is_ok(), accepted);
        }
    }
}
