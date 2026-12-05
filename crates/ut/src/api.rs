//! Localhost JSON API bridging the QML front-end to the Mumble session.

use mumbleut_client::{App, ServerBookmark};
use percent_encoding::percent_decode_str;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct ChangeHub {
    state: Mutex<u64>,
    cv: Condvar,
}

impl ChangeHub {
    pub fn bump(&self) -> u64 {
        let mut s = self.state.lock().unwrap();
        *s += 1;
        let v = *s;
        self.cv.notify_all();
        v
    }

    pub fn current(&self) -> u64 {
        *self.state.lock().unwrap()
    }

    pub fn wait_for(&self, last: u64, timeout: Duration) -> u64 {
        let guard = self.state.lock().unwrap();
        if *guard > last {
            return *guard;
        }
        let (guard, _) = self
            .cv
            .wait_timeout_while(guard, timeout, |s| *s <= last)
            .unwrap();
        *guard
    }
}

pub struct Api {
    pub app: Arc<App>,
    pub hub: Arc<ChangeHub>,
    pub dump_tree: bool,
    auth_token: String,
    active_connections: AtomicUsize,
    ui_ready: AtomicBool,
}

fn http_error(status: u16, msg: &str) -> (u16, serde_json::Value) {
    (
        status,
        json!({ "error": { "code": status.to_string(), "message": msg } }),
    )
}

