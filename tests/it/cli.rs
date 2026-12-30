//! The binary's observable behaviour, and the helpers that observe it.

use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::process::Output;

use crate::support::{FakeServer, Response, TempWorkspace};

/// Sends a raw HTTP request and returns the whole reply.
fn send(server: &FakeServer, request: &str) -> String {
    let mut stream = TcpStream::connect(server.address()).expect("connect to the fake server");
    stream.write_all(request.as_bytes()).expect("send the request");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).expect("read the reply");
    reply
}

#[test]
fn fake_server_replays_replies_and_records_requests() {
    let server = FakeServer::start();
    assert!(server.base_url().starts_with("http://127.0.0.1:"));
    server.on("GET", "/a", Response::new(404, "early"));
    server.on("GET", "/a", Response::new(200, "open").with_header("X-Test", "yes"));

    let get = "GET /a HTTP/1.1\r\nCookie: session=fake\r\n\r\n";
    assert!(send(&server, get).ends_with("early"));
    for _ in 0..2 {
        let reply = send(&server, get);
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(reply.contains("X-Test: yes\r\n") && reply.ends_with("open"), "{reply}");
    }
    let post = "POST /b HTTP/1.1\r\nContent-Length: 3\r\n\r\nx=1";
    assert!(send(&server, post).starts_with("HTTP/1.1 404"));

    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0].header("cookie"), Some("session=fake"));
    let last = &requests[3];
    assert_eq!((last.method.as_str(), last.path.as_str()), ("POST", "/b"));
    assert_eq!(last.body, b"x=1");
}

#[test]
fn workspace_isolates_the_binary() {
    let workspace = TempWorkspace::new();
    let file = workspace.write("a/b.txt", "hi");
    assert!(file.starts_with(workspace.work()));

    let command = workspace.befana();
    assert_eq!(command.get_current_dir(), Some(workspace.work().as_path()));
    let home = workspace.home();
    let found = command.get_envs().find(|(name, _)| *name == "HOME");
    assert_eq!(found.and_then(|(_, value)| value), Some(home.as_os_str()));
    assert!(command.get_envs().any(|(name, value)| {
        name == "BEFANA_BASE_URL" && value.is_some_and(|v| v != OsStr::new(""))
    }));
}

#[test]
fn unbuilt_command_says_so_and_exits_1() {
    let output = TempWorkspace::new().befana().arg("doctor").output().expect("run befana");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, b"error: 'befana doctor' is not built yet\n");
}

#[test]
fn usage_errors_exit_2_and_follow_json() {
    let workspace = TempWorkspace::new();
    let output = workspace.befana().arg("nope").output().expect("run befana");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.starts_with(b"error: "));

    let output = workspace.befana().args(["nope", "--json"]).output().expect("run befana");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stderr, b"");
    assert!(output.stdout.starts_with(br#"{"error":{"kind":"usage","code":2,"#));
}

#[test]
fn help_exits_0() {
    let output = TempWorkspace::new().befana().arg("--help").output().expect("run befana");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.windows(8).any(|window| window == b"Commands"));
}

#[test]
fn version_prints_text_or_json() {
    let version = env!("CARGO_PKG_VERSION");
    let workspace = TempWorkspace::new();
    let cases = [
        (&["version"][..], format!("befana {version}\n")),
        (&["--version"][..], format!("befana {version}\n")),
        (&["version", "--json"][..], format!("{{\"version\":\"{version}\"}}\n")),
    ];
    for (args, expected) in cases {
        let output = workspace.befana().args(args).output().expect("run befana");
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{args:?}");
    }
}

