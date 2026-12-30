//! Finding the workspace and expanding its path templates (spec §2.2, §5.4).

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::config::template::{Name, Template};
use crate::config::{self, Loaded, Source};
use crate::error::{BefanaError, ErrorKind};

/// The file that marks a workspace root.
pub const PROJECT_FILE: &str = "befana.toml";

/// Reads an environment variable. Passed in so that tests need no globals.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The values a path template may name, besides `{root}` and `{env:..}`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vars<'a> {
    /// `{year}`
    pub year: Option<u16>,
    /// `{day}`
    pub day: Option<u8>,
    /// `{lang}`
    pub lang: Option<&'a str>,
    /// `{ext}`
    pub ext: Option<&'a str>,
}

/// An open workspace.
#[derive(Debug)]
pub struct Workspace {
    /// Absolute, symlink-free root directory.
    pub root: PathBuf,
    /// The project configuration as read.
    pub project: Source,
    /// The merged configuration.
    pub loaded: Loaded,
}

impl Workspace {
    /// Discovers the workspace at or above `start` and loads its
    /// configuration. `file` replaces the project file (`--config`) but does
    /// not move the root.
    ///
    /// # Errors
    ///
    /// Returns a configuration error when there is no workspace or the
    /// configuration is invalid.
    pub fn open(start: &Path, file: Option<&Path>, env: Env<'_>) -> Result<Self, BefanaError> {
        let root = discover(start)?;
        let default = root.join(PROJECT_FILE);
        // `--config` is relative to where the search started, like `-C`.
        let project = Source::read(&file.map_or(default, |file| start.join(file)))?;
        let user = match user_config(env) {
            Some(path) => Source::read_optional(&path)?,
            None => None,
        };
        let lang = text(env, "BEFANA_LANG");
        let loaded = config::load(user.as_ref(), &project, lang.as_deref())?;
        Ok(Self { root, project, loaded })
    }

    /// Expands a path template; relative results are under the root.
    ///
    /// # Errors
    ///
    /// Returns a configuration error when a value or variable is missing.
    pub fn expand(
        &self,
        template: &str,
        vars: Vars<'_>,
        env: Env<'_>,
    ) -> Result<PathBuf, BefanaError> {
        expand(&self.root, template, vars, env)
    }

    /// Expands the `template` path of the profile `name`. Trust covers what
    /// the fixed part of that path names, so the result may hold no `..` that
    /// would lead elsewhere (amendment A24).
    ///
    /// # Errors
    ///
    /// Returns a configuration error when the path cannot be expanded or holds
    /// a `..` component.
    pub fn expand_template(
        &self,
        name: &str,
        template: &str,
        vars: Vars<'_>,
        env: Env<'_>,
    ) -> Result<PathBuf, BefanaError> {
        let path = self.expand(template, vars, env)?;
        if climbs(&path) {
            let message = format!("profiles.{name}.template must not contain '..'");
            return Err(BefanaError::new(ErrorKind::Config, message));
        }
        Ok(path)
    }

    /// Expands a path befana will write to and applies spec S5. `key` is the
    /// configuration key that supplied `template`.
    ///
    /// Only the user's own configuration may name a place outside the
    /// workspace. A path from the project file, or a default, must stay inside,
    /// symlinks included.
    ///
    /// # Errors
    ///
    /// Returns a configuration error when the path cannot be expanded or
    /// leaves the workspace without the user's say.
    pub fn expand_for_write(
        &self,
        key: &[&str],
        template: &str,
        vars: Vars<'_>,
        env: Env<'_>,
    ) -> Result<PathBuf, BefanaError> {
        let path = self.expand(template, vars, env)?;
        let inside = path.starts_with(&self.root) && !climbs(&path);
        if inside || self.loaded.project_sets(key) { contain(&self.root, &path) } else { Ok(path) }
    }
}

/// Whether the path has a `..` component.
pub(crate) fn climbs(path: &Path) -> bool {
    path.components().any(|part| part == Component::ParentDir)
}

