//! The checks of spec §5.5 and §6.9. Pure: every problem is returned at once.

use std::path::{Component, Path};

use super::schema::{CommandLine, Config, InputMode, Layout, Parts, Profile, Run, Steps};
use super::template::{Context, Name, Template};
use crate::workspace;

/// Smallest `throttle_ms` allowed.
const MIN_THROTTLE_MS: u64 = 250;

/// A failed check: the key path it concerns and what is wrong.
#[derive(Debug)]
pub(super) struct Problem {
    pub(super) key: Vec<String>,
    pub(super) message: String,
}

#[derive(Default)]
struct Problems(Vec<Problem>);

impl Problems {
    fn add(&mut self, key: &[&str], message: impl Into<String>) {
        let key = key.iter().map(|&part| part.to_owned()).collect();
        self.0.push(Problem { key, message: message.into() });
    }

    /// Parses and checks one template, returning it when it parses.
    fn template(&mut self, key: &[&str], text: &str, context: Context) -> Option<Template> {
        match Template::parse(text) {
            Ok(template) => {
                if let Err(message) = template.check(context) {
                    self.add(key, message);
                }
                Some(template)
            }
            Err(message) => {
                self.add(key, message);
                None
            }
        }
    }

    fn require(&mut self, key: &[&str], text: &str, context: Context, names: &[Name]) {
        let Some(template) = self.template(key, text, context) else { return };
        for name in names {
            if !template.uses(name) {
                let wanted = match name {
                    Name::Year => "{year}",
                    Name::Day => "{day}",
                    _ => "{lang}",
                };
                self.add(key, format!("must contain {wanted}"));
            }
        }
    }

    fn command(&mut self, key: &[&str], command: &CommandLine, context: Context) {
        match command {
            CommandLine::Shell(text) => _ = self.template(key, text, context),
            CommandLine::Argv(args) => {
                for arg in args {
                    self.template(key, arg, context);
                }
            }
        }
        if !has_program(command) {
            self.add(key, "the command is empty");
        }
    }

    fn steps(&mut self, key: &[&str], steps: &Steps) {
        match steps {
            // An empty array means no step.
            Steps::One(CommandLine::Argv(args)) if args.is_empty() => {}
            Steps::One(command) => self.command(key, command, Context::Build),
            Steps::Many(list) => {
                for args in list {
                    self.command(key, &CommandLine::Argv(args.clone()), Context::Build);
                }
            }
        }
    }
}

fn has_program(command: &CommandLine) -> bool {
    match command {
        CommandLine::Shell(text) => !text.trim().is_empty(),
        CommandLine::Argv(args) => args.first().is_some_and(|program| !program.is_empty()),
    }
}

fn mentions(command: &CommandLine, wanted: &Name) -> bool {
    let uses = |text: &String| Template::parse(text).is_ok_and(|t| t.uses(wanted));
    match command {
        CommandLine::Shell(text) => uses(text),
        CommandLine::Argv(args) => args.iter().any(uses),
    }
}

/// Every command a `run` value holds.
fn run_commands(run: &Run) -> Vec<&CommandLine> {
    match run {
        Run::One(command) => vec![command],
        Run::PerPart(per) => per.one.iter().chain(&per.two).collect(),
    }
}

pub(super) fn validate(config: &Config) -> Vec<Problem> {
    let mut problems = Problems::default();
    check_settings(config, &mut problems);
    check_paths(config, &mut problems);
    for (name, profile) in &config.profiles {
        check_profile(name, profile, &mut problems);
    }
    problems.0
}

fn check_settings(config: &Config, problems: &mut Problems) {
    if config.befana.throttle_ms < MIN_THROTTLE_MS {
        problems.add(&["befana", "throttle_ms"], format!("must be at least {MIN_THROTTLE_MS}"));
    }
    if let Some(lang) = &config.befana.default_lang
        && !config.profiles.contains_key(lang)
    {
        problems.add(&["befana", "default_lang"], format!("no profile is named '{lang}'"));
    }
    for (year, table) in &config.years {
        let valid = year.len() == 4 && year.parse::<u16>().is_ok_and(|y| y >= 2015);
        if !valid {
            problems.add(&["years", year], "the key must be a year from 2015 on");
        }
        if !(1..=25).contains(&table.days) {
            problems.add(&["years", year, "days"], "must be between 1 and 25");
        }
    }
    for (name, board) in &config.leaderboards {
        if board.id.is_none() {
            problems.add(&["leaderboards", name], "'id' is required");
        }
    }
    problems.template(&["git", "commit_message"], &config.git.commit_message, Context::Commit);
}

fn check_paths(config: &Config, problems: &mut Problems) {
    let paths = &config.paths;
    let dated = [Name::Year, Name::Day];
    for (key, text) in
        [("inputs", &paths.inputs), ("puzzles", &paths.puzzles), ("examples", &paths.examples)]
    {
        problems.require(&["paths", key], text, Context::DataPath, &dated);
    }
    let all = [Name::Year, Name::Day, Name::Lang];
    problems.require(&["paths", "solutions"], &paths.solutions, Context::SourcePath, &all);
    problems.template(&["paths", "state"], &paths.state, Context::Workspace);
}

