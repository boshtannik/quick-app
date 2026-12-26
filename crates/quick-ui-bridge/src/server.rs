//! Small synchronous HTTP server exposing the semantic HTML client bridge.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use quick_app_core::AppCore;

use crate::protocol::ClientAction;
use crate::session::Session;

const INDEX_HTML: &str = include_str!("../../../web/index.html");
const STYLE_CSS: &str = include_str!("../../../web/style.css");
const APP_JS: &str = include_str!("../../../web/app.js");
const SELECT_WAV: &[u8] = include_bytes!("../../../assets/sounds/select.wav");
const GOOD_WAV: &[u8] = include_bytes!("../../../assets/sounds/good_action.wav");
const BAD_WAV: &[u8] = include_bytes!("../../../assets/sounds/bad_action.wav");
const ERROR_WAV: &[u8] = include_bytes!("../../../assets/sounds/error.wav");

const MAX_BODY_BYTES: usize = 1024 * 1024;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);

pub fn serve(session: Session, port: u16) -> Result<(), String> {
    serve_shared(
        Arc::new(Mutex::new(session)),
        &format!("127.0.0.1:{port}"),
    )
}

/// Serve the HTML client and synchronize app-core snapshots with mesh peers.
///
/// Each peer URL points at another node's HTML bridge (for example
/// `http://127.0.0.1:8081`). The node periodically pulls `/api/mesh/state` from
/// every peer and merges it using the replicated `AppCore` last-writer-wins
/// rules, so all connected nodes converge without a central server.
pub fn serve_mesh(
    session: Session,
    port: u16,
    peers: Vec<String>,
    sync_interval: Duration,
) -> Result<(), String> {
    serve_mesh_on(session, &format!("127.0.0.1:{port}"), peers, sync_interval)
}

/// Mesh-enabled server with an explicit listen address (for example
/// `0.0.0.0:8080` when peers run on other devices).
pub fn serve_mesh_on(
    session: Session,
    listen: &str,
    peers: Vec<String>,
    sync_interval: Duration,
) -> Result<(), String> {
    let shared = Arc::new(Mutex::new(session));
    if !peers.is_empty() {
        let mesh_session = shared.clone();
        thread::Builder::new()
            .name("quick-app-mesh-sync".to_string())
            .spawn(move || loop {
                for peer in &peers {
                    if let Err(error) = sync_peer(&mesh_session, peer) {
                        eprintln!("mesh peer {peer}: {error}");
                    }
                }
                thread::sleep(sync_interval);
            })
            .map_err(|error| format!("spawn mesh sync: {error}"))?;
    }
    serve_shared(shared, listen)
}

fn serve_shared(session: Arc<Mutex<Session>>, listen: &str) -> Result<(), String> {
    let listener =
        TcpListener::bind(listen).map_err(|error| format!("bind {listen}: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("listener address: {error}"))?;
    println!("HTML client bridge: http://{address}");
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("accept: {error}");
                continue;
            }
        };
        if let Err(error) = stream.set_read_timeout(Some(SOCKET_TIMEOUT)) {
            eprintln!("set read timeout: {error}");
            continue;
        }
        if let Err(error) = stream.set_write_timeout(Some(SOCKET_TIMEOUT)) {
            eprintln!("set write timeout: {error}");
            continue;
        }
        match handle_connection(stream, &session) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => eprintln!("request error: {error}"),
        }
    }
    Ok(())
}