fn decode_path_segment(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

fn json_field(body: &str, field: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|error| format!("invalid JSON body: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "request body must be a JSON object".to_string())?;
    let field_value = object
        .get(field)
        .ok_or_else(|| format!("missing required field: {field}"))?;
    field_value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{field} must be a string"))
}

impl Api {
    pub fn new(app: Arc<App>, dump_tree: bool) -> Self {
        let auth_token = std::env::var("MUMBLEUT_API_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{}{}",
                    uuid::Uuid::new_v4().simple(),
                    uuid::Uuid::new_v4().simple()
                )
            });
        Self {
            app,
            hub: Arc::new(ChangeHub::default()),
            dump_tree,
            auth_token,
            active_connections: AtomicUsize::new(0),
            ui_ready: AtomicBool::new(false),
        }
    }

    pub fn auth_token(&self) -> &str {
        &self.auth_token
    }

    pub fn ui_ready(&self) -> bool {
        self.ui_ready.load(Ordering::SeqCst)
    }

    pub fn serve(self: &Arc<Self>, port: Option<u16>) -> std::io::Result<u16> {
        const MAX_CONCURRENT_CONNECTIONS: usize = 64;
        let listener = match port {
            Some(p) => TcpListener::bind(("127.0.0.1", p))?,
            None => {
                let mut bound = None;
                for p in 48400..=48415 {
                    if let Ok(l) = TcpListener::bind(("127.0.0.1", p)) {
                        bound = Some(l);
                        break;
                    }
                }
                match bound {
                    Some(l) => l,
                    None => TcpListener::bind("127.0.0.1:0")?,
                }
            }
        };
        let port = listener.local_addr()?.port();
        let me = Arc::clone(self);
        std::thread::spawn({
            let app = Arc::clone(&me.app);
            let hub = Arc::clone(&me.hub);
            move || loop {
                let before = hub.current();
                app.pump();
                // Voice frames arriving from the network must be forwarded
                // to the audio engine promptly; 5 ms keeps jitter low.
                std::thread::sleep(Duration::from_millis(5));
                let _ = before;
            }
        });
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                if me.active_connections.fetch_add(1, Ordering::SeqCst)
                    >= MAX_CONCURRENT_CONNECTIONS
                {
                    me.active_connections.fetch_sub(1, Ordering::SeqCst);
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let (_, err) = http_error(503, "too many connections");
                    write_response(&mut stream, 503, &err.to_string());
                    continue;
                }
                let me = Arc::clone(&me);
                std::thread::spawn(move || {
                    struct ConnGuard(Arc<Api>);
                    impl Drop for ConnGuard {
                        fn drop(&mut self) {
                            self.0.active_connections.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    let _guard = ConnGuard(Arc::clone(&me));
                    if let Some(req) = read_request(&mut stream) {
                        if let Some((status, err)) = me.validate_http_request(&req, port) {
                            write_response(&mut stream, status, &err.to_string());
                            return;
                        }
                        let (status, json) = me.route(&req.method, &req.path, &req.body);
                        write_response(&mut stream, status, &json.to_string());
                    }
                });
            }
        });
        Ok(port)
    }

    fn validate_http_request(&self, req: &Request, port: u16) -> Option<(u16, serde_json::Value)> {
        let loopback = format!("127.0.0.1:{port}");
        let localhost = format!("localhost:{port}");
        if !matches!(req.host.as_deref(), Some(host) if host == loopback || host == localhost) {
            return Some(http_error(403, "missing or invalid Host header"));
        }
        let expected = format!("Bearer {}", self.auth_token);
        if req.auth_header.as_deref() != Some(expected.as_str()) {
            return Some(http_error(401, "unauthorized"));
        }
        if let Some(origin) = req.origin.as_deref() {
            if !matches!(origin, "" | "null" | "file://" | "file:///")
                && origin != format!("http://{loopback}")
                && origin != format!("http://{localhost}")
            {
                return Some(http_error(403, "cross-origin requests are not allowed"));
            }
        }
        None
    }

    fn route(self: &Arc<Self>, method: &str, path: &str, body: &str) -> (u16, serde_json::Value) {
        let segs: Vec<&str> = path
            .split('?')
            .next()
            .unwrap_or("")
            .split('/')
            .skip(1)
            .collect();
        let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
        let qparam = |name: &str| -> Option<String> {
            query.split('&').find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                (k == name).then(|| percent_decode_str(v).decode_utf8_lossy().into_owned())
            })
        };
        let ok = |v: serde_json::Value| (200u16, v);
        self.app.pump();

        match (method, segs.as_slice()) {
            ("GET", ["state"]) => {
                let mut snap = self.app.snapshot();
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("seq".into(), json!(self.hub.current()));
                    obj.insert("dumpTree".into(), json!(self.dump_tree));
                }
                ok(snap)
            }
            ("GET", ["wait"]) => {
                let last = qparam("seq")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                let now = self.hub.wait_for(last, Duration::from_secs(8));
                self.app.pump();
                ok(json!({ "seq": now }))
            }
            ("GET", ["servers"]) => ok(json!({ "servers": self.app.bookmarks() })),
            ("POST", ["servers"]) => {
                let value: serde_json::Value = match serde_json::from_str(body) {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &format!("invalid JSON: {e}")),
                };
                let mut bookmark = ServerBookmark::new();
                if let Some(id) = value.get("id").and_then(|v| v.as_str()) {
                    if !id.is_empty() {
                        bookmark.id = id.to_string();
                    }
                }
                bookmark.name = value
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Murmur")
                    .to_string();
                bookmark.host = value
                    .get("host")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                bookmark.port = match value.get("port") {
                    None => 64738,
                    Some(v) => match v.as_u64() {
                        Some(port @ 1..=65535) => port as u16,
                        _ => return http_error(400, "port must be an integer in 1..=65535"),
                    },
                };
                bookmark.username = value
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("phablet")
                    .to_string();
                bookmark.password = value
                    .get("password")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                bookmark.tokens = value
                    .get("tokens")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if bookmark.host.trim().is_empty() {
                    return http_error(400, "host is required");
                }
                let saved = self.app.upsert_bookmark(bookmark);
                self.hub.bump();
                ok(json!(saved))
            }
            ("DELETE", ["servers", id]) => {
                self.app.delete_bookmark(&decode_path_segment(id));
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("POST", ["connect"]) => {
                let id = match json_field(body, "id") {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &e),
                };
                match self.app.connect(&id) {
                    Ok(()) => {
                        self.hub.bump();
                        ok(json!({ "ok": true }))
                    }
                    Err(e) => http_error(400, &e),
                }
            }
            ("POST", ["disconnect"]) => {
                self.app.disconnect();
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("POST", ["trust-cert"]) => match self.app.trust_pending() {
                Ok(()) => {
                    self.hub.bump();
                    ok(json!({ "ok": true }))
                }
                Err(e) => http_error(400, &e),
            },
            ("GET", ["channels"]) => {
                let snap = self.app.snapshot();
                ok(json!({ "channels": snap.get("channels").cloned().unwrap_or(json!([])) }))
            }
            ("POST", ["channels", id, "join"]) => {
                let id = decode_path_segment(id);
                let Ok(channel_id) = id.parse::<u32>() else {
                    return http_error(400, "invalid channel id");
                };
                self.app.join(channel_id);
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("POST", ["self", "mute"]) => {
                let value: serde_json::Value = match serde_json::from_str(body) {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &format!("invalid JSON: {e}")),
                };
                let Some(mute) = value.get("value").and_then(|v| v.as_bool()) else {
                    return http_error(400, "value must be a boolean");
                };
                self.app.set_self_mute(mute);
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("POST", ["self", "deafen"]) => {
                let value: serde_json::Value = match serde_json::from_str(body) {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &format!("invalid JSON: {e}")),
                };
                let Some(deaf) = value.get("value").and_then(|v| v.as_bool()) else {
                    return http_error(400, "value must be a boolean");
                };
                self.app.set_self_deaf(deaf);
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("POST", ["self", "ptt"]) => {
                let value: serde_json::Value = serde_json::from_str(body).unwrap_or(json!({}));
                let down = value.get("value").and_then(|v| v.as_bool()).unwrap_or(false);
                self.app.set_ptt(down);
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("GET", ["chat"]) => {
                let snap = self.app.snapshot();
                ok(json!({ "chat": snap.get("chat").cloned().unwrap_or(json!([])) }))
            }
            ("POST", ["chat"]) => {
                let message = match json_field(body, "message") {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &e),
                };
                if message.trim().is_empty() {
                    return http_error(400, "message is empty");
                }
                self.app.send_chat(message);
                self.hub.bump();
                ok(json!({ "ok": true }))
            }
            ("PATCH", ["settings"]) => {
                let patch: serde_json::Value = match serde_json::from_str(body) {
                    Ok(v) => v,
                    Err(e) => return http_error(400, &format!("invalid settings: {e}")),
                };
                self.app.patch_settings(&patch);
                self.hub.bump();
                let snap = self.app.snapshot();
                ok(json!({ "settings": snap.get("settings") }))
            }
            ("POST", ["ui", "ready"]) => {
                self.ui_ready.store(true, Ordering::SeqCst);
                eprintln!("[ui] ready");
                ok(json!({ "ok": true }))
            }
            ("POST", ["ui", "dump"]) => {
                let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
                if let Some(lines) = parsed.get("lines").and_then(|l| l.as_array()) {
                    for line in lines {
                        eprintln!("[ui-tree] {}", line.as_str().unwrap_or(""));
                    }
                }
                ok(json!({ "ok": true }))
            }
            _ => http_error(404, &format!("no route: {method} {path}")),
        }
    }
}

