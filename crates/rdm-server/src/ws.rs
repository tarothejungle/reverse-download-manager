//! Minimal RFC 6455 WebSocket over a TCP stream — server handshake, client
//! handshake, text frame read/write, ping/pong and close handling.
//!
//! Carries the plain JSON request/response protocol documented in
//! `rpc.rs` on `/single-instance`.

use std::io;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

pub const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

async fn read_head(stream: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed inside handshake",
            ));
        }
        head.push(byte[0]);
        if head.len() > 64 * 1024 {
            return Err(io::Error::other("handshake too large"));
        }
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
        })
}

fn request_path(head: &str) -> Option<String> {
    let line = head.lines().next()?;
    let mut parts = line.split_whitespace();
    let _method = parts.next()?;
    Some(parts.next()?.to_owned())
}

/// Performs the server side of the WebSocket handshake. Returns the request
/// path (used for endpoint routing). Non-GET or missing upgrade headers
/// produce `Err` (caller may answer 400).
pub async fn accept_server(stream: &mut TcpStream) -> io::Result<String> {
    let head = read_head(stream).await?;
    // Only native clients may issue desktop commands, never browser pages.
    if header(&head, "origin").is_some() {
        return Err(io::Error::other("browser origins are not allowed on desktop RPC"));
    }
    let path = request_path(&head).ok_or_else(|| io::Error::other("malformed request line"))?;
    let key = header(&head, "sec-websocket-key")
        .ok_or_else(|| io::Error::other("no Sec-WebSocket-Key"))?
        .to_owned();
    let version_ok = header(&head, "sec-websocket-version") == Some("13");
    let upgrade_ok = header(&head, "upgrade")
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);

    if !version_ok || !upgrade_ok {
        return Err(io::Error::other("not a websocket upgrade request"));
    }

    use base64::Engine as _;
    use sha1::{Digest as _, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(key.as_bytes());
    hasher.update(WS_GUID.as_bytes());
    let accept = base64::engine::general_purpose::STANDARD.encode(hasher.finalize());

    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(response.as_bytes()).await?;
    Ok(path)
}

/// Performs the client side of the WebSocket handshake against
/// `host:port` on an already-open stream.
pub async fn connect_client(stream: &mut TcpStream, host: &str, path: &str) -> io::Result<()> {
    use base64::Engine as _;
    let key = base64::engine::general_purpose::STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;

    let head = read_head(stream).await?;
    let status_ok = head
        .lines()
        .next()
        .map(|l| l.contains("101"))
        .unwrap_or(false);
    if !status_ok {
        return Err(io::Error::other(format!(
            "handshake rejected: {}",
            head.lines().next().unwrap_or("").trim()
        )));
    }
    Ok(())
}

struct Frame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

const OP_CONT: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

async fn read_frame(stream: &mut TcpStream) -> io::Result<Option<Frame>> {
    let mut h = [0u8; 2];
    stream.read_exact(&mut h).await.map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            io::Error::other("clean websocket close (no close frame)")
        } else {
            e
        }
    })?;
    let fin = h[0] & 0x80 != 0;
    let opcode = h[0] & 0x0F;
    let masked = h[1] & 0x80 != 0;
    let mut len = (h[1] & 0x7F) as u64;
    if len == 126 {
        let mut buf = [0u8; 2];
        stream.read_exact(&mut buf).await?;
        len = u16::from_be_bytes(buf) as u64;
    } else if len == 127 {
        let mut buf = [0u8; 8];
        stream.read_exact(&mut buf).await?;
        len = u64::from_be_bytes(buf);
    }
    if len > 4 * 1024 * 1024 {
        return Err(io::Error::other("websocket frame exceeds 4 MiB"));
    }
    let mask = if masked {
        let mut key = [0u8; 4];
        stream.read_exact(&mut key).await?;
        Some(key)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    stream.read_exact(&mut payload).await?;
    if let Some(key) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= key[i % 4];
        }
    }
    Ok(Some(Frame {
        fin,
        opcode,
        payload,
    }))
}

async fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut header = vec![0x80 | opcode]; // FIN + opcode (we never fragment out)
    let len = payload.len();
    if len < 126 {
        header.push(len as u8);
    } else if len <= u16::MAX as usize {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    stream.write_all(&header).await?;
    stream.write_all(payload).await?;
    stream.flush().await
}

/// Reads one complete (possibly fragmented) text message. Control frames are
/// answered transparently. Returns `Ok(None)` when the peer closed.
pub async fn read_message(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut assembled: Vec<u8> = Vec::new();
    loop {
        let Some(frame) = read_frame(stream).await? else {
            return Ok(None);
        };
        match frame.opcode {
            OP_CLOSE => {
                let _ = write_frame(stream, OP_CLOSE, &frame.payload).await;
                return Ok(None);
            }
            OP_PING => {
                write_frame(stream, OP_PONG, &frame.payload).await?;
            }
            OP_TEXT | OP_CONT => {
                assembled.extend_from_slice(&frame.payload);
                if frame.fin {
                    return String::from_utf8(assembled)
                        .map(Some)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
                }
            }
            _ => {} // binary frames are not part of this protocol
        }
    }
}

pub async fn write_message(stream: &mut TcpStream, text: &str) -> io::Result<()> {
    write_frame(stream, OP_TEXT, text.as_bytes()).await
}
