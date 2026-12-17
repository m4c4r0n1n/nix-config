use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicU8, Ordering},
    thread,
};
use tiny_http::{Header, Request, Response, Server};
use tools::{current_wallpaper, expand, wpe_video};

fn live_wallpaper() -> Option<String> {
    mpv_wallpaper().or_else(wpe_video)
}

fn mpv_wallpaper() -> Option<String> {
    let text = fs::read_to_string(expand("~/.local/state/noctalia/mpvpaper/assignments.json")).ok()?;
    let data: serde_json::Value = serde_json::from_str(&text).ok()?;
    data.get("assignments")?
        .as_object()?
        .values()
        .filter_map(|v| v.as_str())
        .find(|p| Path::new(p).is_file())
        .map(String::from)
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}

fn common<R: std::io::Read>(response: Response<R>, kind: &str) -> Response<R> {
    response
        .with_header(header("Content-Type", kind))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Access-Control-Allow-Origin", "*"))
}

const SEARXNG: [&str; 2] = ["http://127.0.0.1:8888", "http://localhost:8888"];
const IDLE: u8 = 0;
const STARTING: u8 = 1;
const STOPPING: u8 = 2;
static ARTEX_BUSY: AtomicU8 = AtomicU8::new(IDLE);

fn quiet(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn compose(args: &[&str]) -> bool {
    quiet(
        Command::new("docker")
            .current_dir(expand("~/Codebases/ARTEX"))
            .args(["compose", "-f", "docker-compose.yml", "-f", "docker-compose.override.yml", "-f", "docker-compose.vllm.yml"])
            .args(args),
    )
}

fn running(name: &str) -> bool {
    Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}}", name])
        .stderr(Stdio::null())
        .output()
        .map(|o| o.stdout.starts_with(b"true"))
        .unwrap_or(false)
}

fn engine_ready() -> bool {
    quiet(Command::new("docker").args([
        "exec",
        "artex-vllm-1",
        "python3",
        "-c",
        "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8000/health', timeout=2)",
    ]))
}

fn artex_status() -> String {
    let busy = ARTEX_BUSY.load(Ordering::SeqCst);
    let app = running("artex-artex-1");
    let engine = match busy {
        STARTING => "starting",
        STOPPING => "stopping",
        _ if !running("artex-vllm-1") => "off",
        _ if engine_ready() => "ready",
        _ => "loading",
    };
    serde_json::json!({ "app": app, "engine": engine }).to_string()
}

fn artex_switch(on: bool) -> bool {
    let state = if on { STARTING } else { STOPPING };
    if ARTEX_BUSY.compare_exchange(IDLE, state, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return false;
    }
    thread::spawn(move || {
        if on {
            compose(&["up", "-d"]);
        } else {
            compose(&["down"]);
        }
        ARTEX_BUSY.store(IDLE, Ordering::SeqCst);
    });
    true
}

fn artex(request: Request, route: &str) {
    let origin = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Origin"))
        .map(|h| h.value.as_str().to_string());
    let allowed = origin.as_deref().filter(|o| SEARXNG.contains(o));
    let reply = |request: Request, code: u16, body: String| {
        let mut response = Response::from_string(body)
            .with_status_code(code)
            .with_header(header("Content-Type", "application/json"))
            .with_header(header("Cache-Control", "no-store"));
        if let Some(origin) = allowed {
            response = response.with_header(header("Access-Control-Allow-Origin", origin));
        }
        let _ = request.respond(response);
    };
    if allowed.is_none() {
        return reply(request, 403, "{}".into());
    }
    let post = *request.method() == tiny_http::Method::Post;
    match (route, post) {
        ("/artex/status", false) => reply(request, 200, artex_status()),
        ("/artex/on", true) | ("/artex/off", true) => {
            let started = artex_switch(route == "/artex/on");
            reply(request, if started { 202 } else { 409 }, artex_status())
        }
        _ => reply(request, 405, "{}".into()),
    }
}

fn handle(request: Request) {
    let route = request.url().split('?').next().unwrap_or("").to_string();
    if route.starts_with("/artex/") {
        return artex(request, &route);
    }
    if route == "/live-id" {
        let id = live_wallpaper().map(|p| sha1_smol::Sha1::from(p).digest().to_string()).unwrap_or_default();
        let _ = request.respond(common(Response::from_string(id), "text/plain"));
        return;
    }
    if route == "/searxng.css" {
        let _ = match fs::read(expand("~/.config/searxng/wall.css")) {
            Ok(css) => request.respond(common(Response::from_data(css), "text/css")),
            Err(_) => request.respond(Response::empty(404)),
        };
        return;
    }
    let path = if route == "/live" { live_wallpaper() } else { current_wallpaper() };
    let file = path.as_ref().and_then(|p| fs::File::open(p).ok());
    match (path, file) {
        (Some(path), Some(file)) => {
            let kind = mime_guess::from_path(&path).first_raw().unwrap_or("image/jpeg");
            let response = Response::from_file(file).with_chunked_threshold(usize::MAX);
            let _ = request.respond(common(response, kind));
        }
        _ => {
            let _ = request.respond(Response::empty(404));
        }
    }
}

fn main() {
    let server = Server::http("127.0.0.1:1928").expect("wall-server: cannot bind 127.0.0.1:1928");
    for request in server.incoming_requests() {
        thread::spawn(move || handle(request));
    }
}
