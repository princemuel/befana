//! Configuration: reading, layering and validating (spec §3.3 and §5).

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Deserialize as _;
use toml::de::{DeTable, DeValue};
use toml::{Table, Value};

use crate::error::{BefanaError, ErrorKind};

pub mod pattern;
pub mod schema;
pub mod template;
mod validate;

pub use schema::Config;

/// The newest `schema` this binary understands.
pub const SCHEMA: i64 = 1;

/// The text of one configuration file.
#[derive(Debug)]
pub struct Source {
    /// Where it was read from.
    pub path: PathBuf,
    /// Exactly what was read; trust hashes these bytes.
    pub text: String,
}

impl Source {
    /// Reads a file.
    ///
    /// # Errors
    ///
    /// Returns a configuration error when it cannot be read as UTF-8.
    pub fn read(path: &Path) -> Result<Self, BefanaError> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self { path: path.to_owned(), text }),
            Err(error) => Err(unreadable(path, error)),
        }
    }

    /// Like [`Source::read`], but `None` for a file that does not exist.
    ///
    /// # Errors
    ///
    /// Returns a configuration error for any other failure.
    pub fn read_optional(path: &Path) -> Result<Option<Self>, BefanaError> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(Self { path: path.to_owned(), text })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(unreadable(path, error)),
        }
    }
}

fn unreadable(path: &Path, error: io::Error) -> BefanaError {
    BefanaError::new(ErrorKind::Config, format!("cannot read {}", path.display()))
        .with_source(error)
}

/// A validated configuration and where its parts came from.
#[derive(Debug)]
pub struct Loaded {
    /// The merged settings.
    pub config: Config,
    /// The project layer as written, for provenance and for `trust`.
    pub project: Table,
    /// Things to tell the user that are not errors.
    pub warnings: Vec<String>,
}

impl Loaded {
    /// Whether the project file sets this key, and so whether a repository,
    /// not the user, chose its value.
    #[must_use]
    pub fn project_sets(&self, key: &[&str]) -> bool {
        let Some((first, rest)) = key.split_first() else { return false };
        let mut value = self.project.get(*first);
        for part in rest {
            value = value.and_then(|v| v.as_table()).and_then(|table| table.get(*part));
        }
        value.is_some()
    }
}

/// Merges the user and project layers over the defaults, applies
/// `BEFANA_LANG` and validates the result.
///
/// # Errors
///
/// Returns a configuration error listing every problem with its file and line.
pub fn load(
    user: Option<&Source>,
    project: &Source,
    env_lang: Option<&str>,
) -> Result<Loaded, BefanaError> {
    let mut warnings = Vec::new();
    let mut merged = Table::new();
    let mut project_table = Table::new();
    for (source, is_project) in user.into_iter().map(|s| (s, false)).chain([(project, true)]) {
        let table = layer(source, &mut warnings)?;
        if is_project {
            project_table.clone_from(&table);
        }
        merge(&mut merged, table);
    }
    if let Some(lang) = env_lang {
        let mut befana = Table::new();
        befana.insert("default_lang".to_owned(), Value::String(lang.to_owned()));
        let mut over = Table::new();
        over.insert("befana".to_owned(), Value::Table(befana));
        merge(&mut merged, over);
    }
    let config = Config::deserialize(merged).map_err(|error| {
        BefanaError::new(ErrorKind::Config, format!("invalid configuration: {}", error.message()))
    })?;

    let problems = validate::validate(&config);
    if problems.is_empty() {
        return Ok(Loaded { config, project: project_table, warnings });
    }
    let lines: Vec<String> = problems
        .iter()
        .map(|problem| {
            let key = problem.key.join(".");
            let from_env = env_lang.is_some() && key == "befana.default_lang";
            let place = if from_env {
                "BEFANA_LANG".to_owned()
            } else {
                // The project layer wins, so look there first.
                locate(project, &problem.key)
                    .or_else(|| user.and_then(|source| locate(source, &problem.key)))
                    .unwrap_or_else(|| project.path.display().to_string())
            };
            format!("{place}: {key}: {}", problem.message)
        })
        .collect();
    Err(BefanaError::listing(ErrorKind::Config, lines))
}

