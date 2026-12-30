//! Workspace trust (spec S3): commands from a repository run only after the
//! user has approved the exact configuration and templates that hold them.
//!
//! The hash covers the project configuration and every template file. The user
//! configuration is the user's own and is left out.

use core::fmt::Write as _;
use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::{fs, process};

use sha2::{Digest as _, Sha256};
use toml::{Table, Value};

use crate::config::template::{Name, Template};
use crate::error::{BefanaError, ErrorKind};
use crate::target::FIRST_YEAR;
use crate::workspace::{self, Env, Vars, Workspace};

const TEMPLATE_DIR: &str = "templates";
const MANIFEST: &str = ".befana-template.toml";

/// What approving a workspace would approve.
#[derive(Debug)]
pub struct Review {
    /// Lower-case hex SHA-256.
    pub hash: String,
    /// Every command the repository supplies, one printable line each.
    pub commands: Vec<String>,
}

/// Hashes the configuration and templates and lists their commands.
///
/// # Errors
///
/// Returns a configuration error when a template cannot be read or covered,
/// or reaches outside the workspace.
pub fn review(workspace: &Workspace, env: Env<'_>) -> Result<Review, BefanaError> {
    let files = template_files(workspace, env)?;

    let mut hasher = Sha256::new();
    // Lengths come first, so that no two sets of files hash alike.
    let mut feed = |bytes: &[u8]| {
        hasher.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
        hasher.update(bytes);
    };
    feed(b"befana-trust-v1");
    feed(workspace.project.text.as_bytes());
    for (name, content) in &files {
        feed(name.as_os_str().as_encoded_bytes());
        feed(content);
    }
    let hash = hex(&hasher.finalize());

    Ok(Review { hash, commands: commands(&workspace.loaded.project, &files) })
}

/// Refuses a workspace whose current hash was never approved. Every command
/// that runs something from the repository calls this first.
///
/// # Errors
///
/// Returns a configuration error when the workspace is not trusted.
pub fn require(workspace: &Workspace, env: Env<'_>) -> Result<(), BefanaError> {
    let current = review(workspace, env)?.hash;
    let store = store_path(&workspace.root, env)?;
    let recorded = match fs::read_to_string(&store) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(store_error("read", &store, error)),
    };
    let message = match recorded.as_deref().and_then(|text| text.lines().next()) {
        Some(approved) if approved == current => return Ok(()),
        Some(_) => "befana.toml or a template changed since this workspace was trusted",
        None => "this workspace is not trusted",
    };
    Err(BefanaError::new(ErrorKind::Config, message)
        .with_hint("review its commands with 'befana trust'"))
}

/// Records `hash` as approved for the workspace at `root`.
///
/// # Errors
///
/// Returns a configuration error when the record cannot be written.
pub fn record(root: &Path, hash: &str, env: Env<'_>) -> Result<(), BefanaError> {
    let store = store_path(root, env)?;
    // One file per workspace: nothing to lock and nothing to merge.
    let temporary = store.with_extension(format!("tmp{}", process::id()));
    let content = format!("{hash}\n{}\n", printable(&root.to_string_lossy()));
    write_private(&temporary, &store, content.as_bytes())
        .map_err(|error| store_error("write", &store, error))
}

/// Writes through a temporary file, readable by the user alone.
fn write_private(temporary: &Path, target: &Path, content: &[u8]) -> io::Result<()> {
    let mut directory = fs::DirBuilder::new();
    directory.recursive(true);
    let mut file = fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
        directory.mode(0o700);
        file.mode(0o600);
    }
    if let Some(parent) = target.parent() {
        directory.create(parent)?;
    }
    let written = file.open(temporary).and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(temporary, target)
    });
    if written.is_err() {
        // The first failure is the one worth reporting.
        _ = fs::remove_file(temporary);
    }
    written
}

fn store_error(action: &str, path: &Path, error: io::Error) -> BefanaError {
    let message = format!("cannot {action} {}", path.display());
    BefanaError::new(ErrorKind::Config, message).with_source(error)
}

/// `<data directory>/befana/trust/<hash of the root path>`
fn store_path(root: &Path, env: Env<'_>) -> Result<PathBuf, BefanaError> {
    let base = if cfg!(windows) {
        workspace::directory(env, "APPDATA")
    } else {
        workspace::directory(env, "XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| Some(workspace::directory(env, "HOME")?.join(".local/share")))
    };
    let base = base.filter(|path| path.is_absolute()).ok_or_else(|| {
        BefanaError::new(ErrorKind::Config, "cannot find the data directory; set HOME")
    })?;
    let key = hex(&Sha256::digest(root.as_os_str().as_encoded_bytes()));
    Ok(base.join("befana").join("trust").join(key))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        // Writing to a `String` cannot fail.
        _ = write!(out, "{byte:02x}");
        out
    })
}

