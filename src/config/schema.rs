//! The `befana.toml` schema of spec §5.3 and §6.3.
//!
//! Every key has a default or is optional, so that one set of structs checks
//! each layer on its own (for line numbers) and then the merged result.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The merged configuration.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Schema version; a file without one is current (amendment A10).
    pub schema: Option<i64>,
    /// `[befana]`
    pub befana: Settings,
    /// `[paths]`
    pub paths: Paths,
    /// `[years.<year>]`, keyed by year.
    pub years: BTreeMap<String, Year>,
    /// `[leaderboards]`
    pub leaderboards: BTreeMap<String, Board>,
    /// `[git]`
    pub git: Git,
    /// `[profiles.<name>]`
    pub profiles: BTreeMap<String, Profile>,
}

/// `[befana]`
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Contact address sent in the `User-Agent`.
    pub contact: String,
    /// Profile used when none is named or inferred.
    pub default_lang: Option<String>,
    /// IANA zone for display; empty means the system zone.
    pub timezone: String,
    /// Minimum gap between requests.
    pub throttle_ms: u64,
    /// Default solution timeout; 0 disables it.
    pub timeout_s: u64,
    /// Editor command; empty means `$EDITOR`.
    pub editor: String,
    /// Pager command; empty means `$PAGER`.
    pub pager: String,
    /// Force ASCII glyphs.
    pub ascii: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            contact: String::new(),
            default_lang: None,
            timezone: String::new(),
            throttle_ms: 1000,
            timeout_s: 60,
            editor: String::new(),
            pager: String::new(),
            ascii: false,
        }
    }
}

/// `[paths]`: templates, relative to the workspace root.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paths {
    /// Puzzle inputs.
    pub inputs: String,
    /// Puzzle text.
    pub puzzles: String,
    /// Example directory.
    pub examples: String,
    /// Solution directory.
    pub solutions: String,
    /// State directory.
    pub state: String,
}

impl Default for Paths {
    fn default() -> Self {
        Self {
            inputs: "inputs/{year}/{day:02}.txt".to_owned(),
            puzzles: "puzzles/{year}/{day:02}.md".to_owned(),
            examples: "examples/{year}/{day:02}/".to_owned(),
            solutions: "{year}/day{day:02}/{lang}/".to_owned(),
            state: ".befana/".to_owned(),
        }
    }
}

/// `[years.<year>]`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Year {
    /// Number of puzzle days, 1 to 25.
    pub days: u8,
}

/// One saved leaderboard.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    /// Board id; required once layers are merged.
    pub id: Option<u64>,
    /// Year to show by default.
    pub year: Option<u16>,
}

/// `[git]`
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Git {
    /// Keep inputs out of git.
    pub ignore_inputs: bool,
    /// Keep puzzle text out of git.
    pub ignore_puzzles: bool,
    /// Commit after a correct submission.
    pub commit_on_solve: bool,
    /// Message template with `year`, `day` and `part`.
    pub commit_message: String,
}

impl Default for Git {
    fn default() -> Self {
        Self {
            ignore_inputs: true,
            ignore_puzzles: true,
            commit_on_solve: false,
            commit_message: "befana: solve {year} day {day} part {part}".to_owned(),
        }
    }
}

/// A command: an argument list run directly, or a shell string.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, expecting = "a command: a string or an array of strings")]
pub enum CommandLine {
    /// Run through the shell.
    Shell(String),
    /// Run directly.
    Argv(Vec<String>),
}

/// One command, or a list run in order.
#[derive(Debug, Deserialize)]
#[serde(untagged, expecting = "a command, or an array of argument arrays")]
pub enum Steps {
    /// A single command.
    One(CommandLine),
    /// Several argument lists.
    Many(Vec<Vec<String>>),
}

/// The `run` key: one command, or one per part.
#[derive(Debug, Deserialize)]
#[serde(untagged, expecting = "a command, or a table with keys \"1\" and \"2\"")]
pub enum Run {
    /// The same command for both parts.
    One(CommandLine),
    /// A command for each part.
    PerPart(PerPart),
}

