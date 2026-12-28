//! The `clap` command tree: declarations only, no logic.
//!
//! An argument id is derived from its field name, and no local id may repeat a
//! global one (amendment A4). That is why positionals such as `[YEAR]` and
//! `[DIR]` are stored as `scope` and `path`.

use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};

/// Command line of `befana`.
#[derive(Debug, Parser)]
#[command(name = "befana", version, about = "Advent of Code from the command line")]
#[command(max_term_width = 100)]
pub struct Cli {
    /// Options accepted before or after any subcommand.
    #[command(flatten)]
    pub global: GlobalArgs,
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Global options (spec §3.1).
#[derive(Debug, Args)]
#[command(next_help_heading = "Global options")]
pub struct GlobalArgs {
    /// Override the target year
    #[arg(short, long, global = true, value_name = "Y")]
    pub year: Option<String>,
    /// Override the target day
    #[arg(short, long, global = true, value_name = "D")]
    pub day: Option<String>,
    /// Override the target part
    #[arg(short, long, global = true, value_name = "P")]
    pub part: Option<String>,
    /// Language profile (repeatable for 'init')
    #[arg(short, long, global = true, value_name = "PROFILE", action = ArgAction::Append)]
    pub lang: Vec<String>,
    /// Start workspace discovery here
    #[arg(short = 'C', long, global = true, value_name = "PATH")]
    #[arg(env = "BEFANA_DIR", hide_env_values = true)]
    pub dir: Option<PathBuf>,
    /// Use this configuration file instead of the discovered one
    #[arg(long, global = true, value_name = "FILE")]
    #[arg(env = "BEFANA_CONFIG", hide_env_values = true)]
    pub config: Option<PathBuf>,
    /// Machine-readable output
    #[arg(long, global = true)]
    pub json: bool,
    /// Errors only
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Verbose (-v) or trace (-vv)
    #[arg(short, long, global = true, action = ArgAction::Count)]
    pub verbose: u8,
    /// Colour control
    #[arg(long, global = true, value_enum, value_name = "WHEN", default_value = "auto")]
    pub color: ColorChoice,
    /// Same as --color never
    #[arg(long, global = true)]
    pub no_color: bool,
    /// Use ASCII instead of Unicode glyphs
    #[arg(long, global = true)]
    pub ascii: bool,
    /// Never launch a pager
    #[arg(long, global = true)]
    pub no_pager: bool,
    /// Never touch the network
    #[arg(long, global = true)]
    pub offline: bool,
    /// Describe actions without performing them
    #[arg(short = 'n', long, global = true)]
    pub dry_run: bool,
    /// Answer yes to confirmations
    #[arg(short = 'Y', long, global = true)]
    pub yes: bool,
}

/// Every command of spec Appendix A.
///
/// The first doc line of each variant names its subcommands, so that
/// `befana --help` lists every command.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a workspace
    Init(InitArgs),
    /// Session: login, status, logout
    #[command(subcommand)]
    Auth(AuthCommand),
    /// Profiles: list, show, add, edit, remove, check
    #[command(subcommand)]
    Lang(LangCommand),
    /// Configuration: get, set, unset, list, edit, path, migrate
    Config(ConfigArgs),
    /// Check the workspace and tools
    Doctor,
    /// Download puzzles and inputs
    Fetch(FetchArgs),
    /// Print a puzzle
    Show(ShowArgs),
    /// Open a page in the browser
    Open(OpenArgs),
    /// Examples: list, show, add, edit, remove, extract
    Examples(ExamplesArgs),
    /// Scaffold solution files
    New(NewArgs),
    /// Wait for the unlock and begin the day
    Start(StartArgs),
    /// Run a solution
    Run(RunArgs),
    /// Test a solution against its examples
    Test(TestArgs),
    /// Time a solution
    Bench(BenchArgs),
    /// Rerun when files change
    Watch(WatchArgs),
    /// Remove build output
    Clean(CleanArgs),
    /// Submit an answer
    Submit(SubmitArgs),
    /// Show accepted answers
    Answers(AnswersArgs),
    /// Show the submission cooldown
    Cooldown(CooldownArgs),
    /// Show progress
    Status(StatusArgs),
    /// Reconcile local state with the site
    Sync(SyncArgs),
    /// Show statistics
    Stats(StatsArgs),
    /// Check solutions against accepted answers
    Verify(VerifyArgs),
    /// Time until the next unlock
    Countdown,
    /// Private leaderboards: add, remove, list
    Leaderboard(LeaderboardArgs),
    /// Cached files: info, clear
    #[command(subcommand)]
    Cache(CacheCommand),
    /// Write up a year without puzzle data
    Archive(ArchiveArgs),
    /// State database: export, import, path, check, vacuum, reset
    #[command(subcommand)]
    State(StateCommand),
    /// Print or install shell completions
    Completions(CompletionsArgs),
    /// Print or install the man page
    Man(ManArgs),
    /// Print the version
    Version,
    /// Approve the commands a workspace can run
    Trust(TrustArgs),
}