fn check_profile(name: &str, profile: &Profile, problems: &mut Problems) {
    let at = |key| ["profiles", name, key];
    let mut letters = name.chars();
    let valid_name = letters.next().is_some_and(|c| c.is_ascii_lowercase())
        && letters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid_name {
        problems.add(&["profiles", name], "profile names match [a-z][a-z0-9-]*");
    }

    let all = [Name::Year, Name::Day, Name::Lang];
    for (key, text) in [("dir", &profile.dir), ("file", &profile.file)] {
        if let Some(text) = text {
            problems.require(&at(key), text, Context::SourcePath, &all);
        }
    }
    match profile.layout {
        Layout::File => {
            if profile.file.is_none() {
                problems.add(&["profiles", name], "layout 'file' needs 'file'");
            }
            if profile.ext.is_none() {
                problems.add(&["profiles", name], "layout 'file' needs 'ext'");
            }
        }
        Layout::Dir => {
            if profile.file.is_some() {
                problems.add(&at("file"), "'file' is only for layout 'file'");
            }
        }
    }
    // These become parts of paths, so they may not move to another directory.
    if profile.ext.as_deref().is_some_and(|ext| ext.contains(['/', '\\']) || ext.contains("..")) {
        problems.add(&at("ext"), "must not contain '/', '\\' or '..'");
    }
    if let Some(main) = &profile.main
        && !Path::new(main).components().all(|part| matches!(part, Component::Normal(_)))
    {
        problems.add(&at("main"), "must be a relative path without '..'");
    }
    if let Some(template) = &profile.template {
        problems.template(&at("template"), template, Context::SourcePath);
        // Amendment A24. A `..` that only appears once expanded is caught then.
        if workspace::climbs(Path::new(template)) {
            problems.add(&at("template"), "must not contain '..'");
        }
    }
    problems.template(&at("cwd"), &profile.cwd, Context::Build);
    if let Some(mode) = &profile.mode
        && !u32::from_str_radix(mode, 8).is_ok_and(|bits| bits <= 0o7777)
    {
        problems.add(&at("mode"), "must be an octal permission such as \"755\"");
    }
    if let Some(check) = &profile.check {
        problems.command(&at("check"), check, Context::Workspace);
    }
    for (key, steps) in [("build", &profile.build), ("clean", &profile.clean)] {
        if let Some(steps) = steps {
            problems.steps(&at(key), steps);
        }
    }
    for (key, globs) in [
        ("stale_check", &profile.stale_check),
        ("watch", &profile.watch.globs),
        ("watch", &profile.watch.ignore),
    ] {
        for glob in globs {
            problems.template(&at(key), glob, Context::Build);
        }
    }
    check_run(name, profile, problems);
    check_output(name, &profile.output, problems);
}

/// `run`, `test`, `env`, `input` and `parts`.
fn check_run(name: &str, profile: &Profile, problems: &mut Problems) {
    let at = |key| ["profiles", name, key];
    let Some(run) = &profile.run else {
        problems.add(&["profiles", name], "'run' is required");
        return;
    };
    let commands = run_commands(run);
    for command in &commands {
        problems.command(&at("run"), command, Context::Run);
    }
    if let Some(test) = &profile.test {
        problems.command(&at("test"), test, Context::Run);
    }
    for value in profile.env.values() {
        problems.template(&at("env"), value, Context::Run);
    }
    if profile.input == InputMode::Placeholder
        && !commands.iter().all(|command| mentions(command, &Name::Input))
    {
        problems.add(&at("run"), "input = \"placeholder\" needs {input}");
    }
    let per_part = matches!(run, Run::PerPart(per) if per.one.is_some() && per.two.is_some());
    if profile.parts == Parts::SeparateBin && !per_part {
        problems
            .add(&at("run"), "parts = \"separate-bin\" needs a table with keys \"1\" and \"2\"");
    }
    if profile.parts != Parts::SeparateBin && matches!(run, Run::PerPart(_)) {
        problems.add(&at("run"), "a table of commands needs parts = \"separate-bin\"");
    }
    // Amendment A17: one process serves both parts, so there is no part.
    if profile.parts == Parts::BothLines {
        let in_env =
            profile.env.values().any(|v| Template::parse(v).is_ok_and(|t| t.uses(&Name::Part)));
        let in_commands =
            commands.iter().copied().chain(&profile.test).any(|c| mentions(c, &Name::Part));
        if in_env || in_commands {
            problems.add(&["profiles", name], "{part} is not available with \"both-lines\"");
        }
    }
}

fn check_output(name: &str, rule: &str, problems: &mut Problems) {
    let key = ["profiles", name, "output"];
    let (kind, argument) = match rule.split_once(':') {
        Some((kind, argument)) => (kind, Some(argument)),
        None => (rule, None),
    };
    match (kind, argument) {
        ("last-line" | "first-line", None) => {}
        ("prefix" | "json", Some(text)) if !text.is_empty() => {}
        ("file", Some(path)) if !path.is_empty() => {
            problems.template(&key, path, Context::Run);
        }
        ("regex", _) => problems.add(&key, "'regex:' rules are not available yet"),
        _ => problems.add(&key, format!("unknown output rule \"{rule}\"")),
    }
}
