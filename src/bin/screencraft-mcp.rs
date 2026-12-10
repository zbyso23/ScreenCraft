//! ScreenCraft MCP server: Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0).
//! Same capture library as the `screencraft` CLI; no network, no daemon beyond the MCP session.
//! stdout carries protocol messages only; diagnostics go to stderr.
use screencraft::{
    capture::{
        self, Image, Rect, clip,
        wayland::{self, Area},
        windows::{WindowInfo, visible_rect},
        x11::{self, Conn},
    },
    config,
    dbus::Bus,
    json::{self, Value, base64},
    obj, shoot, sound, storage,
};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const INSTRUCTIONS: &str = "ScreenCraft takes PNG screenshots of the local desktop (X11, or Wayland through the screenshot portal) and saves them to disk. \
Coordinates: X11 = X screen pixels; Wayland = compositor layout (logical) pixels; get_screen_info tells which. Origin top-left, all monitors. take_screenshot uses the saved crop area when one is set, \
otherwise the primary monitor. Use list_windows then screenshot_window to capture one application window. \
Set return_image=true only when you need to see the pixels.";

const TOOLS: &str = r#"[
{"name":"take_screenshot","title":"Take screenshot",
 "description":"Capture the screen to a PNG file. Area priority: 'region' argument, then the saved crop (see set_crop), then the whole primary monitor. Returns the file path and the captured area.",
 "inputSchema":{"type":"object","properties":{
   "region":{"type":"object","description":"One-off area in X screen pixels.","properties":{"x":{"type":"integer"},"y":{"type":"integer"},"width":{"type":"integer","minimum":1},"height":{"type":"integer","minimum":1}},"required":["x","y","width","height"],"additionalProperties":false},
   "full_monitor":{"type":"boolean","description":"Ignore the saved crop and capture the whole primary monitor."},
   "cursor":{"type":"boolean","description":"Draw the mouse cursor (default: config)."},
   "directory":{"type":"string","description":"Output directory, created if missing (default: config)."},
   "sound":{"type":"boolean","description":"Play the confirmation sound (default: config)."},
   "return_image":{"type":"boolean","description":"Also return the PNG as image content (default false)."}},
  "additionalProperties":false}},
{"name":"list_windows","title":"List windows",
 "description":"List top-level application windows, topmost first, with id, title, class, pid, outer geometry (X screen pixels) and state.",
 "inputSchema":{"type":"object","properties":{
   "only_visible":{"type":"boolean","description":"Skip minimized windows and windows on other workspaces (default false)."}},
  "additionalProperties":false}},
{"name":"screenshot_window","title":"Screenshot a window",
 "description":"Capture one window (with its title bar) to a PNG file. Identify it by 'id' from list_windows or by a unique case-insensitive 'title' substring. By default the window is raised and focused first so nothing covers it.",
 "inputSchema":{"type":"object","properties":{
   "id":{"type":["integer","string"],"description":"Window id from list_windows (number or \"0x...\" string)."},
   "title":{"type":"string","description":"Case-insensitive substring of the window title or class; must match exactly one window."},
   "activate":{"type":"boolean","description":"Raise and focus the window before capturing (default true)."},
   "cursor":{"type":"boolean"},
   "directory":{"type":"string"},
   "sound":{"type":"boolean"},
   "return_image":{"type":"boolean"}},
  "additionalProperties":false}},
{"name":"get_screen_info","title":"Screen info",
 "description":"X screen size, monitors (with the primary flag), the saved crop area and the output directory.",
 "inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
{"name":"set_crop","title":"Set crop area",
 "description":"Save the crop area used by take_screenshot and by the screencraft CLI (Print Screen). X screen pixels; clipped to the screen at capture time.",
 "inputSchema":{"type":"object","properties":{"x":{"type":"integer"},"y":{"type":"integer"},"width":{"type":"integer","minimum":1},"height":{"type":"integer","minimum":1}},"required":["x","y","width","height"],"additionalProperties":false}},
{"name":"clear_crop","title":"Clear crop area",
 "description":"Forget the saved crop area; captures go back to the whole primary monitor.",
 "inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
{"name":"set_directory","title":"Set output directory",
 "description":"Save the default output directory (absolute or ~/...). It is created if it does not exist.",
 "inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}}
]"#;

type ToolResult = Result<(String, Value, Option<PathBuf>), String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}
fn is_wayland() -> bool {
    capture::is_wayland(
        env::var_os("XDG_SESSION_TYPE").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
    )
}
fn require_x11() -> Result<(), String> {
    if is_wayland() {
        return Err("not available on Wayland: Wayland gives applications no window list; use take_screenshot with a region".into());
    }
    Ok(())
}
fn rect_json(r: Rect) -> Value {
    obj![
        ("x", r.x),
        ("y", r.y),
        ("width", r.width),
        ("height", r.height)
    ]
}
fn int(v: &Value, key: &str) -> Result<i64, String> {
    v.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("'{key}' must be an integer"))
}
fn rect_arg(v: &Value) -> Result<Rect, String> {
    let (x, y, w, h) = (
        int(v, "x")?,
        int(v, "y")?,
        int(v, "width")?,
        int(v, "height")?,
    );
    let r = Rect {
        x: i32::try_from(x).map_err(err)?,
        y: i32::try_from(y).map_err(err)?,
        width: u32::try_from(w).map_err(err)?,
        height: u32::try_from(h).map_err(err)?,
    };
    // Reuse the CLI/config validation.
    r.to_string().parse().map_err(err)
}
fn opt_bool(a: &Value, key: &str) -> Result<Option<bool>, String> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a boolean")),
    }
}
fn opt_str<'a>(a: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a string")),
    }
}
struct Output {
    dir: PathBuf,
    cursor: bool,
    sound: bool,
}
fn output(a: &Value, c: &config::Config) -> Result<Output, String> {
    let dir = match opt_str(a, "directory")? {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        Some(_) => return Err("'directory' must not be empty".into()),
        None => c.directory.clone(),
    };
    Ok(Output {
        dir: config::expand(&dir).map_err(err)?,
        cursor: opt_bool(a, "cursor")?.unwrap_or(c.cursor),
        sound: opt_bool(a, "sound")?.unwrap_or(c.sound),
    })
}
fn save(frame: &impl Image, o: &Output) -> Result<PathBuf, String> {
    let ts = storage::timestamp().map_err(err)?;
    let (path, _) = shoot::save(frame, &o.dir, &ts, false).map_err(err)?;
    if o.sound {
        if let Err(e) = sound::confirm() {
            eprintln!("screencraft-mcp: warning: screenshot saved; audio: {e}")
        }
    }
    Ok(path)
}
fn window_json(w: &WindowInfo) -> Value {
    obj![
        ("id", w.id),
        ("id_hex", format!("0x{:x}", w.id)),
        ("title", w.title.as_str()),
        ("class", w.class.as_str()),
        ("pid", w.pid),
        ("x", w.rect.x),
        ("y", w.rect.y),
        ("width", w.rect.width),
        ("height", w.rect.height),
        ("visible", w.visible),
        ("minimized", w.minimized),
        ("focused", w.focused),
        ("desktop", w.desktop),
    ]
}
fn parse_id(v: &Value) -> Result<u64, String> {
    let bad = || "'id' must be a window id (integer or \"0x...\")".to_string();
    match v {
        Value::Num(_) => v
            .as_i64()
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(bad),
        Value::Str(s) => {
            let s = s.trim();
            match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                Some(h) => u64::from_str_radix(h, 16).map_err(|_| bad()),
                None => s.parse().map_err(|_| bad()),
            }
        }
        _ => Err(bad()),
    }
}
/// Picks exactly one window by id or by title/class substring.
fn choose(list: &[WindowInfo], a: &Value) -> Result<WindowInfo, String> {
    if let Some(id) = a.get("id").filter(|v| !v.is_null()) {
        let id = parse_id(id)?;
        return list
            .iter()
            .find(|w| w.id == id)
            .cloned()
            .ok_or_else(|| format!("window 0x{id:x} not found; call list_windows"));
    }
    let q = opt_str(a, "title")?
        .filter(|s| !s.trim().is_empty())
        .ok_or("give 'id' or 'title'")?
        .to_lowercase();
    let hits: Vec<&WindowInfo> = list
        .iter()
        .filter(|w| w.title.to_lowercase().contains(&q) || w.class.to_lowercase().contains(&q))
        .collect();
    let exact: Vec<&&WindowInfo> = hits
        .iter()
        .filter(|w| w.title.to_lowercase() == q)
        .collect();
    match (hits.len(), exact.len()) {
        (0, _) => Err(format!("no window matches {q:?}; call list_windows")),
        (1, _) => Ok(hits[0].clone()),
        (_, 1) => Ok((*exact[0]).clone()),
        _ => Err(format!(
            "{} windows match {q:?}, use 'id': {}",
            hits.len(),
            hits.iter()
                .map(|w| format!("{} {:?}", w.id, w.title))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}
fn take_screenshot(a: &Value) -> ToolResult {
    let c = config::load().map_err(err)?;
    let o = output(a, &c)?;
    let full = opt_bool(a, "full_monitor")?.unwrap_or(false);
    let region = match a.get("region").filter(|v| !v.is_null()) {
        Some(r) => Some(rect_arg(r)?),
        None => None,
    };
    if is_wayland() {
        let (area, source) = match (region, full, c.crop) {
            (Some(r), _, _) => (Area::Layout(r), "region"),
            (None, false, Some(r)) => (Area::Layout(r), "saved_crop"),
            _ => (Area::Primary, "primary_monitor"),
        };
        let shot = wayland::capture(area).map_err(err)?;
        let path = save(&shot.frame, &o)?;
        let (r, px) = (shot.layout, shot.frame.rect());
        return Ok((
            format!(
                "Saved {} ({}x{} px; area {}x{} at {},{} layout; {source}; Wayland portal)",
                path.display(),
                px.width,
                px.height,
                r.width,
                r.height,
                r.x,
                r.y
            ),
            obj![
                ("path", path.display().to_string()),
                ("area", rect_json(r)),
                ("pixels", obj![("width", px.width), ("height", px.height)]),
                ("source", source),
                ("backend", "wayland-portal")
            ],
            Some(path),
        ));
    }
    let (frame, source) = match (region, full, c.crop) {
        (Some(r), _, _) => (x11::capture_rect(r, o.cursor), "region"),
        (None, false, Some(r)) => (x11::capture_rect(r, o.cursor), "saved_crop"),
        _ => (x11::capture(o.cursor), "primary_monitor"),
    };
    let frame = frame.map_err(err)?;
    let path = save(&frame, &o)?;
    let r = frame.rect();
    Ok((
        format!(
            "Saved {} ({}x{} at {},{}; {source})",
            path.display(),
            r.width,
            r.height,
            r.x,
            r.y
        ),
        obj![
            ("path", path.display().to_string()),
            ("area", rect_json(r)),
            ("pixels", obj![("width", r.width), ("height", r.height)]),
            ("source", source),
            ("backend", "x11")
        ],
        Some(path),
    ))
}
fn list_windows(a: &Value) -> ToolResult {
    require_x11()?;
    let only = opt_bool(a, "only_visible")?.unwrap_or(false);
    let conn = Conn::open().map_err(err)?;
    let list: Vec<Value> = conn
        .windows()
        .map_err(err)?
        .iter()
        .filter(|w| !only || w.visible)
        .map(window_json)
        .collect();
    let v = obj![("windows", list)];
    Ok((v.to_string(), v, None))
}
fn screenshot_window(a: &Value) -> ToolResult {
    require_x11()?;
    let c = config::load().map_err(err)?;
    let o = output(a, &c)?;
    let activate = opt_bool(a, "activate")?.unwrap_or(true);
    let conn = Conn::open().map_err(err)?;
    let mut w = choose(&conn.windows().map_err(err)?, a)?;
    if activate {
        conn.activate(w.id).map_err(err)?;
        // Let the window manager map, raise and repaint it.
        for _ in 0..20 {
            thread::sleep(Duration::from_millis(50));
            if let Ok(n) = conn.window(w.id) {
                let done = n.visible && n.rect == w.rect;
                w = n;
                if done {
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(150));
        w = conn.window(w.id).map_err(err)?;
    }
    if !w.visible {
        return Err(format!(
            "window 0x{:x} is minimized or on another workspace; retry with activate=true",
            w.id
        ));
    }
    let r = visible_rect(&w, conn.root_rect()).ok_or("window is off screen")?;
    let frame = conn.frame(r, o.cursor).map_err(err)?;
    drop(conn);
    let path = save(&frame, &o)?;
    Ok((
        format!(
            "Saved {} (window {:?}, {}x{} at {},{})",
            path.display(),
            w.title,
            r.width,
            r.height,
            r.x,
            r.y
        ),
        obj![
            ("path", path.display().to_string()),
            ("area", rect_json(r)),
            ("window", window_json(&w))
        ],
        Some(path),
    ))
}
fn screen_info() -> ToolResult {
    let c = config::load().map_err(err)?;
    let dir = config::expand(&c.directory).map_err(err)?;
    let mut v = obj![
        ("crop", c.crop.map(rect_json)),
        ("directory", dir.display().to_string()),
        ("config", config::path().map_err(err)?.display().to_string()),
    ];
    if is_wayland() {
        let bus = Bus::session().map_err(err)?;
        let l = wayland::display_layout(&bus)
            .map_err(|e| format!("{e}; the monitor layout is only available on GNOME (Mutter)"))?;
        let s = l.stage().ok_or("no monitors")?;
        let mons: Vec<Value> = l
            .monitors
            .iter()
            .map(|m| {
                let mut j = rect_json(m.rect);
                if let Value::Obj(o) = &mut j {
                    o.push(("primary".into(), m.primary.into()))
                }
                j
            })
            .collect();
        if let Value::Obj(o) = &mut v {
            o.insert(0, ("backend".into(), "wayland-portal".into()));
            o.insert(
                1,
                (
                    "coordinates".into(),
                    if l.logical {
                        "layout (logical pixels)"
                    } else {
                        "layout (physical pixels)"
                    }
                    .into(),
                ),
            );
            o.insert(2, ("screen".into(), rect_json(s)));
            o.insert(3, ("monitors".into(), mons.into()));
            o.insert(4, ("max_scale".into(), Value::Num(l.max_scale)));
            if let Some(cr) = c.crop {
                o.push(("crop_on_screen".into(), clip(cr, s).map(rect_json).into()));
            }
        }
        return Ok((v.to_string(), v, None));
    }
    let conn = Conn::open().map_err(err)?;
    let s = conn.root_rect();
    let mons: Vec<Value> = conn
        .monitors()
        .map_err(err)?
        .iter()
        .map(|m| {
            let mut j = rect_json(m.rect);
            if let Value::Obj(o) = &mut j {
                o.push(("primary".into(), m.primary.into()))
            }
            j
        })
        .collect();
    if let Value::Obj(o) = &mut v {
        o.insert(0, ("backend".into(), "x11".into()));
        o.insert(1, ("coordinates".into(), "X screen pixels".into()));
        o.insert(2, ("screen".into(), rect_json(s)));
        o.insert(3, ("monitors".into(), mons.into()));
        if let Some(cr) = c.crop {
            o.push(("crop_on_screen".into(), clip(cr, s).map(rect_json).into()));
        }
    }
    Ok((v.to_string(), v, None))
}
fn set_crop(a: &Value) -> ToolResult {
    let r = rect_arg(a)?;
    config::update("crop", Some(&r.to_string())).map_err(err)?;
    Ok((
        format!("Crop saved: {r}"),
        obj![("crop", rect_json(r))],
        None,
    ))
}
fn clear_crop() -> ToolResult {
    config::update("crop", None).map_err(err)?;
    Ok((
        "Crop cleared; captures use the whole primary monitor".into(),
        obj![("crop", Value::Null)],
        None,
    ))
}
fn set_directory(a: &Value) -> ToolResult {
    let p = opt_str(a, "path")?
        .filter(|s| !s.is_empty())
        .ok_or("'path' is required")?;
    let path = Path::new(p);
    if !(path.is_absolute() || path.starts_with("~")) {
        return Err("'path' must be absolute or start with ~/".into());
    }
    let full = config::expand(path).map_err(err)?;
    fs::create_dir_all(&full).map_err(err)?;
    config::update("directory", Some(p)).map_err(err)?;
    Ok((
        format!("Directory saved: {}", full.display()),
        obj![("directory", full.display().to_string())],
        None,
    ))
}
fn call(name: &str, a: &Value) -> Option<ToolResult> {
    Some(match name {
        "take_screenshot" => take_screenshot(a),
        "list_windows" => list_windows(a),
        "screenshot_window" => screenshot_window(a),
        "get_screen_info" => screen_info(),
        "set_crop" => set_crop(a),
        "clear_crop" => clear_crop(),
        "set_directory" => set_directory(a),
        _ => return None,
    })
}
fn tool_result(r: ToolResult, want_image: bool) -> Value {
    match r {
        Err(e) => obj![
            ("content", vec![obj![("type", "text"), ("text", e)]]),
            ("isError", true)
        ],
        Ok((text, structured, path)) => {
            let mut content = vec![obj![("type", "text"), ("text", text)]];
            if let (true, Some(p)) = (want_image, path) {
                match fs::metadata(&p).map(|m| m.len()) {
                    Ok(n) if n <= MAX_IMAGE_BYTES => match fs::read(&p) {
                        Ok(b) => content.push(obj![
                            ("type", "image"),
                            ("data", base64(&b)),
                            ("mimeType", "image/png")
                        ]),
                        Err(e) => content.push(obj![("type", "text"), ("text", format!("image not attached: {e}"))]),
                    },
                    Ok(n) => content.push(obj![
                        ("type", "text"),
                        ("text", format!("image not attached: {n} bytes exceeds {MAX_IMAGE_BYTES}; read the file instead"))
                    ]),
                    Err(e) => content.push(obj![("type", "text"), ("text", format!("image not attached: {e}"))]),
                }
            }
            obj![
                ("content", content),
                ("structuredContent", structured),
                ("isError", false)
            ]
        }
    }
}
fn error(id: Value, code: i64, msg: &str) -> Value {
    obj![
        ("jsonrpc", "2.0"),
        ("id", id),
        ("error", obj![("code", code), ("message", msg)])
    ]
}
/// Handles one incoming JSON-RPC message; `None` for notifications and responses.
fn handle(line: &str) -> Option<Value> {
    let msg = match json::parse(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    if !matches!(msg, Value::Obj(_)) {
        return Some(error(Value::Null, -32600, "invalid request"));
    }
    let id = msg.get("id").cloned();
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // A response to us (we send no requests) or garbage without an id.
        return id.map(|id| error(id, -32600, "invalid request"));
    };
    let id = id?; // Notifications (initialized, cancelled, ...) need no answer.
    let empty = obj![];
    let params = msg.get("params").unwrap_or(&empty);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let v = asked
                .filter(|a| PROTOCOLS.contains(a))
                .unwrap_or(PROTOCOLS[0]);
            obj![
                ("protocolVersion", v),
                (
                    "capabilities",
                    obj![("tools", obj![("listChanged", false)])]
                ),
                (
                    "serverInfo",
                    obj![
                        ("name", "screencraft"),
                        ("title", "ScreenCraft"),
                        ("version", env!("CARGO_PKG_VERSION"))
                    ]
                ),
                ("instructions", INSTRUCTIONS),
            ]
        }
        "ping" => obj![],
        "tools/list" => obj![("tools", json::parse(TOOLS).expect("valid tool list"))],
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "missing tool name"));
            };
            let args = params
                .get("arguments")
                .filter(|v| !v.is_null())
                .unwrap_or(&empty);
            if !matches!(args, Value::Obj(_)) {
                return Some(error(id, -32602, "arguments must be an object"));
            }
            let want_image = args
                .get("return_image")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match call(name, args) {
                Some(r) => tool_result(r, want_image),
                None => return Some(error(id, -32602, &format!("unknown tool: {name}"))),
            }
        }
        _ => return Some(error(id, -32601, &format!("method not found: {method}"))),
    };
    Some(obj![("jsonrpc", "2.0"), ("id", id), ("result", result)])
}
fn main() {
    if env::args()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        println!("screencraft-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if env::args()
        .nth(1)
        .is_some_and(|a| a == "--help" || a == "-h")
    {
        println!(
            "screencraft-mcp — ScreenCraft MCP server (stdio). Register it in your MCP client as a stdio server with this binary as the command."
        );
        return;
    }
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    let mut buf = Vec::new();
    let mut input = stdin.lock();
    loop {
        buf.clear();
        match input.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                eprintln!("screencraft-mcp: stdin: {e}");
                break;
            }
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(reply) = handle(line) {
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rpc(s: &str) -> Value {
        handle(s).unwrap()
    }
    #[test]
    fn protocol() {
        let r = rpc(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        );
        assert_eq!(
            r.get("result").and_then(|r| r.get("protocolVersion")),
            Some(&"2025-03-26".into())
        );
        let r = rpc(
            r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        );
        assert_eq!(
            r.get("result").and_then(|r| r.get("protocolVersion")),
            Some(&PROTOCOLS[0].into())
        );
        assert!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let r = rpc(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
        let Some(Value::Arr(tools)) = r.get("result").and_then(|r| r.get("tools")) else {
            panic!()
        };
        assert_eq!(tools.len(), 7);
        assert_eq!(
            rpc("{").get("error").and_then(|e| e.get("code")),
            Some(&(-32700i64).into())
        );
        assert_eq!(
            rpc(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#)
                .get("error")
                .and_then(|e| e.get("code")),
            Some(&(-32601i64).into())
        );
        assert_eq!(
            rpc(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"zzz"}}"#)
                .get("error")
                .and_then(|e| e.get("code")),
            Some(&(-32602i64).into())
        );
        let r = rpc(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"set_crop","arguments":{"x":1,"y":2,"width":0,"height":3}}}"#,
        );
        assert_eq!(
            r.get("result").and_then(|r| r.get("isError")),
            Some(&true.into())
        );
    }
    fn win(id: u64, title: &str) -> WindowInfo {
        WindowInfo {
            id,
            title: title.into(),
            class: "App".into(),
            pid: None,
            rect: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            minimized: false,
            visible: true,
            focused: false,
            desktop: None,
        }
    }
    #[test]
    fn choosing() {
        let l = [
            win(1, "Editor — notes.txt"),
            win(2, "Terminal"),
            win(3, "terminal"),
        ];
        let a = |s: &str| json::parse(s).unwrap();
        assert_eq!(choose(&l, &a(r#"{"title":"notes"}"#)).unwrap().id, 1);
        assert_eq!(choose(&l, &a(r#"{"id":"0x2"}"#)).unwrap().id, 2);
        assert_eq!(choose(&l, &a(r#"{"id":3}"#)).unwrap().id, 3);
        assert!(choose(&l, &a(r#"{"title":"term"}"#)).is_err());
        assert!(choose(&l, &a(r#"{"title":"Terminal"}"#)).is_err());
        assert!(choose(&l, &a(r#"{"title":"zzz"}"#)).is_err());
        assert!(choose(&l, &a(r#"{}"#)).is_err());
    }
}
