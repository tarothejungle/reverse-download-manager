// Each integration test binary includes this module whole; unused halves are
// expected there.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Test-only HTTP/1.1 file server with Range support, running on an
/// ephemeral localhost port.
pub struct TestServer {
    pub url: String,
    requests: Arc<AtomicUsize>,
    part_requests: Arc<AtomicUsize>,
    shutdown: std::sync::mpsc::Sender<()>,
}

/// Cooperative gate for deterministic mid-transfer pauses: the server sends
/// the first body chunk, then blocks each subsequent chunk until the gate
/// opens. Cloned handle lives in the test.
#[derive(Clone)]
pub struct Gate(Arc<AtomicBool>);

impl Gate {
    pub fn new_closed() -> Self {
        Gate(Arc::new(AtomicBool::new(false)))
    }
    pub fn open(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    fn is_open(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl TestServer {
    pub fn start(path: impl AsRef<Path>) -> Self {
        Self::start_impl(path, Mode::Normal, None)
    }

    pub fn start_with_mode(path: impl AsRef<Path>, mode: Mode) -> Self {
        Self::start_impl(path, mode, None)
    }

    /// Gated mode: body chunks beyond the first wait on `gate`.
    pub fn start_gated(path: impl AsRef<Path>, gate: Gate) -> Self {
        Self::start_impl(path, Mode::Normal, Some(gate))
    }

    pub fn start_gated_with_mode(path: impl AsRef<Path>, mode: Mode, gate: Gate) -> Self {
        Self::start_impl(path, mode, Some(gate))
    }

    fn start_impl(path: impl AsRef<Path>, mode: Mode, gate: Option<Gate>) -> Self {
        let path: PathBuf = path.as_ref().to_path_buf();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();
        let part_requests = Arc::new(AtomicUsize::new(0));
        let part_request_count = part_requests.clone();
        let requests = Arc::new(AtomicUsize::new(0));
        let request_count = requests.clone();
        std::thread::spawn(move || {
            let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            // Counts non-probe requests (the engine probe always asks for
            // exactly Range: bytes=0-255).
            for stream in listener.incoming() {
                if shutdown_rx.try_recv().is_ok() {
                    return;
                }
                let Ok(mut stream) = stream else { continue };
                let path = path.clone();
                let mode = mode.clone();
                let part_request_count = part_request_count.clone();
                let request_count = request_count.clone();
                let gate = gate.clone();
                std::thread::spawn(move || {
                    let _ = handle(
                        &mut stream,
                        &path,
                        file_size,
                        &mode,
                        &part_request_count,
                        &request_count,
                        gate,
                    );
                });
            }
        });
        TestServer {
            url: format!("http://127.0.0.1:{port}/file.bin"),
            requests,
            part_requests,
            shutdown: shutdown_tx,
        }
    }

    pub fn part_request_count(&self) -> usize {
        self.part_requests.load(Ordering::SeqCst)
    }

    pub fn request_count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
    }
}

#[derive(Clone)]
pub enum Mode {
    /// Correct 200/206 responses.
    Normal,
    /// The first *part* request (not the engine probe) gets headers then the
    /// connection is dropped mid-body, exercising part-level retries.
    FailFirst,
    /// Range header ignored: always a plain 200 with the full body.
    NoRange,
    DropRange,
    RejectRange,
    DropAll,
    /// Range support without a validator, including during the probe.
    NoEtag,
    /// Temporarily reject all transfers while keeping the probe healthy.
    FailParts(Arc<AtomicBool>),
    /// The first part crawls. Part requests past `refuse_after` get a 403, like
    /// an expired link.
    SlowFirstPart { refuse_after: usize },
    /// Hold selected requests before headers, not just between body chunks.
    StallHeaders { gate: Gate, probe: bool },
    /// Fail transfers until the test releases a gated job-retry probe.
    RetryProbe {
        gate: Gate,
        probes: Arc<AtomicUsize>,
    },
}

fn handle(
    stream: &mut std::net::TcpStream,
    path: &Path,
    file_size: u64,
    mode: &Mode,
    part_request_count: &AtomicUsize,
    request_count: &AtomicUsize,
    gate: Option<Gate>,
) -> std::io::Result<()> {
    let request = read_request(stream)?;
    request_count.fetch_add(1, Ordering::SeqCst);
    if matches!(mode, Mode::DropAll) { return Ok(()); }
    if request.header("range").is_some() {
        match mode {
            Mode::DropRange => return Ok(()),
            Mode::RejectRange => return stream.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
            _ => {}
        }
    }

    if let Mode::RetryProbe { gate, probes } = mode {
        if is_probe(&request) && probes.fetch_add(1, Ordering::SeqCst) > 0 {
            while !gate.is_open() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    if !is_probe(&request) {
        // Drop the connection right after headers on the first *part*
        // request, never the engine probe, so part-level retries are
        // exercised without breaking resume validation.
        let attempt = part_request_count.fetch_add(1, Ordering::SeqCst);
        if mode.is_fail_first() && attempt == 0 {
            let head = "HTTP/1.1 206 Partial Content\r\nContent-Length: 1024\r\n";
            stream.write_all(head.as_bytes())?;
            return Ok(()); // drop without the body
        }
        if matches!(mode, Mode::SlowFirstPart { refuse_after } if attempt >= *refuse_after) {
            stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        }
        if matches!(mode, Mode::FailParts(fail) if fail.load(Ordering::SeqCst)) {
            stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        }
        if matches!(mode, Mode::RetryProbe { gate, .. } if !gate.is_open()) {
            stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        }
    }

    if let Mode::StallHeaders { gate, probe } = mode {
        if *probe == is_probe(&request) {
            while !gate.is_open() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    let mut range: Option<(u64, Option<u64>)> = None;
    if !mode.is_no_range() {
        if let Some(value) = request.header("range") {
            if let Some(parsed) = parse_range(value) {
                range = Some(parsed);
            }
        }
    }

    let (status_line, extra, from, to) = match range {
        Some((from, to_opt)) => {
            let to = to_opt.unwrap_or(file_size - 1).min(file_size - 1);
            (
                "206 Partial Content",
                format!("Content-Range: bytes {from}-{to}/{file_size}\r\n"),
                from,
                to,
            )
        }
        None => ("200 OK", String::new(), 0, file_size - 1),
    };
    let len = to - from + 1;
    let etag = if matches!(mode, Mode::NoEtag) {
        ""
    } else {
        "ETag: \"rdm-test\"\r\n"
    };
    let head = format!(
        "HTTP/1.1 {}\r\n\
         Content-Length: {}\r\n\
         {}\
         {}\
         Connection: close\r\n\r\n",
        status_line, len, extra, etag
    );
    stream.write_all(head.as_bytes())?;
    if matches!(mode, Mode::SlowFirstPart { .. }) && range.is_none() {
        let mut rest = len;
        while rest > 0 {
            let step = rest.min(16 * 1024);
            write_file_slice(stream, path, from + len - rest, step, None)?;
            rest -= step;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        return Ok(());
    }
    write_file_slice(stream, path, from, len, gate.as_ref())
}

/// The engine probe always issues `Range: bytes=0-255` (see probe.rs);
/// regular part requests carry other ranges or none at all.
fn is_probe(request: &SimpleRequest) -> bool {
    request.header("range") == Some("bytes=0-255")
}

fn write_file_slice(
    stream: &mut std::net::TcpStream,
    path: &Path,
    from: u64,
    len: u64,
    gate: Option<&Gate>,
) -> std::io::Result<()> {
    use std::io::Seek;
    let mut file = std::fs::File::open(path)?;
    file.seek(std::io::SeekFrom::Start(from))?;
    let mut remaining = len;
    let mut buf = [0u8; 16 * 1024];
    let mut chunk_index: u32 = 0;
    while remaining > 0 {
        if let Some(gate) = gate {
            // First chunk flows; later chunks wait for the test to open the
            // gate (deterministic mid-transfer pause point).
            if chunk_index > 0 {
                while !gate.is_open() {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        }
        let want = buf.len().min(remaining as usize);
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
        chunk_index += 1;
    }
    Ok(())
}

struct SimpleRequest {
    /// Request path including the leading slash (query string stripped by
    /// `handle_hls`).
    path: String,
    headers: Vec<(String, String)>,
}

impl SimpleRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> std::io::Result<SimpleRequest> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte)?;
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.len() > 64 * 1024 {
            return Err(std::io::Error::other("request too large"));
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let path = text
        .split("\r\n")
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_owned();
    let headers: Vec<(String, String)> = text
        .split("\r\n")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            line.split_once(':')
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        })
        .collect();
    Ok(SimpleRequest { path, headers })
}

fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let spec = value.strip_prefix("bytes=")?;
    let mut parts = spec.splitn(2, '-');
    let from = parts.next()?.trim().parse().ok()?;
    let to = parts.next().and_then(|t| t.trim().parse().ok()); // open-ended stays None
    Some((from, to))
}

impl Mode {
    fn is_fail_first(&self) -> bool {
        matches!(self, Mode::FailFirst)
    }
    fn is_no_range(&self) -> bool {
        matches!(self, Mode::NoRange)
    }
}

/// Deterministic pseudo-random content so multipart correctness is
/// verifiable byte-for-byte without pulling a PRNG crate.
pub fn generate_test_bytes(len: u32) -> Vec<u8> {
    let mut state: u64 = 0x2bac_1f7d_9415_0a3c;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        })
        .collect()
}

pub fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Failed runs may leave fixtures behind, and Windows reuses process IDs.
    // Isolate every run instead of deleting any pre-existing directory.
    std::env::temp_dir().join(format!(
        "rdm-test-{}-{stamp}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ))
}

/// Test-only static file server for HLS: serves `<root>/<path>` with the
/// configured `Content-Type` for every file, and records request paths so a
/// resume test can prove completed segments are not refetched.
pub struct HlsServer {
    /// Playlist URL for `<root>/playlist.m3u8`.
    pub url: String,
    requests: Arc<std::sync::Mutex<Vec<String>>>,
    shutdown: std::sync::mpsc::Sender<()>,
}

pub fn ts_bytes(size: u32) -> Vec<u8> {
    let mut bytes = generate_test_bytes(size / 188 * 188);
    for packet in bytes.chunks_exact_mut(188) {
        packet[..4].copy_from_slice(&[0x47, 0x1f, 0xff, 0x10]);
    }
    bytes
}

impl HlsServer {
    pub fn start(root: impl AsRef<Path>) -> Self {
        Self::start_with_content_type(root, Some("application/vnd.apple.mpegurl"))
    }

    /// `None` omits the `Content-Type` header entirely.
    pub fn start_with_content_type(
        root: impl AsRef<Path>,
        content_type: Option<&'static str>,
    ) -> Self {
        Self::start_impl(root, content_type, None, None)
    }

    pub fn start_header_gated(root: impl AsRef<Path>, path: &str, gate: Gate) -> Self {
        Self::start_impl(
            root,
            Some("application/vnd.apple.mpegurl"),
            Some((path.into(), gate)),
            None,
        )
    }

    pub fn start_gated(root: impl AsRef<Path>, gate: Gate) -> Self {
        Self::start_impl(
            root,
            Some("application/vnd.apple.mpegurl"),
            None,
            Some(gate),
        )
    }

    fn start_impl(
        root: impl AsRef<Path>,
        content_type: Option<&'static str>,
        header_gate: Option<(String, Gate)>,
        body_gate: Option<Gate>,
    ) -> Self {
        let root: PathBuf = root.as_ref().to_path_buf();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let requests_for_server = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if shutdown_rx.try_recv().is_ok() {
                    return;
                }
                let Ok(mut stream) = stream else { continue };
                let root = root.clone();
                let requests = requests_for_server.clone();
                let header_gate = header_gate.clone();
                let body_gate = body_gate.clone();
                std::thread::spawn(move || {
                    let _ = handle_hls(
                        &mut stream,
                        &root,
                        content_type,
                        &requests,
                        header_gate.as_ref(),
                        body_gate.as_ref(),
                    );
                });
            }
        });
        HlsServer {
            url: format!("http://127.0.0.1:{port}/playlist.m3u8"),
            requests,
            shutdown: shutdown_tx,
        }
    }

    /// Request paths seen so far (e.g. `/seg-0.ts`), in arrival order.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    /// Number of requests for exactly `path` (leading slash optional).
    pub fn request_count(&self, path: &str) -> usize {
        let wanted = format!("/{}", path.trim_start_matches('/'));
        self.requests().iter().filter(|p| **p == wanted).count()
    }
}

impl Drop for HlsServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
    }
}

fn handle_hls(
    stream: &mut std::net::TcpStream,
    root: &Path,
    content_type: Option<&str>,
    requests: &std::sync::Mutex<Vec<String>>,
    header_gate: Option<&(String, Gate)>,
    body_gate: Option<&Gate>,
) -> std::io::Result<()> {
    let request = read_request(stream)?;
    let path = request
        .path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_owned();
    requests.lock().unwrap().push(path.clone());
    if let Some((wanted, gate)) = header_gate {
        if *wanted == path {
            while !gate.is_open() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    let relative = path.trim_start_matches('/');
    let file = root.join(relative);
    let not_found = relative.is_empty()
        || relative.contains("..")
        || std::fs::metadata(&file)
            .map(|m| !m.is_file())
            .unwrap_or(true);
    if not_found {
        stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(());
    }

    let len = std::fs::metadata(&file)?.len();
    let content_type_line = content_type
        .map(|ct| format!("Content-Type: {ct}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n{content_type_line}Connection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    write_file_slice(
        stream,
        &file,
        0,
        len,
        if path.ends_with(".ts") {
            body_gate
        } else {
            None
        },
    )
}