#[test]
fn trust_needs_a_prompt_or_the_current_hash() {
    let workspace = TempWorkspace::new();
    workspace.write("befana.toml", "[profiles.sh]\nrun = [\"sh\", \"{file}\"]\n");
    let trust =
        |args: &[&str]| workspace.befana().arg("trust").args(args).output().expect("run befana");

    // No terminal: refused, `--yes` or not, after showing what needs approval.
    for args in [&[][..], &["--yes"][..]] {
        let output = trust(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("profiles.sh.run"));
    }
    let shown = String::from_utf8(trust(&["--dry-run"]).stdout).expect("UTF-8 output");
    let hash = shown.lines().find_map(|line| line.strip_prefix("hash: ")).expect("a hash line");

    assert_eq!(trust(&["--hash", "00"]).status.code(), Some(10));
    let store = workspace.home().join(".local/share/befana/trust");
    assert!(!store.exists(), "nothing is recorded before an approval");

    let approved = trust(&["--hash", hash, "--json"]);
    assert_eq!(approved.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&approved.stdout);
    assert!(stdout.contains("\"trusted\":true") && stdout.contains(hash), "{stdout}");
    assert_eq!(std::fs::read_dir(store).expect("read the trust store").count(), 1);
}

/// Runs `befana trust --dry-run` on a workspace holding `config`.
fn review(config: &str, env: &[(&str, &str)]) -> Output {
    let workspace = TempWorkspace::new();
    workspace.write("befana.toml", config);
    let mut command = workspace.befana();
    command.args(["trust", "--dry-run"]).envs(env.iter().copied());
    command.output().expect("run befana")
}

/// A profile whose template path is `template`.
fn with_template(template: &str) -> String {
    format!("[profiles.a]\nrun = \"x\"\ntemplate = \"{template}\"\n")
}

#[test]
fn a_template_path_may_not_climb_as_written_or_expanded() {
    let cases = [
        // As written: refused at load.
        "tpl/{year}/../../evil", "tpl/../x", "..",
        // Only once expanded: from a fallback or a variable.
        "tpl/{year}/{env:UNSET:-..}/x", "tpl/{env:UP}/x", "tpl/{day}/.{env:DOT}/x",
    ];
    for template in cases {
        let output = review(&with_template(template), &[("UP", ".."), ("DOT", ".")]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(10), "{template}: {stderr}");
        assert!(stderr.contains("template") && stderr.contains("'..'"), "{template}: {stderr}");
        assert_eq!(output.stdout, b"", "{template}");
    }
    // Dots that do not make a `..` component are ordinary names.
    for template in ["tpl/{year}/..x", "tpl/a..b/{day}"] {
        assert_eq!(review(&with_template(template), &[]).status.code(), Some(0), "{template}");
    }
}

#[test]
fn the_session_variables_are_refused_and_never_printed() {
    const SECRET: &str = "not-a-real-cookie";
    let env = [("BEFANA_SESSION", SECRET), ("BEFANA_SESSION_FILE", SECRET)];
    let user = "[profiles.a]\nrun = \"x\"\ntemplate = \"{env:BEFANA_SESSION}\"\n";
    // (user configuration, project configuration)
    let cases = [
        ("", with_template("befana.toml/{env:BEFANA_SESSION}")),
        ("", with_template("befana.toml/{env:befana_Session}")),
        ("", with_template("befana.toml/{env:BEFANA_SESSION:-x}")),
        ("", with_template("befana.toml/{env:Befana_Session_File:-}")),
        ("", "[profiles.a]\nrun = [\"echo\", \"{env:BEFANA_SESSION}\"]\n".to_owned()),
        // Not a template today, and still refused.
        ("", "[befana]\neditor = \"{env:BEFANA_SESSION_FILE}\"\n".to_owned()),
        // The user's layer too, even when the project replaces the value.
        (user, String::new()),
        (user, with_template("templates/a")),
    ];
    for (user, project) in cases {
        let workspace = TempWorkspace::new();
        workspace.write("befana.toml", &project);
        let config = workspace.home().join(".config/befana");
        std::fs::create_dir_all(&config).expect("create the user configuration directory");
        std::fs::write(config.join("config.toml"), user).expect("write the user configuration");
        for args in [&["trust", "--dry-run", "-v"][..], &["trust", "--dry-run", "--json"]] {
            let output = workspace.befana().args(args).envs(env).output().expect("run befana");
            let text = [output.stdout, output.stderr].concat();
            let text = String::from_utf8_lossy(&text);
            assert_eq!(output.status.code(), Some(10), "{user:?} {project:?}: {text}");
            assert!(text.contains("is refused"), "{user:?} {project:?}: {text}");
            assert!(!text.contains(SECRET), "{user:?} {project:?}: {text}");
        }
    }
    // Other variables stay available.
    let other = review(&with_template("tpl/{env:BEFANA_SESSIONS:-a}"), &env);
    assert_eq!(other.status.code(), Some(0));
}

