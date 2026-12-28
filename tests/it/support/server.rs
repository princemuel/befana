//! A fake Advent of Code server on a loopback port.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Longest wait for a slow or silent client.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// Largest request body the server reads.
const BODY_LIMIT: u64 = 1024 * 1024;

/// A canned reply.
#[derive(Clone)]
pub(crate) struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    pub(crate) fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self { status, headers: Vec::new(), body: body.into() }
    }

    pub(crate) fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

/// A request the server received.
#[derive(Clone)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Request {
    /// The first header with this name, ignoring case.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct State {
    routes: HashMap<(String, String), VecDeque<Response>>,
    requests: Vec<Request>,
}

/// Serves canned replies and records every request. Stops when dropped.
pub(crate) struct FakeServer {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeServer {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind a loopback port");
        let address = listener.local_addr().expect("read the local address");
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = thread::spawn({
            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
            move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    // A client that hangs up early is its own test failure.
                    if let Ok(stream) = stream {
                        _ = serve(&stream, &state);
                    }
                }
            }
        });
        Self { address, state, stop, thread: Some(thread) }
    }

    /// The value for `BEFANA_BASE_URL`.
    pub(crate) fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// The address to connect to directly.
    pub(crate) const fn address(&self) -> SocketAddr {
        self.address
    }

    /// Queues a reply for a route. Replies are served in the order queued and
    /// the last one repeats. An unknown route gets 404.
    pub(crate) fn on(&self, method: &str, path: &str, response: Response) {
        let route = (method.to_owned(), path.to_owned());
        lock(&self.state).routes.entry(route).or_default().push_back(response);
    }

    /// Every request so far, oldest first.
    pub(crate) fn requests(&self) -> Vec<Request> {
        lock(&self.state).requests.clone()
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // `accept` is blocking, so connect once to wake it.
        if TcpStream::connect(self.address).is_ok()
            && let Some(thread) = self.thread.take()
        {
            _ = thread.join();
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads one request, records it and writes the reply.
fn serve(stream: &TcpStream, state: &Mutex<State>) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let request = read_request(&mut BufReader::new(stream))?;

    let response = {
        let mut state = lock(state);
        let route = (request.method.clone(), request.path.clone());
        state.requests.push(request);
        let queued = state.routes.get_mut(&route).and_then(|queue| {
            if queue.len() > 1 { queue.pop_front() } else { queue.front().cloned() }
        });
        queued.unwrap_or_else(|| Response::new(404, "not found"))
    };

    // Build the whole reply first, so that it goes out in one write.
    let mut reply = Vec::new();
    write!(reply, "HTTP/1.1 {} Fake\r\n", response.status)?;
    for (name, value) in &response.headers {
        write!(reply, "{name}: {value}\r\n")?;
    }
    write!(reply, "Content-Length: {}\r\nConnection: close\r\n\r\n", response.body.len())?;
    reply.extend_from_slice(&response.body);

    let mut writer = stream;
    writer.write_all(&reply)
}

fn read_request(reader: &mut impl io::BufRead) -> io::Result<Request> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let (method, path) = (method.to_owned(), path.to_owned());

    let mut headers = Vec::new();
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.split_once(':') else { break };
        headers.push((name.to_owned(), value.trim().to_owned()));
    }

    let mut request = Request { method, path, body: Vec::new(), headers };
    let length = request.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    reader.take(BODY_LIMIT.min(length)).read_to_end(&mut request.body)?;
    Ok(request)
}
