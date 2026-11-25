//! A minimal HTTP/1.1 server on `std::net` (one thread per connection, `Connection: close`):
//! the JSON API under `/api/` and static files from the repository root. Enough for a local,
//! turn-based UI; no third-party dependencies.

use crate::api::App;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const MAX_BODY: usize = 1 << 20;

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

impl Response {
    fn text(status: u16, msg: &str) -> Response {
        Response { status, content_type: "text/plain; charset=utf-8".into(), body: msg.as_bytes().to_vec(), headers: vec![] }
    }
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(x) => {
                        out.push(x);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(kv), String::new()),
        })
        .collect()
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<Option<Request>> {
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else { return Ok(None) };
    let (method, target) = (method.to_string(), target.to_string());
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if len > MAX_BODY {
        return Err(std::io::Error::other("body too large"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (target, HashMap::new()),
    };
    Ok(Some(Request { method, path: percent_decode(&path), query, body }))
}

fn write_response(stream: &mut TcpStream, r: &Response) -> std::io::Result<()> {
    let reason = match r.status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        422 => "Unprocessable Entity",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        r.status,
        r.content_type,
        r.body.len()
    );
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&r.body)?;
    stream.flush()
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "jsonl" | "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Resolve a URL path to a file under `root`, refusing anything that could escape it.
pub fn safe_path(root: &Path, url_path: &str) -> Option<PathBuf> {
    let rel = Path::new(url_path.trim_start_matches('/'));
    let mut out = root.to_path_buf();
    for c in rel.components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_str()?;
                if s.starts_with('.') || s.contains('\\') {
                    return None;
                }
                out.push(s);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// A directory listing in the style of `python3 -m http.server`, which the replay viewer reads
/// to list logs under `runs/`.
fn listing(dir: &Path, url_path: &str) -> Response {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if e.path().is_dir() { format!("{n}/") } else { n }
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let mut html = format!("<!doctype html><title>{0}</title><h1>{0}</h1><ul>", esc(url_path));
    for n in names {
        html.push_str(&format!("<li><a href=\"{0}\">{0}</a></li>", esc(&n)));
    }
    html.push_str("</ul>");
    Response { status: 200, content_type: "text/html; charset=utf-8".into(), body: html.into_bytes(), headers: vec![] }
}

pub fn route(app: &App, req: &Request) -> Response {
    if req.path.starts_with("/api/") {
        let r = app.handle_api(&req.method, &req.path, &req.query, &req.body);
        return Response {
            status: r.status,
            content_type: "application/json".into(),
            body: serde_json::to_vec(&r.body).unwrap(),
            headers: vec![],
        };
    }
    if req.method != "GET" && req.method != "HEAD" {
        return Response::text(405, "method not allowed");
    }
    if req.path == "/" || req.path.is_empty() {
        return Response {
            status: 302,
            content_type: "text/plain".into(),
            body: b"see /viewer/play.html".to_vec(),
            headers: vec![("Location".into(), "/viewer/play.html".into())],
        };
    }
    let Some(p) = safe_path(&app.root, &req.path) else { return Response::text(403, "forbidden") };
    if p.is_dir() {
        if !req.path.ends_with('/') {
            return Response {
                status: 302,
                content_type: "text/plain".into(),
                body: vec![],
                headers: vec![("Location".into(), format!("{}/", req.path))],
            };
        }
        let index = p.join("index.html");
        if index.is_file() {
            return file_response(&index);
        }
        return listing(&p, &req.path);
    }
    file_response(&p)
}

fn file_response(p: &Path) -> Response {
    match std::fs::read(p) {
        Ok(body) => Response { status: 200, content_type: mime(p).into(), body, headers: vec![] },
        Err(_) => Response::text(404, "not found"),
    }
}

fn handle(app: &App, mut stream: TcpStream) {
    let resp = match read_request(&mut stream) {
        Ok(Some(req)) => route(app, &req),
        Ok(None) => return,
        Err(e) => Response::text(400, &format!("bad request: {e}")),
    };
    let _ = write_response(&mut stream, &resp);
}

/// Serve forever on `listener`.
pub fn serve(app: Arc<App>, listener: TcpListener) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let app = app.clone();
        std::thread::spawn(move || handle(&app, stream));
    }
}