/// Value of `--color`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    /// Colour only on a terminal
    Auto,
    /// Always colour
    Always,
    /// Never colour
    Never,
}

/// `befana init`
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Workspace directory
    #[arg(value_name = "DIR")]
    pub path: Option<PathBuf>,
    /// Directory layout
    #[arg(long, value_enum, value_name = "PRESET", default_value = "by-year")]
    pub layout: Layout,
    /// Contact details sent to the site
    #[arg(long, value_name = "TEXT")]
    pub contact: Option<String>,
    /// Always write .gitignore entries
    #[arg(long)]
    pub git: bool,
    /// Overwrite an existing befana.toml
    #[arg(long)]
    pub force: bool,
}

/// Value of `init --layout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Layout {
    /// Year, then day, then profile
    ByYear,
    /// Profile, then year, then day
    ByLang,
    /// One file per day and profile
    Flat,
}

/// `befana auth`
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Store the session cookie
    Login(LoginArgs),
    /// Check the session
    Status,
    /// Remove the stored cookie
    Logout,
}

/// `befana auth login`
#[derive(Debug, Args)]
pub struct LoginArgs {
    /// Read the cookie from stdin without guidance
    #[arg(long, conflicts_with = "from_browser")]
    pub stdin: bool,
    /// Import the cookie from a browser
    #[arg(long, value_enum, value_name = "BROWSER")]
    pub from_browser: Option<Browser>,
}

/// Value of `auth login --from-browser`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Browser {
    /// Mozilla Firefox
    Firefox,
}

/// `befana lang`
#[derive(Debug, Subcommand)]
pub enum LangCommand {
    /// List profiles
    List,
    /// Print a merged profile
    Show {
        /// Profile name
        name: String,
        /// Substitute placeholders
        #[arg(long)]
        resolved: bool,
    },
    /// Add a profile
    Add {
        /// Profile name
        name: String,
        /// Built-in preset to copy
        #[arg(long)]
        preset: Option<String>,
        /// TOML file to copy
        #[arg(long, value_name = "FILE")]
        from: Option<PathBuf>,
    },
    /// Open befana.toml in the editor
    Edit {
        /// Profile name
        name: String,
    },
    /// Delete a profile
    Remove {
        /// Profile name
        name: String,
    },
    /// Validate profiles
    Check {
        /// Profile name
        name: Option<String>,
    },
}

/// `befana config`
#[derive(Debug, Args)]
pub struct ConfigArgs {
    /// Use the user file
    #[arg(long, global = true, conflicts_with = "project")]
    pub user: bool,
    /// Use the project file
    #[arg(long, global = true)]
    pub project: bool,
    /// What to do.
    #[command(subcommand)]
    pub command: ConfigCommand,
}

/// Subcommands of `befana config`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Print a value
    Get {
        /// Dotted key
        key: String,
    },
    /// Change a value
    Set {
        /// Dotted key
        key: String,
        /// TOML value, or else a string
        #[arg(allow_negative_numbers = true)]
        value: String,
    },
    /// Remove a value
    Unset {
        /// Dotted key
        key: String,
    },
    /// Print all values
    List {
        /// Show effective values and their layer
        #[arg(long)]
        resolved: bool,
    },
    /// Open the file in the editor
    Edit,
    /// Print the file path
    Path,
    /// Upgrade an older schema
    Migrate,
}

/// `befana fetch`
#[derive(Debug, Args)]
pub struct FetchArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Artifacts to download
    #[arg(long, value_enum, value_delimiter = ',', default_value = "all")]
    pub what: Vec<Artifact>,
    /// Download again even when cached
    #[arg(long)]
    pub refresh: bool,
    /// Stored format of the puzzle text
    #[arg(long, value_enum, default_value = "md")]
    pub format: PuzzleFormat,
}

/// Value of `fetch --what`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Artifact {
    /// The puzzle input
    Input,
    /// The puzzle text
    Puzzle,
    /// Extracted examples
    Examples,
    /// Everything
    All,
}

/// Value of `fetch --format`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum PuzzleFormat {
    /// Markdown
    Md,
    /// The page as served
    Html,
    /// Plain text
    Txt,
}

