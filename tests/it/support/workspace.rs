//! A throwaway workspace with its own home directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

/// Nothing listens here, so a test that forgets to start a fake server fails
/// instead of reaching the real site.
const NO_SERVER: &str = "http://127.0.0.1:9";

/// A temporary directory holding `home/` and `work/`, removed on drop.
pub(crate) struct TempWorkspace {
    root: TempDir,
}

impl TempWorkspace {
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().expect("create a temporary directory");
        let this = Self { root };
        for dir in [this.home(), this.work()] {
            fs::create_dir_all(dir).expect("create the workspace directories");
        }
        this
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    pub(crate) fn work(&self) -> PathBuf {
        self.root.path().join("work")
    }

    /// Writes a file under `work/`, creating its parent directories.
    pub(crate) fn write(&self, relative: impl AsRef<Path>, contents: &str) -> PathBuf {
        let path = self.work().join(relative);
        let parent = path.parent().expect("a file path has a parent");
        fs::create_dir_all(parent).expect("create the parent directories");
        fs::write(&path, contents).expect("write the file");
        path
    }

    /// The built binary, run in `work/` with a cleared environment, so that no
    /// session, setting, editor or pager of the user's reaches it. It cannot
    /// reach the real site either.
    pub(crate) fn befana(&self) -> Command {
        let home = self.home();
        let mut command = Command::new(env!("CARGO_BIN_EXE_befana"));
        command
            .current_dir(self.work())
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("APPDATA", home.join("AppData"))
            .env("BEFANA_BASE_URL", NO_SERVER);
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        command
    }
}