/// Returns `path` if it stays under `root`, which must be absolute and free of
/// symlinks: no `..`, and no existing part that links outside.
///
/// # Errors
///
/// Returns a configuration error otherwise, a dangling link included.
pub fn contain(root: &Path, path: &Path) -> Result<PathBuf, BefanaError> {
    let outside = || {
        let message = format!("{} leads outside the workspace", path.display());
        BefanaError::new(ErrorKind::Config, message)
    };
    if climbs(path) || !path.starts_with(root) {
        return Err(outside());
    }
    // The deepest part that exists decides where the rest would be created.
    let existing = path.ancestors().find(|part| part.symlink_metadata().is_ok());
    let real = existing.ok_or_else(outside)?.canonicalize();
    let real = real.map_err(|error| outside().with_source(error))?;
    if real.starts_with(root) { Ok(path.to_owned()) } else { Err(outside()) }
}

/// The nearest ancestor of `start`, itself included, that holds a
/// `befana.toml`.
///
/// # Errors
///
/// Returns a configuration error when `start` cannot be resolved or no
/// ancestor has the file.
pub fn discover(start: &Path) -> Result<PathBuf, BefanaError> {
    let start = start.canonicalize().map_err(|error| {
        BefanaError::new(ErrorKind::Config, format!("cannot open {}", start.display()))
            .with_source(error)
    })?;
    let found = start.ancestors().find(|dir| dir.join(PROJECT_FILE).is_file());
    found.map(Path::to_owned).ok_or_else(|| {
        BefanaError::new(ErrorKind::Config, "no workspace found")
            .with_hint("run 'befana init' in your workspace directory")
    })
}

/// A variable that is set, non-empty and UTF-8.
#[must_use]
pub fn text(env: Env<'_>, name: &str) -> Option<String> {
    env(name)?.into_string().ok().filter(|value| !value.is_empty())
}

/// A variable holding a directory; empty counts as unset.
#[must_use]
pub fn directory(env: Env<'_>, name: &str) -> Option<PathBuf> {
    env(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// Where the user configuration lives, if a home can be determined.
#[must_use]
pub fn user_config(env: Env<'_>) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        directory(env, "APPDATA")?
    } else {
        // The XDG rules say to ignore a relative value.
        match directory(env, "XDG_CONFIG_HOME").filter(|path| path.is_absolute()) {
            Some(path) => path,
            None => directory(env, "HOME")?.join(".config"),
        }
    };
    Some(base.join("befana").join("config.toml"))
}

/// Expands `template` against `root`: a leading `~` is the home directory and
/// other relative results are under `root`.
///
/// # Errors
///
/// Returns a configuration error when a value or variable is missing, or for
/// `~name`, which is not supported.
pub fn expand(
    root: &Path,
    template: &str,
    vars: Vars<'_>,
    env: Env<'_>,
) -> Result<PathBuf, BefanaError> {
    let fail = |message: String| {
        BefanaError::new(ErrorKind::Config, format!("path \"{template}\": {message}"))
    };
    // Only a `~` written in the template expands, never one from a variable.
    let (base, rest) = match template.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = directory(env, "HOME").ok_or_else(|| fail("HOME is not set".to_owned()))?;
            (home, rest.trim_start_matches('/'))
        }
        Some(_) => return Err(fail("only '~' and '~/' are supported".to_owned())),
        None => (root.to_owned(), template),
    };
    let value = |name: &Name| match name {
        Name::Year => vars.year.map(|year| year.to_string()),
        Name::Day => vars.day.map(|day| day.to_string()),
        Name::Lang => vars.lang.map(str::to_owned),
        Name::Ext => vars.ext.map(str::to_owned),
        Name::Root => root.to_str().map(str::to_owned),
        _ => None,
    };
    let rendered =
        Template::parse(rest).and_then(|t| t.render(value, |var| text_or_empty(env, var)));
    let rendered = rendered.map_err(fail)?;
    Ok(base.join(rendered))
}