/// `run = { "1" = .., "2" = .. }`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerPart {
    /// Part 1.
    #[serde(rename = "1")]
    pub one: Option<CommandLine>,
    /// Part 2.
    #[serde(rename = "2")]
    pub two: Option<CommandLine>,
}

/// Source layout of a profile (spec §6.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// A directory per solution.
    #[default]
    Dir,
    /// A single source file.
    File,
}

/// How the input reaches the solution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputMode {
    /// On standard input.
    #[default]
    Stdin,
    /// As a final path argument.
    File,
    /// Through `{input}`.
    Placeholder,
}

/// How parts are selected (spec §6.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Parts {
    /// `{part}` argument.
    #[default]
    Arg,
    /// `BEFANA_PART`.
    Env,
    /// One process prints both.
    BothLines,
    /// One command per part.
    SeparateBin,
}

/// `[profiles.<name>]` (spec §6.3).
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    /// Shown by `lang list`.
    pub description: String,
    /// Directory or single file.
    pub layout: Layout,
    /// File extension without the dot.
    pub ext: Option<String>,
    /// Solution directory; defaults to `[paths].solutions`.
    pub dir: Option<String>,
    /// Source file path, `file` layout only.
    pub file: Option<String>,
    /// Main file inside `dir`.
    pub main: Option<String>,
    /// Scaffold source.
    pub template: Option<String>,
    /// Octal permission for the main file.
    pub mode: Option<String>,
    /// Working directory of every command.
    pub cwd: String,
    /// Toolchain probe.
    pub check: Option<CommandLine>,
    /// Build steps.
    pub build: Option<Steps>,
    /// Run step; required once layers are merged.
    pub run: Option<Run>,
    /// Removes build output.
    pub clean: Option<Steps>,
    /// Native test hook.
    pub test: Option<CommandLine>,
    /// How the input is supplied.
    pub input: InputMode,
    /// Answer extraction rule.
    pub output: String,
    /// How parts are selected.
    pub parts: Parts,
    /// Extra environment variables.
    pub env: BTreeMap<String, String>,
    /// Per-run limit; unset means `[befana].timeout_s`.
    pub timeout_s: Option<u64>,
    /// Build limit.
    pub build_timeout_s: u64,
    /// Skip `build` when none of these changed.
    pub stale_check: Vec<String>,
    /// Excluded by `archive`; unset means the common build directories.
    pub archive_ignore: Option<Vec<String>>,
    /// Settings of `watch`.
    pub watch: Watch,
    /// Settings of `bench`.
    pub bench: Bench,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            description: String::new(),
            layout: Layout::Dir,
            ext: None,
            dir: None,
            file: None,
            main: None,
            template: None,
            mode: None,
            cwd: "{dir}".to_owned(),
            check: None,
            build: None,
            run: None,
            clean: None,
            test: None,
            input: InputMode::Stdin,
            output: "last-line".to_owned(),
            parts: Parts::Arg,
            env: BTreeMap::new(),
            timeout_s: None,
            build_timeout_s: 600,
            stale_check: Vec::new(),
            archive_ignore: None,
            watch: Watch::default(),
            bench: Bench::default(),
        }
    }
}

/// `watch.*`
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Watch {
    /// Files that trigger a rerun; empty means the solution directory.
    pub globs: Vec<String>,
    /// Files to ignore.
    pub ignore: Vec<String>,
    /// Quiet period before rerunning.
    pub debounce_ms: u64,
}

impl Default for Watch {
    fn default() -> Self {
        Self { globs: Vec::new(), ignore: Vec::new(), debounce_ms: 200 }
    }
}

/// `bench.*`
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bench {
    /// Measured runs.
    pub runs: u32,
    /// Discarded runs.
    pub warmup: u32,
}

impl Default for Bench {
    fn default() -> Self {
        Self { runs: 10, warmup: 2 }
    }
}