#[test]
fn quiet_approval_by_hash_prints_nothing() {
    let workspace = TempWorkspace::new();
    workspace.write("befana.toml", "[profiles.sh]\nrun = [\"sh\", \"{file}\"]\n");
    let trust =
        |args: &[&str]| workspace.befana().arg("trust").args(args).output().expect("run befana");
    let shown = String::from_utf8(trust(&["--dry-run"]).stdout).expect("UTF-8 output");
    let hash = shown.lines().find_map(|line| line.strip_prefix("hash: ")).expect("a hash line");

    let wrong = trust(&["-q", "--hash", "00"]);
    assert_eq!((wrong.status.code(), wrong.stdout.as_slice()), (Some(10), &b""[..]));
    for args in [&["-q", "--hash", hash][..], &["--hash", hash, "-q", "--dry-run"]] {
        let output = trust(args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "", "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{args:?}");
    }
}

/// Whether the output could drive a terminal, newlines aside.
fn has_controls(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.chars().any(|c| (c.is_control() && c != '\n') || matches!(c, '\u{2028}'..='\u{202e}'))
}

#[test]
fn errors_escape_control_characters_from_the_repository() {
    // TOML escapes put the raw characters into names and values.
    let configs = [
        "[profiles.\"a\\u001b[2J\"]\nrun = \"x\"\n",
        "[befana]\n\"x\\nhint: forged\" = 1\n",
        "[profiles.a]\nrun = \"x\"\noutput = \"\\u009b2J\\u007f\\u202e\"\n",
        "[profiles.a]\nrun = \"{\\u001b]0;x\\u0007}\"\n",
    ];
    for config in configs {
        let workspace = TempWorkspace::new();
        workspace.write("befana.toml", config);
        for args in [&["trust", "-v"][..], &["trust", "--json"]] {
            let output = workspace.befana().args(args).output().expect("run befana");
            assert_eq!(output.status.code(), Some(10), "{config} {args:?}");
            for text in [&output.stdout, &output.stderr] {
                assert!(!has_controls(text), "{config} {args:?}: {text:?}");
                let text = String::from_utf8_lossy(text);
                assert!(!text.lines().any(|l| l.starts_with("hint: forged")), "{config}: {text}");
            }
        }
    }
    // Problems that befana itself lists still take a line each.
    let output = review("[befana]\nthrottle_ms = 1\n[profiles.a]\n", &[]);
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 2);
}

#[cfg(unix)]
#[test]
fn errors_and_warnings_escape_control_characters_in_file_names() {
    let workspace = TempWorkspace::new();
    workspace.write("d\u{1b}[2J/befana.toml", "schema = 0\n");
    let link = workspace.work().join("d\u{1b}[2J/templates/\u{1b}]0;x\u{7}");
    std::fs::create_dir_all(link.parent().expect("a parent")).expect("create templates/");
    std::os::unix::fs::symlink("/nonexistent", &link).expect("make a dangling link");

    let output = workspace.befana().args(["-C", "d\u{1b}[2J", "trust", "-v"]).output();
    let output = output.expect("run befana");
    assert_eq!(output.status.code(), Some(10));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("warning: ") && stderr.contains("error: "), "{stderr}");
    assert!(!has_controls(&output.stderr), "{stderr:?}");
}

#[test]
fn a_dry_run_with_the_right_hash_records_nothing() {
    let workspace = TempWorkspace::new();
    workspace.write("befana.toml", "");
    let trust =
        |args: &[&str]| workspace.befana().arg("trust").args(args).output().expect("run befana");
    let shown = String::from_utf8(trust(&["--dry-run"]).stdout).expect("UTF-8 output");
    let hash = shown.lines().find_map(|line| line.strip_prefix("hash: ")).expect("a hash line");

    assert_eq!(trust(&["-n", "--hash", hash]).status.code(), Some(0));
    assert!(!workspace.home().join(".local/share/befana").exists());
}