/// `{env:NAME}` distinguishes an empty variable from an unset one.
fn text_or_empty(env: Env<'_>, name: &str) -> Option<String> {
    env(name)?.into_string().ok()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::path::Path;

    use super::{Vars, Workspace, expand};
    use crate::error::ErrorKind;

    fn env(name: &str) -> Option<OsString> {
        match name {
            "HOME" => Some("/home/u".into()),
            "DATA" => Some("/data".into()),
            _ => None,
        }
    }

    #[test]
    fn expands_the_templates_of_spec_5() {
        let root = Path::new("/w");
        let vars = Vars { year: Some(2024), day: Some(5), lang: Some("python"), ext: Some("py") };
        let cases = [
            ("inputs/{year}/{day:02}.txt", "/w/inputs/2024/05.txt"),
            ("{year}/day{day:02}/{lang}/", "/w/2024/day05/python/"),
            ("{year}/day{day:02}/{lang}.{ext}", "/w/2024/day05/python.py"),
            ("~/befana-private/{year}/{day:02}.txt", "/home/u/befana-private/2024/05.txt"),
            ("{root}/.befana/", "/w/.befana/"),
            ("{env:DATA}/{day}", "/data/5"),
            ("{env:NONE:-~}/x", "/w/~/x"),
        ];
        for (template, expected) in cases {
            let path = expand(root, template, vars, &env).unwrap();
            assert_eq!(path, Path::new(expected), "{template}");
        }
        for template in ["~bob/x", "{env:NONE}", "{year}"] {
            let error = expand(root, template, Vars::default(), &env).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::Config, "{template}");
        }
    }

    #[test]
    fn the_nearest_ancestor_with_a_project_file_is_the_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let deep = root.join("a/b");
        fs::create_dir_all(&deep).unwrap();
        let none = |_: &str| None;
        let missing = Workspace::open(&deep, None, &none).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::Config);

        fs::write(root.join("befana.toml"), "").unwrap();
        assert_eq!(Workspace::open(&deep, None, &none).unwrap().root, root);
        fs::write(root.join("a/befana.toml"), "").unwrap();
        assert_eq!(Workspace::open(&deep, None, &none).unwrap().root, root.join("a"));

        // `--config` replaces the file, not the root.
        fs::write(deep.join("other.toml"), "[befana]\ncontact = \"c\"\n").unwrap();
        let opened = Workspace::open(&deep, Some(Path::new("other.toml")), &none).unwrap();
        assert_eq!(opened.root, root.join("a"));
        assert_eq!(opened.loaded.config.befana.contact, "c");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_may_write_outside_the_workspace() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let (root, outside, home) = (base.join("w"), base.join("out"), base.join("home"));
        for dir in [&root, &outside, &home.join(".config/befana")] {
            fs::create_dir_all(dir).unwrap();
        }
        symlink(&outside, root.join("link")).unwrap();
        symlink(base.join("gone"), root.join("dangling")).unwrap();
        fs::write(
            home.join(".config/befana/config.toml"),
            "[paths]\ninputs = \"~/private/{year}/{day}\"\n",
        )
        .unwrap();
        let env = |name: &str| (name == "HOME").then(|| OsString::from(&home));
        let vars = Vars { year: Some(2024), day: Some(5), ..Vars::default() };

        fs::write(root.join("befana.toml"), "").unwrap();
        let workspace = Workspace::open(&root, None, &env).unwrap();
        let write = |workspace: &Workspace, template: &str| {
            workspace.expand_for_write(&["paths", "inputs"], template, vars, &env)
        };
        let inputs = &workspace.loaded.config.paths.inputs;
        assert_eq!(write(&workspace, inputs).unwrap(), home.join("private/2024/5"));
        // Even the user's say does not cover a link inside the repository.
        for template in ["link/x", "dangling/x", "dangling"] {
            assert!(write(&workspace, template).is_err(), "{template}");
        }
        assert_eq!(write(&workspace, "in/{day}").unwrap(), root.join("in/5"));

        let hostile = "[paths]\ninputs = \"~/{year}/{day}\"\n";
        fs::write(root.join("befana.toml"), hostile).unwrap();
        let workspace = Workspace::open(&root, None, &env).unwrap();
        for template in ["~/{year}/{day}", "../{day}", "/etc/{day}", "a/../../{day}", "link/{day}"]
        {
            let error = write(&workspace, template).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::Config, "{template}");
        }
    }
}
