//! The binary's observable behaviour, and the helpers that observe it.

use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;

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