/// `befana show`
#[derive(Debug, Args)]
pub struct ShowArgs {
    /// Puzzle to act on
    pub target: Option<String>,
    /// Print the stored text without styling
    #[arg(long)]
    pub raw: bool,
    /// Append the stored examples
    #[arg(long)]
    pub examples: bool,
    /// Use the pager
    #[arg(long)]
    pub pager: bool,
}

/// `befana open`
#[derive(Debug, Args)]
pub struct OpenArgs {
    /// Puzzle to act on
    pub target: Option<String>,
    /// Which page to open (default: the puzzle).
    #[command(flatten)]
    pub page: PageArgs,
    /// Print the address instead
    #[arg(long)]
    pub print: bool,
}

/// The mutually exclusive pages of `befana open`.
#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct PageArgs {
    /// The puzzle page
    #[arg(long)]
    pub puzzle: bool,
    /// The input page
    #[arg(long)]
    pub input: bool,
    /// The leaderboard
    #[arg(long)]
    pub leaderboard: bool,
    /// Personal statistics
    #[arg(long)]
    pub stats: bool,
}

/// `befana examples`
#[derive(Debug, Args)]
pub struct ExamplesArgs {
    /// Puzzle to act on
    pub target: Option<String>,
    /// What to do.
    #[command(subcommand)]
    pub command: ExamplesCommand,
}

/// Subcommands of `befana examples`.
#[derive(Debug, Subcommand)]
pub enum ExamplesCommand {
    /// List examples
    List,
    /// Print an example
    Show {
        /// Example number
        number: u32,
    },
    /// Add an example
    Add {
        /// Expected answer
        #[arg(long, value_name = "ANSWER", allow_negative_numbers = true)]
        expect: String,
        /// Input file, or - for stdin
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
    },
    /// Edit an example
    Edit {
        /// Example number
        number: u32,
    },
    /// Delete an example
    Remove {
        /// Example number
        number: u32,
    },
    /// Extract examples from the puzzle
    Extract {
        /// Replace untouched extracted examples
        #[arg(long)]
        retry: bool,
        /// Choose the code blocks by hand
        #[arg(long)]
        pick: bool,
    },
}

/// `befana new`
#[derive(Debug, Args)]
pub struct NewArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Template name or path
    #[arg(long, value_name = "NAME")]
    pub template: Option<String>,
    /// Fetch first
    #[arg(long)]
    pub fetch: bool,
    /// Overwrite existing files
    #[arg(long)]
    pub force: bool,
    /// Open the main file
    #[arg(long)]
    pub open: bool,
}

/// `befana start`
#[derive(Debug, Args)]
pub struct StartArgs {
    /// Puzzle to act on
    pub target: Option<String>,
    /// Sleep until the unlock
    #[arg(long)]
    pub wait: bool,
    /// Open the main file
    #[arg(long)]
    pub editor: bool,
    /// Do not print the puzzle
    #[arg(long)]
    pub no_show: bool,
    /// Ring the bell at the unlock
    #[arg(long)]
    pub bell: bool,
    /// Longest time to sleep
    #[arg(long, value_name = "DURATION")]
    pub max_wait: Option<String>,
}

/// `befana run`
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// real, example, a file, or - for stdin
    #[arg(short, long, value_name = "SRC")]
    pub input: Option<String>,
    /// Example number
    #[arg(long, value_name = "N")]
    pub example: Option<u32>,
    /// Print the wall time
    #[arg(long)]
    pub time: bool,
    /// Skip the build step
    #[arg(long)]
    pub no_build: bool,
    /// Time limit per part in seconds
    #[arg(long, value_name = "S")]
    pub timeout: Option<u64>,
    /// Extra arguments for the solution
    #[arg(last = true, value_name = "ARGS")]
    pub extra: Vec<String>,
}

/// `befana test`
#[derive(Debug, Args)]
pub struct TestArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Run only this example
    #[arg(long, value_name = "N")]
    pub example: Option<u32>,
    /// Rerun when files change
    #[arg(long)]
    pub watch: bool,
    /// Stop at the first failure
    #[arg(long)]
    pub fail_fast: bool,
    /// Parallel solutions
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub jobs: usize,
    /// Fail when a part has no examples
    #[arg(long)]
    pub strict: bool,
    /// Time limit per part in seconds
    #[arg(long, value_name = "S")]
    pub timeout: Option<u64>,
    /// Skip the build step
    #[arg(long)]
    pub no_build: bool,
}