struct Request {
    method: String,
    path: String,
    body: String,
    host: Option<String>,
    origin: Option<String>,
    auth_header: Option<String>,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    const MAX_HEADER_BYTES: usize = 64 * 1024;
    const MAX_BODY_BYTES: usize = 64 * 1024;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 16384];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > MAX_HEADER_BYTES {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut content_length = 0usize;
    let mut host = None;
    let mut origin = None;
    let mut auth_header = None;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "content-length" => content_length = val.parse().ok()?,
                "host" => host = Some(val.to_ascii_lowercase()),
                "origin" => origin = Some(val.to_string()),
                "authorization" => auth_header = Some(val.to_string()),
                _ => {}
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        let (_, err) = http_error(413, "request body too large");
        write_response(stream, 413, &err.to_string());
        return None;
    }
    let mut body_bytes = buf[header_end + 4..].to_vec();
    while body_bytes.len() < content_length {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&tmp[..n]);
        if body_bytes.len() > MAX_BODY_BYTES {
            return None;
        }
    }
    body_bytes.truncate(content_length);
    Some(Request {
        method,
        path,
        body: String::from_utf8_lossy(&body_bytes).to_string(),
        host,
        origin,
        auth_header,
    })
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_api() -> (Arc<Api>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mumbleut-api-{}", uuid::Uuid::new_v4()));
        let app = Arc::new(App::open(dir.clone(), true));
        (Arc::new(Api::new(app, false)), dir)
    }

    fn call(api: &Arc<Api>, method: &str, path: &str, body: &str) -> serde_json::Value {
        let (status, value) = api.route(method, path, body);
        assert!(status < 300, "{method} {path} -> {status}: {value}");
        value
    }

    #[test]
    fn mock_connect_and_chat() {
        let (api, dir) = test_api();
        let servers = call(&api, "GET", "/servers", "");
        let id = servers["servers"][0]["id"].as_str().unwrap().to_string();
        call(&api, "POST", "/connect", &json!({ "id": id }).to_string());
        let state = call(&api, "GET", "/state", "");
        assert_eq!(state["status"], "connected");
        call(
            &api,
            "POST",
            "/chat",
            &json!({ "message": "ping" }).to_string(),
        );
        let chat = call(&api, "GET", "/chat", "");
        assert!(chat["chat"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line["message"] == "ping"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
