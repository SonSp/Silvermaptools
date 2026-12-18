use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::thread;

use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::capture::SharedTracker;
use crate::config::{load_progress, save_progress};

const UI_HTML: &str = include_str!("../ui/index.html");
const UI_CSS: &str = include_str!("../ui/app.css");
const UI_JS: &str = include_str!("../ui/app.js");
const PREVIEW_HTML: &str = include_str!("../ui/preview.html");

#[derive(Debug)]
pub enum UiCommand {
    ToggleExpand,
    ToggleClickThrough,
    ForceRelocate,
    PickDatapack,
    Minimize,
    StartDrag,
    UpdatePreview(String),
    Quit,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PreviewSubItem {
    pub id: String,
    pub title: String,
    pub collected: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PreviewState {
    pub mode: String, // "hide" | "hover" | "pin"
    pub id: String,
    pub name: String,
    pub note: String,
    pub image: String,
    pub collected: bool,
    #[serde(default)]
    pub items: Vec<PreviewSubItem>,
    #[serde(default)]
    pub rev: u64,
}

#[derive(Deserialize)]
struct CmdBody {
    action: String,
}

#[derive(Deserialize)]
struct ToggleMarkerBody {
    id: String,
}

#[derive(Deserialize)]
struct PreviewInput {
    mode: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    image: String,
    #[serde(default)]
    collected: bool,
    #[serde(default)]
    items: Vec<PreviewSubItem>,
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn safe_join(root: &Path, rel_path: &str) -> Option<PathBuf> {
    let clean = rel_path.split('?').next().unwrap_or("");
    let rel = clean.trim_start_matches('/');
    if rel.is_empty() {
        return None;
    }
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

pub fn start_local_server(
    datapack_root: Arc<RwLock<PathBuf>>,
    shared: Arc<SharedTracker>,
    cmd_tx: Sender<UiCommand>,
) -> u16 {
    let mut bound_server = None;
    let mut bound_port = 41950u16;
    for port in 41950..41965 {
        if let Ok(s) = Server::http(("127.0.0.1", port)) {
            bound_server = Some(s);
            bound_port = port;
            break;
        }
    }
    let server = bound_server.expect("Failed to bind local HTTP server on 127.0.0.1:41950..41964");
    let progress_cache = Arc::new(RwLock::new(load_progress()));
    let preview_state = Arc::new(RwLock::new(PreviewState {
        mode: "hide".to_string(),
        ..Default::default()
    }));

    thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let url = request.url().to_string();
            let path_only = url.split('?').next().unwrap_or("/");

            if path_only == "/" || path_only == "/index.html" {
                let mut resp = Response::from_string(UI_HTML);
                resp.add_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap());
                let _ = request.respond(resp);
                continue;
            }
            if path_only == "/preview.html" {
                let mut resp = Response::from_string(PREVIEW_HTML);
                resp.add_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap());
                let _ = request.respond(resp);
                continue;
            }
            if path_only == "/app.css" {
                let mut resp = Response::from_string(UI_CSS);
                resp.add_header(Header::from_bytes("Content-Type", "text/css; charset=utf-8").unwrap());
                let _ = request.respond(resp);
                continue;
            }
            if path_only == "/app.js" {
                let mut resp = Response::from_string(UI_JS);
                resp.add_header(Header::from_bytes("Content-Type", "application/javascript; charset=utf-8").unwrap());
                let _ = request.respond(resp);
                continue;
            }
            if path_only == "/__smt/pose" {
                let json = {
                    let st = shared.state.read().unwrap();
                    serde_json::to_string(&*st).unwrap_or_else(|_| "{}".to_string())
                };
                let mut resp = Response::from_string(json);
                resp.add_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap());
                resp.add_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                let _ = request.respond(resp);
                continue;
            }
            if path_only == "/__smt/progress" {
                if request.method() == &Method::Post {
                    let mut body = String::new();
                    let _ = request.as_reader().read_to_string(&mut body);
                    if let Ok(ids) = serde_json::from_str::<Vec<String>>(&body) {
                        save_progress(&ids);
                        *progress_cache.write().unwrap() = ids;
                    }
                    let _ = request.respond(Response::from_string("ok"));
                } else {
                    let json = {
                        let ids = progress_cache.read().unwrap();
                        serde_json::to_string(&*ids).unwrap_or_else(|_| "[]".to_string())
                    };
                    let mut resp = Response::from_string(json);
                    resp.add_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap());
                    resp.add_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                    let _ = request.respond(resp);
                }
                continue;
            }
            if path_only == "/__smt/toggle_marker" && request.method() == &Method::Post {
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                if let Ok(req) = serde_json::from_str::<ToggleMarkerBody>(&body) {
                    let now_collected = {
                        let mut ids = progress_cache.write().unwrap();
                        if let Some(pos) = ids.iter().position(|x| x == &req.id) {
                            ids.remove(pos);
                            save_progress(&ids);
                            false
                        } else {
                            ids.push(req.id.clone());
                            save_progress(&ids);
                            true
                        }
                    };
                    let mut pv = preview_state.write().unwrap();
                    let mut changed = false;
                    if pv.id == req.id {
                        pv.collected = now_collected;
                        changed = true;
                    }
                    for item in &mut pv.items {
                        if item.id == req.id {
                            item.collected = now_collected;
                            changed = true;
                        }
                    }
                    if changed {
                        pv.rev += 1;
                    }
                }
                let _ = request.respond(Response::from_string("ok"));
                continue;
            }
            if path_only == "/__smt/preview" {
                if request.method() == &Method::Post {
                    let mut body = String::new();
                    let _ = request.as_reader().read_to_string(&mut body);
                    if let Ok(inp) = serde_json::from_str::<PreviewInput>(&body) {
                        let mode = inp.mode.clone();
                        {
                            let mut pv = preview_state.write().unwrap();
                            pv.mode = inp.mode;
                            pv.id = inp.id;
                            pv.name = inp.name;
                            pv.note = inp.note;
                            pv.image = inp.image;
                            pv.collected = inp.collected;
                            pv.items = inp.items;
                            pv.rev += 1;
                        }
                        let _ = cmd_tx.send(UiCommand::UpdatePreview(mode));
                    }
                    let _ = request.respond(Response::from_string("ok"));
                } else {
                    let json = {
                        let pv = preview_state.read().unwrap();
                        serde_json::to_string(&*pv).unwrap_or_else(|_| "{}".to_string())
                    };
                    let mut resp = Response::from_string(json);
                    resp.add_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap());
                    resp.add_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                    let _ = request.respond(resp);
                }
                continue;
            }
            if path_only == "/__smt/cmd" && request.method() == &Method::Post {
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                if let Ok(cmd) = serde_json::from_str::<CmdBody>(&body) {
                    let mapped = match cmd.action.as_str() {
                        "toggle_expand" => Some(UiCommand::ToggleExpand),
                        "toggle_click_through" => Some(UiCommand::ToggleClickThrough),
                        "force_relocate" => Some(UiCommand::ForceRelocate),
                        "pick_datapack" => Some(UiCommand::PickDatapack),
                        "minimize" => Some(UiCommand::Minimize),
                        "start_drag" => Some(UiCommand::StartDrag),
                        "quit" => Some(UiCommand::Quit),
                        _ => None,
                    };
                    if let Some(c) = mapped {
                        let _ = cmd_tx.send(c);
                    }
                }
                let _ = request.respond(Response::from_string("ok"));
                continue;
            }

            if let Some(rel) = path_only.strip_prefix("/pack/") {
                let decoded = urlencoding_decode(rel);
                let root = datapack_root.read().unwrap().clone();
                if let Some(file_path) = safe_join(&root, &decoded) {
                    if file_path.is_file() {
                        match fs::read(&file_path) {
                            Ok(bytes) => {
                                let mut resp = Response::from_data(bytes);
                                resp.add_header(Header::from_bytes("Content-Type", content_type(&file_path)).unwrap());
                                let _ = request.respond(resp);
                                continue;
                            }
                            Err(_) => {
                                let _ = request.respond(Response::empty(StatusCode(500)));
                                continue;
                            }
                        }
                    }
                }
                let _ = request.respond(Response::empty(StatusCode(404)));
                continue;
            }

            let _ = request.respond(Response::empty(StatusCode(404)));
        }
    });

    bound_port
}

fn urlencoding_decode(input: &str) -> String {
    let mut bytes = Vec::with_capacity(input.len());
    let raw = input.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).to_string()
}