/// `befana bench`
#[derive(Debug, Args)]
pub struct BenchArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Timed runs
    #[arg(long, value_name = "N")]
    pub runs: Option<u32>,
    /// Untimed runs first
    #[arg(long, value_name = "N")]
    pub warmup: Option<u32>,
    /// real, or a file
    #[arg(long, value_name = "SRC")]
    pub input: Option<String>,
    /// Name for this measurement
    #[arg(long, value_name = "TEXT")]
    pub label: Option<String>,
    /// Compare with a revision, label or bench id
    #[arg(long, value_name = "REF")]
    pub compare: Option<String>,
    /// Compare every profile
    #[arg(long)]
    pub compare_langs: bool,
    /// Write the raw samples
    #[arg(long, value_enum, value_name = "FORMAT")]
    pub export: Option<ExportFormat>,
    /// Time limit per part in seconds
    #[arg(long, value_name = "S")]
    pub timeout: Option<u64>,
    /// Skip the build step
    #[arg(long)]
    pub no_build: bool,
}

/// Value of `bench --export`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    /// Comma-separated values
    Csv,
    /// JSON
    Json,
}

/// `befana watch`
#[derive(Debug, Args)]
pub struct WatchArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Command to rerun
    #[arg(long, value_enum, default_value = "test")]
    pub cmd: WatchCommand,
    /// Example number
    #[arg(long, value_name = "N")]
    pub example: Option<u32>,
    /// Quiet period after a change
    #[arg(long, value_name = "MS", default_value_t = 200)]
    pub debounce: u64,
    /// Clear the screen between runs
    #[arg(long)]
    pub clear: bool,
}

/// Value of `watch --cmd`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum WatchCommand {
    /// Run the tests
    Test,
    /// Run the solution
    Run,
}

/// `befana clean`
#[derive(Debug, Args)]
pub struct CleanArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Also delete the shared build directory
    #[arg(long)]
    pub all: bool,
}

/// `befana submit`
#[derive(Debug, Args)]
pub struct SubmitArgs {
    /// Puzzle to act on
    pub target: Option<String>,
    /// Submit this exact string
    #[arg(long, value_name = "VALUE", allow_negative_numbers = true)]
    pub answer: Option<String>,
    /// Compute the answer (the default)
    #[arg(long, conflicts_with = "answer")]
    pub run: bool,
    /// Bypass the overridable guards
    #[arg(long)]
    pub force: bool,
    /// Skip the confirmation prompt
    #[arg(long)]
    pub no_confirm: bool,
    /// Skip the example guard
    #[arg(long)]
    pub no_test: bool,
}

/// `befana answers`
#[derive(Debug, Args)]
pub struct AnswersArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Print the whole attempt log
    #[arg(long)]
    pub all_attempts: bool,
}

/// `befana cooldown`
#[derive(Debug, Args)]
pub struct CooldownArgs {
    /// Sleep until the cooldown ends
    #[arg(long, conflicts_with = "check")]
    pub wait: bool,
    /// Report by exit code only
    #[arg(long)]
    pub check: bool,
}

/// Value of `--basis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Basis {
    /// Active solving time
    Active,
    /// Time since starting
    Start,
    /// Time since the unlock
    Unlock,
}

/// `befana status`
#[derive(Debug, Args)]
pub struct StatusArgs {
    /// A year, or all
    #[arg(value_name = "YEAR")]
    pub scope: Option<String>,
    /// One line per year
    #[arg(long)]
    pub stars: bool,
    /// Weekday calendar
    #[arg(long)]
    pub calendar: bool,
    /// Compact grid
    #[arg(long)]
    pub grid: bool,
    /// Add solve times
    #[arg(long)]
    pub times: bool,
    /// How solve time is measured
    #[arg(long, value_enum)]
    pub basis: Option<Basis>,
    /// Sync first
    #[arg(long)]
    pub sync: bool,
}

/// `befana sync`
#[derive(Debug, Args)]
pub struct SyncArgs {
    /// A year, or all
    #[arg(value_name = "YEAR")]
    pub scope: Option<String>,
}

/// `befana stats`
#[derive(Debug, Args)]
pub struct StatsArgs {
    /// A year, or all
    #[arg(value_name = "YEAR")]
    pub scope: Option<String>,
    /// How solve time is measured
    #[arg(long, value_enum)]
    pub basis: Option<Basis>,
    /// Which run time to report
    #[arg(long, value_enum)]
    pub runtime: Option<Runtime>,
    /// Add solve times
    #[arg(long)]
    pub times: bool,
    /// Year to compare with
    #[arg(long, value_name = "YEAR")]
    pub compare: Option<u16>,
}

