use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{Review, record, require, review};
use crate::error::{BefanaError, ErrorKind};
use crate::workspace::Workspace;

const CONFIG: &str = "[befana]\neditor = \"ed\"\n[profiles.sh]\nrun = [\"sh\", \"{file}\"]\n\
                      template = \"templates/a.sh\"\n";

struct Fixture {
    temp: TempDir,
}

impl Fixture {
    fn new(config: &str) -> Self {
        let this = Self { temp: tempfile::tempdir().unwrap() };
        this.write("w/befana.toml", config);
        this.write("w/templates/a.sh", "echo 1\n");
        this
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.temp.path().canonicalize().unwrap().join(relative)
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.temp.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn env(&self) -> impl Fn(&str) -> Option<OsString> + use<> {
        let home = self.path("home");
        move |name| (name == "HOME").then(|| OsString::from(&home))
    }

    fn open(&self) -> Workspace {
        Workspace::open(&self.path("w"), None, &self.env()).unwrap()
    }

    fn review(&self) -> Result<Review, BefanaError> {
        review(&self.open(), &self.env())
    }

    fn require(&self) -> Result<(), BefanaError> {
        require(&self.open(), &self.env())
    }

    fn approve(&self) {
        record(&self.path("w"), &self.review().unwrap().hash, &self.env()).unwrap();
    }
}

#[test]
fn an_untrusted_workspace_is_refused_until_approved() {
    let fixture = Fixture::new(CONFIG);
    let error = fixture.require().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Config);
    assert_eq!(error.to_string(), "this workspace is not trusted");
    fixture.approve();
    fixture.require().unwrap();
}

#[test]
fn any_change_to_the_configuration_or_templates_revokes_trust() {
    let changes: [(&str, &str); 4] = [
        ("w/befana.toml", &format!("{CONFIG}\n")),
        ("w/templates/a.sh", "echo 2\n"),
        ("w/templates/new", ""),
        ("w/templates/deep/.befana-template.toml", "post_new = [[\"x\"]]\n"),
    ];
    for (file, contents) in changes {
        let fixture = Fixture::new(CONFIG);
        fixture.approve();
        fixture.write(file, contents);
        let error = fixture.require().unwrap_err();
        assert!(error.to_string().contains("changed"), "{file}: {error}");
    }
}

#[test]
fn the_user_configuration_is_not_part_of_the_hash() {
    let fixture = Fixture::new(CONFIG);
    fixture.approve();
    fixture.write("home/.config/befana/config.toml", "[befana]\ncontact = \"me\"\n");
    fixture.require().unwrap();
}

#[test]
fn templates_elsewhere_in_the_repository_are_covered() {
    for template in ["scaffold/a.sh", "scaffold/{year}.sh"] {
        let config = format!("[profiles.sh]\nrun = \"x\"\ntemplate = \"{template}\"\n");
        let fixture = Fixture::new(&config);
        fixture.write("w/scaffold/a.sh", "1");
        fixture.approve();
        fixture.write("w/scaffold/a.sh", "2");
        assert!(fixture.require().is_err(), "{template}");
    }
}

#[test]
fn every_command_of_the_repository_is_listed_and_escaped() {
    let config = "[befana]\neditor = \"ed\"\n[profiles.sh]\n\
                  run = [\"echo\", \"\\u001b[2K\\u202e\"]\nenv = { A = \"b\" }\nbuild = [[\"cc\"]]\n";
    let fixture = Fixture::new(config);
    fixture.write("w/templates/.befana-template.toml", "post_new = [[\"make\"]]\n");
    let commands = fixture.review().unwrap().commands;
    let all = commands.join("\n");
    assert!(all.chars().all(|c| c == '\n' || c == ' ' || c.is_ascii_graphic()), "{all}");
    let expected =
        ["befana.editor", "profiles.sh.run", "profiles.sh.env", "profiles.sh.build", "post_new"];
    for expected in expected.into_iter().chain(["cc", "make"]) {
        assert!(all.contains(expected), "{expected} is missing from {all}");
    }
}

#[cfg(unix)]
#[test]
fn templates_may_not_reach_outside_the_workspace() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new(CONFIG);
    fixture.write("secret", "key");
    symlink(fixture.path("secret"), fixture.path("w/templates/leak")).unwrap();
    assert_eq!(fixture.review().unwrap_err().kind(), ErrorKind::Config);

    let absolute = fixture.path("secret");
    let absolute = Path::display(&absolute);
    let config = format!("[profiles.sh]\nrun = \"x\"\ntemplate = \"{absolute}\"\n");
    let fixture = Fixture::new(&config);
    assert!(fixture.review().unwrap_err().to_string().contains("outside"));
}

#[test]
fn renaming_a_template_revokes_trust() {
    let fixture = Fixture::new(CONFIG);
    fixture.approve();
    fs::rename(fixture.path("w/templates/a.sh"), fixture.path("w/templates/b.sh")).unwrap();
    let error = fixture.require().unwrap_err();
    assert!(error.to_string().contains("changed"), "{error}");
}

#[cfg(unix)]
#[test]
fn the_trust_record_is_readable_by_the_user_alone() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = Fixture::new(CONFIG);
    fixture.approve();
    let store = fixture.path("home/.local/share/befana/trust");
    let records: Vec<_> = fs::read_dir(store).unwrap().map(Result::unwrap).collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].metadata().unwrap().permissions().mode() & 0o777, 0o600);
}