fn handle_connection(stream: TcpStream, session: &Mutex<Session>) -> Result<bool, String> {
    let mut reader = BufReader::new(stream);
    let request = match read_request(&mut reader)? {
        Some(request) => request,
        None => return Ok(false),
    };
    let Request {
        method,
        path,
        body,
    } = request;
    let path = path.split('?').next().unwrap_or(&path);
    match (method.as_str(), path) {
        ("GET", "/") => {
            respond(reader.get_mut(), "200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes())?;
            Ok(false)
        }
        ("GET", "/style.css") => {
            respond(reader.get_mut(), "200 OK", "text/css; charset=utf-8", STYLE_CSS.as_bytes())?;
            Ok(false)
        }
        ("GET", "/app.js") => {
            respond(
                reader.get_mut(),
                "200 OK",
                "text/javascript; charset=utf-8",
                APP_JS.as_bytes(),
            )?;
            Ok(false)
        }
        ("GET", "/api/state") => {
            let body = {
                let session = lock_session(session)?;
                serde_json::to_vec(&session.state())
                    .map_err(|error| format!("encode state: {error}"))?
            };
            respond(reader.get_mut(), "200 OK", "application/json; charset=utf-8", &body)?;
            Ok(false)
        }
        ("POST", "/api/action") => {
            let action: ClientAction = match serde_json::from_slice(&body) {
                Ok(action) => action,
                Err(error) => {
                    let message = format!("{{\"error\":{}}}", json_string(&error.to_string()));
                    respond(
                        reader.get_mut(),
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        message.as_bytes(),
                    )?;
                    return Ok(false);
                }
            };
            let (result, quit) = {
                let mut session = lock_session(session)?;
                let result = session.apply(action);
                let quit = result.state.quit;
                (result, quit)
            };
            let body = serde_json::to_vec(&result)
                .map_err(|error| format!("encode action result: {error}"))?;
            respond(reader.get_mut(), "200 OK", "application/json; charset=utf-8", &body)?;
            Ok(quit)
        }
        ("GET", "/api/mesh/state") => {
            let body = {
                let session = lock_session(session)?;
                serde_json::to_vec(&session.core_snapshot())
                    .map_err(|error| format!("encode mesh state: {error}"))?
            };
            respond(reader.get_mut(), "200 OK", "application/json; charset=utf-8", &body)?;
            Ok(false)
        }
        ("POST", "/api/mesh/merge") => {
            let remote: AppCore = match serde_json::from_slice(&body) {
                Ok(remote) => remote,
                Err(error) => {
                    let message = format!("{{\"error\":{}}}", json_string(&error.to_string()));
                    respond(
                        reader.get_mut(),
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        message.as_bytes(),
                    )?;
                    return Ok(false);
                }
            };
            let changed = {
                let mut session = lock_session(session)?;
                session.merge_core(&remote)
            };
            let message = format!("{{\"changed\":{changed}}}");
            respond(
                reader.get_mut(),
                "200 OK",
                "application/json; charset=utf-8",
                message.as_bytes(),
            )?;
            Ok(false)
        }
        ("GET", "/sounds/select.wav") => {
            respond(reader.get_mut(), "200 OK", "audio/wav", SELECT_WAV)?;
            Ok(false)
        }
        ("GET", "/sounds/good_action.wav") => {
            respond(reader.get_mut(), "200 OK", "audio/wav", GOOD_WAV)?;
            Ok(false)
        }
        ("GET", "/sounds/bad_action.wav") => {
            respond(reader.get_mut(), "200 OK", "audio/wav", BAD_WAV)?;
            Ok(false)
        }
        ("GET", "/sounds/error.wav") => {
            respond(reader.get_mut(), "200 OK", "audio/wav", ERROR_WAV)?;
            Ok(false)
        }
        ("GET", "/favicon.ico") => {
            respond(reader.get_mut(), "204 No Content", "image/x-icon", &[])?;
            Ok(false)
        }
        _ => {
            respond(reader.get_mut(), "404 Not Found", "text/plain; charset=utf-8", b"not found\n")?;
            Ok(false)
        }
    }
}

fn lock_session(session: &Mutex<Session>) -> Result<std::sync::MutexGuard<'_, Session>, String> {
    session
        .lock()
        .map_err(|_| "session lock poisoned".to_string())
}

fn peer_address(peer: &str) -> &str {
    peer.strip_prefix("http://")
        .unwrap_or(peer)
        .split('/')
        .next()
        .unwrap_or("")
}

fn sync_peer(session: &Mutex<Session>, peer: &str) -> Result<bool, String> {
    let address = peer_address(peer);
    if address.is_empty() {
        return Err("empty peer address".to_string());
    }
    let mut stream =
        TcpStream::connect(address).map_err(|error| format!("connect {address}: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("set write timeout: {error}"))?;
    let request = format!(
        "GET /api/mesh/state HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("write request: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("read response: {error}"))?;
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response".to_string())?;
    if !head.starts_with("HTTP/1.1 200") {
        return Err(format!("peer returned {}", head.lines().next().unwrap_or("error")));
    }
    let remote: AppCore =
        serde_json::from_str(body).map_err(|error| format!("decode peer state: {error}"))?;
    let mut session = lock_session(session)?;
    Ok(session.merge_core(&remote))
}

struct Request {
    method: String,
    path: String,
    body: Vec<u8>,
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Result<Option<Request>, String> {
    let mut request_line = String::new();
    match reader.read_line(&mut request_line) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => return Ok(None),
        Err(error) => return Err(format!("read request line: {error}")),
    }
    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        return Err("empty request line".to_string());
    };
    let Some(path) = parts.next() else {
        return Err("missing request path".to_string());
    };
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        let count = reader
            .read_line(&mut line)
            .map_err(|error| format!("read header: {error}"))?;
        if count == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value
                    .trim()
                    .parse()
                    .map_err(|_| "invalid Content-Length".to_string())?;
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        return Err(format!("request body too large: {content_length} bytes"));
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|error| format!("read body: {error}"))?;
    }
    Ok(Some(Request {
        method: method.to_string(),
        path: path.to_string(),
        body,
    }))
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let write_result = stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush());
    match write_result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(format!("write response: {error}")),
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_cue_serialization_matches_client_protocol() {
        let cue = crate::protocol::SoundCue {
            name: crate::protocol::SoundName::GoodAction,
            volume: 0.3,
        };
        let json = serde_json::to_string(&cue).unwrap();
        assert!(json.contains("\"name\":\"good_action\""));
        assert!(json.contains("\"volume\":0.3"));
    }

    #[test]
    fn json_string_escapes_quotes() {
        assert_eq!(json_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn mesh_peer_address_accepts_url_or_host_port() {
        assert_eq!(peer_address("http://127.0.0.1:8081"), "127.0.0.1:8081");
        assert_eq!(peer_address("127.0.0.1:8081/"), "127.0.0.1:8081");
        assert_eq!(peer_address("http://node:9000/path"), "node:9000");
    }
}