/// Value of `stats --runtime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Runtime {
    /// Fastest run
    Best,
    /// Most recent run
    Latest,
    /// Median run
    Median,
}

/// `befana verify`
#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Puzzles to act on
    pub target: Option<String>,
    /// Check every profile
    #[arg(long)]
    pub all_langs: bool,
    /// Parallel solutions
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub jobs: usize,
    /// Stop at the first failure
    #[arg(long)]
    pub fail_fast: bool,
    /// Time limit per part in seconds
    #[arg(long, value_name = "S")]
    pub timeout: Option<u64>,
    /// Skip the build step
    #[arg(long)]
    pub no_build: bool,
}

/// `befana leaderboard`
#[derive(Debug, Args)]
pub struct LeaderboardArgs {
    /// Event year
    #[arg(value_name = "YEAR")]
    pub scope: Option<String>,
    /// Saved name or numeric id
    #[arg(long, value_name = "NAME_OR_ID")]
    pub id: Option<String>,
    /// Sort order
    #[arg(long, value_enum)]
    pub sort: Option<LeaderboardSort>,
    /// Show only the first N
    #[arg(long, value_name = "N")]
    pub top: Option<usize>,
    /// Ignore the cache
    #[arg(long)]
    pub refresh: bool,
    /// Refresh even within the cache period
    #[arg(long, requires = "refresh")]
    pub force: bool,
    /// Manage saved boards.
    #[command(subcommand)]
    pub command: Option<LeaderboardCommand>,
}

/// Value of `leaderboard --sort`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum LeaderboardSort {
    /// Local score
    Local,
    /// Stars
    Stars,
    /// Time of the last star
    Time,
}

/// Subcommands of `befana leaderboard`.
#[derive(Debug, Subcommand)]
pub enum LeaderboardCommand {
    /// Save a board
    Add {
        /// Short name
        name: String,
        /// Board id
        id: String,
    },
    /// Forget a saved board
    Remove {
        /// Short name
        name: String,
    },
    /// List saved boards
    List,
}

/// `befana cache`
#[derive(Debug, Subcommand)]
pub enum CacheCommand {
    /// Count and size cached files
    Info,
    /// Delete cached files
    Clear(CacheClearArgs),
}

/// The mutually exclusive scopes of `befana cache clear`.
#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct CacheClearArgs {
    /// Cached pages (the default)
    #[arg(long)]
    pub pages: bool,
    /// Downloaded inputs
    #[arg(long)]
    pub inputs: bool,
    /// Puzzle text
    #[arg(long)]
    pub puzzles: bool,
    /// All of these and the build directory
    #[arg(long)]
    pub all: bool,
}

/// `befana archive`
#[derive(Debug, Args)]
pub struct ArchiveArgs {
    /// Event year
    #[arg(value_name = "YEAR")]
    pub scope: Option<String>,
    /// Output format
    #[arg(long, value_enum, default_value = "md")]
    pub format: ArchiveFormat,
    /// Output directory
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Include example inputs
    #[arg(long)]
    pub include_examples: bool,
}

/// Value of `archive --format`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ArchiveFormat {
    /// Markdown
    Md,
    /// JSON
    Json,
}

/// `befana state`
#[derive(Debug, Subcommand)]
pub enum StateCommand {
    /// Write history as JSON Lines
    Export {
        /// Output file, or - for stdout
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Include run history
        #[arg(long)]
        runs: bool,
    },
    /// Merge an export
    Import {
        /// Export file
        file: PathBuf,
    },
    /// Print the database path
    Path,
    /// Check integrity
    Check,
    /// Compact the database
    Vacuum,
    /// Delete the database
    Reset {
        /// Required confirmation
        #[arg(long, required = true)]
        confirm_delete_history: bool,
    },
}

/// Value of `completions <SHELL>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Shell {
    /// Bash
    Bash,
    /// Zsh
    Zsh,
    /// Fish
    Fish,
    /// Nushell
    Nushell,
}

/// `befana completions`
#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Shell to complete
    #[arg(value_enum)]
    pub shell: Shell,
    /// Write the script to its directory (--dir overrides it)
    #[arg(long)]
    pub install: bool,
}

/// `befana man`
#[derive(Debug, Args)]
pub struct ManArgs {
    /// Write the page to the manual directory (--dir overrides it)
    #[arg(long)]
    pub install: bool,
}

/// `befana trust`
#[derive(Debug, Args)]
pub struct TrustArgs {
    /// Approve without a prompt if this is the current hash
    #[arg(long)]
    pub hash: Option<String>,
}
