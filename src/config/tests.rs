use std::path::PathBuf;

use super::schema::{CommandLine, Layout, Run};
use super::{Loaded, Source, load};
use crate::error::{BefanaError, ErrorKind};

/// The annotated example of spec §5.2.
const EXAMPLE: &str = r#"schema = 1

[befana]
contact      = "you@example.com"      # required; sent in the User-Agent (R1)
default_lang = "python"
timezone     = "America/New_York"     # display only (§2.5)
throttle_ms  = 1000                   # minimum gap between requests (R2)
timeout_s    = 60                     # default solution timeout; 0 means none
editor       = ""                     # empty: use $EDITOR
pager        = ""                     # empty: use $PAGER
ascii        = false                  # force ASCII glyphs

[paths]                               # all values are templates (§5.4)
inputs    = "inputs/{year}/{day:02}.txt"
puzzles   = "puzzles/{year}/{day:02}.md"
examples  = "examples/{year}/{day:02}/"
solutions = "{year}/day{day:02}/{lang}/"
state     = ".befana/"

[years]
# built in: 25 days up to 2024, 12 from 2025
# [years.2027]
# days = 12

[leaderboards]
friends = { id = 123456 }             # optional per-board: year = 2024
work    = { id = 654321, year = 2025 }

[git]
ignore_inputs   = true
ignore_puzzles  = true
commit_on_solve = false
commit_message  = "befana: solve {year} day {day} part {part}"

[profiles.python]                     # full profile schema: §6.3
layout = "file"
ext    = "py"
file   = "{year}/day{day:02}/{lang}.{ext}"
run    = ["python3", "{file}", "{part}"]
"#;

fn source(name: &str, text: &str) -> Source {
    Source { path: PathBuf::from(name), text: text.to_owned() }
}

fn project(text: &str) -> Result<Loaded, BefanaError> {
    load(None, &source("befana.toml", text), None)
}

#[test]
fn the_annotated_example_loads() {
    let loaded = project(EXAMPLE).unwrap();
    let config = loaded.config;
    assert_eq!(config.befana.default_lang.as_deref(), Some("python"));
    assert_eq!(config.leaderboards["work"].year, Some(2025));
    assert_eq!(config.profiles["python"].layout, Layout::File);
    assert_eq!(loaded.warnings, Vec::<String>::new());
}

#[test]
fn layers_merge_key_by_key_and_env_wins() {
    let user = source(
        "config.toml",
        "[befana]\ncontact = \"me\"\ntimeout_s = 5\n[profiles.sh]\nrun = [\"sh\", \"a\"]\n\
         env = { A = \"1\" }\n",
    );
    let project = source(
        "befana.toml",
        "[befana]\ntimeout_s = 9\n[profiles.sh]\nenv = { B = \"2\" }\n[profiles.other]\n\
         run = \"true\"\n",
    );
    let loaded = load(Some(&user), &project, Some("other")).unwrap();
    let config = &loaded.config;
    assert_eq!(config.befana.contact, "me");
    assert_eq!(config.befana.timeout_s, 9);
    assert_eq!(config.befana.throttle_ms, 1000);
    assert_eq!(config.befana.default_lang.as_deref(), Some("other"));
    let sh = &config.profiles["sh"];
    assert_eq!(sh.env.keys().collect::<Vec<_>>(), ["A", "B"]);
    assert!(matches!(&sh.run, Some(Run::One(CommandLine::Argv(args))) if args.len() == 2));
    assert!(loaded.project_sets(&["befana", "timeout_s"]));
    assert!(!loaded.project_sets(&["befana", "contact"]));

    let error = load(Some(&user), &project, Some("nope")).unwrap_err();
    assert!(error.to_string().starts_with("BEFANA_LANG: befana.default_lang"), "{error}");
}

#[test]
fn errors_name_the_file_and_line() {
    let profile = "[profiles.a]\nrun = [\"a\"]\n";
    let cases = [
        // Syntax, unknown keys and wrong types.
        ("schema = 1\n[befana\n", "befana.toml:2: "),
        ("schema = 1\n\n[befana]\ncontcat = \"x\"\n", "befana.toml:4: unknown field `contcat`"),
        ("[befana]\nthrottle_ms = \"1\"\n", "befana.toml:2: invalid type"),
        ("x-note = 1\n", "befana.toml:1: unknown field `x-note`"),
        ("[befana.x-note]\n", "befana.toml:1: unknown field `x-note`"),
        ("schema = 2\nfuture = true\n", "befana.toml: schema 2 is newer"),
        // Rules of §5.5 and §6.9.
        ("[befana]\nthrottle_ms = 249\n", "befana.toml:2: befana.throttle_ms: must be at least"),
        ("[befana]\ndefault_lang = \"c\"\n", "befana.toml:2: befana.default_lang: no profile"),
        ("[years.2027]\ndays = 26\n", "befana.toml:2: years.2027.days: must be between"),
        ("[leaderboards]\na = { year = 2024 }\n", "befana.toml:2: leaderboards.a: 'id'"),
        ("[paths]\ninputs = \"{year}\"\n", "befana.toml:2: paths.inputs: must contain {day}"),
        ("[paths]\nsolutions = \"{year}/{day}\"\n", "must contain {lang}"),
        ("[paths]\nstate = \"{year}\"\n", "placeholder {year} is not valid here"),
        ("[profiles.A]\nrun = [\"a\"]\n", "befana.toml:1: profiles.A: profile names"),
        ("[profiles.a]\n", "befana.toml:1: profiles.a: 'run' is required"),
        ("[profiles.a]\nrun = []\n", "befana.toml:2: profiles.a.run: the command is empty"),
        ("[profiles.a]\nrun = 3\n", "a command, or a table"),
    ];
    for (text, expected) in cases {
        let error = project(text).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Config);
        assert!(error.to_string().contains(expected), "{text:?} gave {error}");
    }
    let additions = [
        ("layout = \"file\"\n", "needs 'file'"),
        ("file = \"{year}{day}{lang}\"\n", "only for layout 'file'"),
        ("input = \"placeholder\"\n", "needs {input}"),
        ("parts = \"separate-bin\"\n", "needs a table"),
        ("parts = \"both-lines\"\ntest = [\"t\", \"{part}\"]\n", "not available"),
        ("output = \"regex:a\"\n", "not available yet"),
        ("output = \"prefix:\"\n", "unknown output rule"),
        ("mode = \"9\"\n", "octal"),
        ("ext = \"a/../b\"\n", "must not contain"),
        ("main = \"/etc/x\"\n", "relative path"),
        ("main = \"../x\"\n", "relative path"),
        ("build = [[\"cc\", \"{input}\"]]\n", "{input} is not valid here"),
        ("check = [\"cc\", \"{year}\"]\n", "{year} is not valid here"),
    ];
    for (extra, expected) in additions {
        let error = project(&format!("{profile}{extra}")).unwrap_err();
        assert!(error.to_string().contains(expected), "{extra:?} gave {error}");
    }
}

#[test]
fn every_problem_is_reported_and_notes_and_old_schemas_are_allowed() {
    let error = project("[befana]\nthrottle_ms = 1\n[profiles.a]\n").unwrap_err();
    assert_eq!(error.to_string().lines().count(), 2, "{error}");

    let loaded = project("schema = 0\n[x-mine]\nanything = 1\n").unwrap();
    assert_eq!(loaded.warnings.len(), 1);
}
