//! 浏览器接管：在本机开一个极轻的 HTTP 服务，
//! 浏览器扩展 / 书签脚本只要 GET 一下就能把链接丢进下载队列。

use std::sync::{Arc, Mutex, OnceLock};

use tiny_http::{Header, Response, Server};

use crate::downloader::Manager;

static SLOT: OnceLock<Mutex<Option<(u16, Arc<Server>)>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<(u16, Arc<Server>)>> {
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn running_port() -> Option<u16> {
    slot().lock().ok().and_then(|g| g.as_ref().map(|(p, _)| *p))
}

pub fn stop() {
    if let Ok(mut g) = slot().lock() {
        if let Some((_, s)) = g.take() {
            s.unblock();
        }
    }
}

pub fn start(port: u16, mgr: Arc<Manager>) -> Result<u16, String> {
    stop();
    let server = Server::http(("127.0.0.1", port)).map_err(|e| format!("端口 {} 被占用：{}", port, e))?;
    let server = Arc::new(server);
    if let Ok(mut g) = slot().lock() {
        *g = Some((port, server.clone()));
    }

    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                handle(req, &mgr);
            }));
        }
    });

    Ok(port)
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn ok_json(req: tiny_http::Request, body: String) {
    let resp = Response::from_string(body)
        .with_status_code(200)
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Access-Control-Allow-Origin", "*"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = req.respond(resp);
}

fn ok_html(req: tiny_http::Request, body: String) {
    let resp = Response::from_string(body)
        .with_status_code(200)
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Access-Control-Allow-Origin", "*"));
    let _ = req.respond(resp);
}

fn handle(req: tiny_http::Request, mgr: &Arc<Manager>) {
    if req.method() == &tiny_http::Method::Options {
        let resp = Response::empty(204)
            .with_header(header("Access-Control-Allow-Origin", "*"))
            .with_header(header("Access-Control-Allow-Methods", "GET,POST,OPTIONS"))
            .with_header(header("Access-Control-Allow-Headers", "*"));
        let _ = req.respond(resp);
        return;
    }

    let full = req.url().to_string();
    let (path, query) = match full.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (full.clone(), String::new()),
    };
    let params = parse_query(&query);

    match path.as_str() {
        "/ping" => ok_json(
            req,
            r#"{"app":"mdm","ok":true,"version":"0.1.0"}"#.to_string(),
        ),
        "/add" => {
            let url = params.get("url").cloned().unwrap_or_default();
            let referer = params.get("referer").cloned().unwrap_or_default();
            let name = params.get("name").cloned().unwrap_or_default();

            if url.is_empty() {
                ok_json(req, r#"{"ok":false,"error":"缺少 url 参数"}"#.to_string());
                return;
            }

            let mut headers: Vec<(String, String)> = Vec::new();
            if !referer.is_empty() {
                headers.push(("Referer".into(), referer));
            }

            let mgr2 = mgr.clone();
            let fut = async move {
                mgr2.add(
                    url,
                    None,
                    None,
                    if name.is_empty() { None } else { Some(name) },
                    "browser",
                    headers,
                )
                .await
            };
            let res = tauri::async_runtime::block_on(fut);

            match res {
                Ok(v) => {
                    if params.contains_key("json") {
                        ok_json(
                            req,
                            format!(
                                r#"{{"ok":true,"id":"{}","name":"{}"}}"#,
                                v.id,
                                v.name.replace('"', "\\\"")
                            ),
                        );
                    } else {
                        ok_html(req, page_ok(&v.name));
                    }
                }
                Err(e) => ok_json(req, format!(r#"{{"ok":false,"error":"{}"}}"#, e.replace('"', "'"))),
            }
        }
        _ => {
            let resp = Response::from_string("MDM bridge").with_status_code(200);
            let _ = req.respond(resp);
        }
    }
}

fn parse_query(q: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = percent_encoding::percent_decode_str(k).decode_utf8_lossy().to_string();
        let val = percent_encoding::percent_decode_str(v).decode_utf8_lossy().to_string();
        map.insert(key, val);
    }
    map
}

fn page_ok(name: &str) -> String {
    let safe = name.replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>已加入队列</title>
<style>
html,body{{height:100%;margin:0;font-family:-apple-system,"Segoe UI","Microsoft YaHei",sans-serif;
background:radial-gradient(circle at 20% 10%,#2b1a5e 0%,#0a0a14 45%),radial-gradient(circle at 85% 80%,#0c3f52 0%,transparent 50%);color:#e9ecf5;
display:flex;align-items:center;justify-content:center}}
.card{{backdrop-filter:blur(24px) saturate(180%);background:rgba(255,255,255,.07);border:1px solid rgba(255,255,255,.14);
border-radius:22px;padding:40px 48px;box-shadow:0 24px 80px rgba(0,0,0,.55);text-align:center;max-width:520px}}
h1{{font-size:20px;margin:0 0 10px;font-weight:600}}
p{{margin:0;color:rgba(233,236,245,.6);font-size:13px;word-break:break-all}}
.dot{{width:10px;height:10px;border-radius:50%;background:#4ade80;display:inline-block;margin-right:8px;box-shadow:0 0 14px #4ade80}}
</style></head><body><div class="card"><h1><span class="dot"></span>已加入 MDM 下载队列</h1><p>{}</p></div></body></html>"#,
        safe
    )
}