/// Parses one file, checking its version, keys and types on its own so that
/// errors carry its line numbers.
fn layer(source: &Source, warnings: &mut Vec<String>) -> Result<Table, BefanaError> {
    let fail = |error: &toml::de::Error| {
        let place = match error.span() {
            Some(span) => at(source, span.start),
            None => source.path.display().to_string(),
        };
        BefanaError::new(ErrorKind::Config, format!("{place}: {}", error.message()))
    };
    let mut table: Table = toml::from_str(&source.text).map_err(|e| fail(&e))?;
    // Checked first: a newer file may well have keys this binary does not know.
    match table.get("schema").and_then(Value::as_integer) {
        Some(found) if found > SCHEMA => {
            let message = format!(
                "{}: schema {found} is newer than this befana understands",
                source.path.display()
            );
            return Err(BefanaError::new(ErrorKind::Config, message).with_hint("update befana"));
        }
        Some(found) if found < SCHEMA => warnings.push(format!(
            "{} uses an old schema; run 'befana config migrate'",
            source.path.display()
        )),
        _ => {}
    }
    // Amendment A10: `x-*` tables are the user's notes, at the top level only.
    let notes: Vec<String> = table
        .iter()
        .filter(|(key, value)| key.starts_with("x-") && value.is_table())
        .map(|(key, _)| key.clone())
        .collect();
    for key in &notes {
        table.remove(key);
    }
    // Deserialize from the text, not the table, to keep error positions. The
    // notes are blanked there by ignoring them in the parsed tree.
    let mut tree = DeTable::parse(&source.text).map_err(|e| fail(&e))?;
    let skipped: Vec<_> = tree
        .get_ref()
        .iter()
        .filter(|(key, _)| notes.iter().any(|note| note.as_str() == &**key.get_ref()))
        .map(|(key, _)| key.clone())
        .collect();
    for key in &skipped {
        tree.get_mut().remove(key);
    }
    Config::deserialize(toml::Deserializer::from(tree)).map_err(|mut error| {
        error.set_input(Some(&source.text));
        fail(&error)
    })?;
    // Amendment A25. Each layer is searched on its own, every string of it:
    // an overridden value, or one that is not a template yet, is refused too.
    if let Some((key, var)) = table.iter().find_map(|(key, value)| session_key(key, value)) {
        let place = locate(source, &key).unwrap_or_else(|| source.path.display().to_string());
        let message = format!("{place}: {}: {}", key.join("."), template::session_refusal(var));
        return Err(BefanaError::new(ErrorKind::Config, message));
    }
    Ok(table)
}

/// The key path of the first string at or below `value` that asks for a
/// session variable, with the variable.
fn session_key(key: &str, value: &Value) -> Option<(Vec<String>, &'static str)> {
    let (mut path, var) = match value {
        Value::String(text) => (Vec::new(), template::session_reference(text)?),
        // An array has no key of its own to report.
        Value::Array(items) => items
            .iter()
            .find_map(|item| session_key(key, item))
            .map(|(_, var)| (Vec::new(), var))?,
        Value::Table(table) => table.iter().find_map(|(key, value)| session_key(key, value))?,
        _ => return None,
    };
    path.insert(0, key.to_owned());
    Some((path, var))
}

/// Tables merge key by key; everything else replaces (spec §3.3).
fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(old)), Value::Table(new)) => merge(old, new),
            (_, value) => _ = base.insert(key, value),
        }
    }
}

/// `file:line` of a byte offset.
fn at(source: &Source, offset: usize) -> String {
    let before = source.text.as_bytes().iter().take(offset);
    let line = before.filter(|&&byte| byte == b'\n').count() + 1;
    format!("{}:{line}", source.path.display())
}

/// `file:line` of the deepest part of a key path that the file contains.
fn locate(source: &Source, key: &[String]) -> Option<String> {
    let tree = DeTable::parse(&source.text).ok()?;
    let mut table = tree.get_ref();
    let mut found = None;
    for part in key {
        let Some((name, value)) = table.iter().find(|(name, _)| name.get_ref() == part) else {
            break;
        };
        found = Some(name.span().start);
        match value.get_ref() {
            DeValue::Table(inner) => table = inner,
            _ => break,
        }
    }
    found.map(|offset| at(source, offset))
}

#[cfg(test)]
mod tests;