/// `text` with control and non-ASCII characters escaped, so that a repository
/// cannot hide or disguise part of a command on the terminal (spec S4).
#[must_use]
pub fn printable(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if c == ' ' || c.is_ascii_graphic() {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
        out
    })
}

type Files = BTreeMap<PathBuf, Vec<u8>>;

/// `templates/` and every profile's template path, keyed by path from the root.
fn template_files(workspace: &Workspace, env: Env<'_>) -> Result<Files, BefanaError> {
    let root = &workspace.root;
    let mut files = Files::new();
    collect(root, &root.join(TEMPLATE_DIR), &mut files)?;

    for (name, profile) in &workspace.loaded.config.profiles {
        let Some(template) = &profile.template else { continue };
        let from_project = workspace.loaded.project_sets(&["profiles", name, "template"]);
        // A year or day differs per target: cover the whole directory above.
        let varies = |part: &str| {
            Template::parse(part).is_ok_and(|t| t.uses(&Name::Year) || t.uses(&Name::Day))
        };
        let parts: Vec<_> = template.split('/').collect();
        let fixed: Vec<_> = parts.iter().copied().take_while(|&part| !varies(part)).collect();
        let vars = Vars { lang: Some(name), ext: profile.ext.as_deref(), ..Vars::default() };
        // The whole path, not only the part that is hashed, must stay put. Any
        // year and day will do, because digits cannot spell `..`.
        let sample = Vars { year: Some(FIRST_YEAR), day: Some(1), ..vars };
        workspace.expand_template(name, template, sample, env)?;
        let path = workspace.expand_template(name, &fixed.join("/"), vars, env)?;
        let narrowed = fixed.len() < parts.len();

        if !path.starts_with(root) {
            // The user's own files are theirs; a repository may not name them.
            if from_project {
                let message = format!("profiles.{name}.template is outside the workspace");
                return Err(BefanaError::new(ErrorKind::Config, message));
            }
        } else if narrowed && path == *root {
            let message =
                format!("profiles.{name}.template cannot be trusted; move it under templates/");
            return Err(BefanaError::new(ErrorKind::Config, message));
        } else {
            collect(root, &path, &mut files)?;
        }
    }
    Ok(files)
}

/// Adds the file at `path`, or every file below it. A missing path adds
/// nothing, and creating it later changes the hash.
fn collect(root: &Path, path: &Path, files: &mut Files) -> Result<(), BefanaError> {
    let fail = |error| store_error("read", path, error);
    let link = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(fail(error)),
    };
    let real = workspace::contain(root, path)?;
    let metadata = fs::metadata(&real).map_err(fail)?;
    if metadata.is_dir() && !link.is_symlink() {
        for entry in fs::read_dir(path).map_err(fail)? {
            collect(root, &entry.map_err(fail)?.path(), files)?;
        }
    } else if metadata.is_file() {
        let name = path.strip_prefix(root).unwrap_or(path).to_owned();
        files.insert(name, fs::read(path).map_err(fail)?);
    } else {
        // Linked directories could loop; pipes would block.
        let message = format!("{} is not a file or plain directory", path.display());
        return Err(BefanaError::new(ErrorKind::Config, message));
    }
    Ok(())
}

/// The commands written in the repository: its profiles, editor, pager and
/// the `post_new` steps of its template manifests.
fn commands(project: &Table, files: &Files) -> Vec<String> {
    let mut lines = Vec::new();
    let mut add = |key: String, value: Option<&Value>| {
        if let Some(value) = value {
            lines.push(printable(&format!("{key} = {value}")));
        }
    };
    let befana = project.get("befana").and_then(Value::as_table);
    for key in ["editor", "pager"] {
        add(format!("befana.{key}"), befana.and_then(|table| table.get(key)));
    }
    let profiles = project.get("profiles").and_then(Value::as_table);
    for (name, profile) in profiles.into_iter().flatten() {
        for key in ["check", "build", "run", "test", "clean", "cwd", "env"] {
            add(format!("profiles.{name}.{key}"), profile.get(key));
        }
    }
    for (path, content) in files {
        if path.file_name().is_some_and(|name| name == MANIFEST) {
            let manifest =
                str::from_utf8(content).ok().and_then(|t| toml::from_str::<Table>(t).ok());
            let steps = match &manifest {
                Some(table) => table.get("post_new").cloned(),
                None => Some(Value::String("unreadable manifest".to_owned())),
            };
            add(format!("{}: post_new", path.display()), steps.as_ref());
        }
    }
    lines
}

#[cfg(test)]
mod tests;
