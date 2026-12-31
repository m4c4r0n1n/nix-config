use regex::Regex;
use serde_json::{json, Value};
use std::io::BufRead;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, LazyLock};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs, thread};
use tools::{capture, expand, run_quiet, uid, wait_timeout, which, Workshop};

type Error = Box<dyn std::error::Error>;
type Item = (String, String, String, String, String);
type Listing = Result<(i64, Vec<Item>), Error>;

const AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const LIVEBGS_PAGE: i64 = 24;
const WPE_PAGE: usize = 24;

static WPE_ITEMS: LazyLock<String> = LazyLock::new(|| expand(tools::WPE_ITEMS));
static WPE_ASSETS: LazyLock<String> = LazyLock::new(|| expand("~/.local/share/Steam/steamapps/common/wallpaper_engine/assets"));
static THUMBS: LazyLock<String> = LazyLock::new(|| expand("~/.local/state/noctalia/wallhaven/thumbs"));
static STEAM_HOME: LazyLock<String> = LazyLock::new(|| expand("~/.local/share/wall-sites-steam"));
static STEAM_USER: LazyLock<String> = LazyLock::new(|| expand("~/.config/wall-sites/steam-user"));
static WPE_LAST: LazyLock<String> = LazyLock::new(|| expand(tools::WPE_LAST));
static WPE_SNAPS: LazyLock<String> = LazyLock::new(|| expand("~/.cache/walls/wpe"));
static WPE_HOLD: LazyLock<String> = LazyLock::new(|| format!("/run/user/{}/wpe-hold", uid()));
const WPE_PATTERN: &str = "^(.*/)?[.]?linux-wallpaperengine --screen-root";
const FILL_MODES: [&str; 6] = ["center", "crop", "fit", "stretch", "repeat", "span"];
const MPV_OPTIONS: &str = "plugin_settings.\"noctalia/mpvpaper\".mpv_options";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

fn get(url: &str) -> Result<String, Error> {
    let response = ureq::get(url).set("User-Agent", AGENT).timeout(Duration::from_secs(20)).call()?;
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn quote(text: &str, safe: &str, plus: bool) -> String {
    let mut out = String::new();
    for &b in text.as_bytes() {
        match b {
            b' ' if plus => out.push('+'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(b as char),
            _ if safe.as_bytes().contains(&b) => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

fn tidy(title: &str) -> String {
    let title = html_escape::decode_html_entities(title);
    let title = re(r"(?i)\s*live wallpapers?.*$").replace_all(&title, "");
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn item(id: String, title: String, thumb: String, url: String, ext: &str) -> Item {
    (id, title, thumb, url, ext.to_string())
}

fn motionbgs(query: &str, page: i64) -> Listing {
    let url = if query.is_empty() {
        format!("https://motionbgs.com/tag:anime/{page}/")
    } else {
        format!("https://motionbgs.com/search?q={}&page={page}", quote(query, "", true))
    };
    Ok(motionbgs_parse(&get(&url)?, page))
}

fn motionbgs_parse(body: &str, page: i64) -> (i64, Vec<Item>) {
    let card = re(r#"(?s)<a title="([^"]*)" href=/[\w-]+> <figure>(.*?)</figure>"#);
    let image = re(r"/i/c/546x308/media/(\d+)/([^\s>]+?\.jpg)\s");
    let mut items = Vec::new();
    for found in card.captures_iter(body) {
        if let Some(img) = image.captures(&found[2]) {
            let (media, name) = (&img[1], &img[2]);
            items.push(item(
                format!("motionbgs-{media}"),
                tidy(&found[1]),
                format!("https://motionbgs.com/i/c/546x308/media/{media}/{name}"),
                format!("https://motionbgs.com/dl/4k/{media}/"),
                ".mp4",
            ));
        }
    }
    let fallback = if items.len() >= 36 { page + 1 } else { page };
    let pages = re(r"/tag:[\w-]+/(\d+)/").captures_iter(body).filter_map(|c| c[1].parse().ok()).chain([fallback]).max();
    (pages.unwrap(), items)
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn truthy(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    })
}

fn livebgs(query: &str, page: i64) -> Listing {
    let mut params = json!({"limit": LIVEBGS_PAGE, "offset": (page - 1) * LIVEBGS_PAGE});
    let method = if query.is_empty() {
        "getLatest"
    } else {
        params["query"] = json!(query);
        "search"
    };
    let text = json!({"0": {"json": params}}).to_string();
    let url = format!("https://livebgs.com/api/trpc/wallpapers.{method}?batch=1&input={}", quote(&text, "/", false));
    livebgs_parse(&get(&url)?, page)
}

fn livebgs_parse(body: &str, page: i64) -> Listing {
    let data: Value = serde_json::from_str(body)?;
    let entries = data[0]["result"]["data"]["json"].as_array().cloned().unwrap_or_default();
    let mut items = Vec::new();
    for entry in &entries {
        let link = truthy(entry.get("fourKUrl")).or(truthy(entry.get("hdUrl")));
        if let Some(link) = link.filter(|_| entry.get("type") == Some(&json!("LIVE_MP4"))) {
            items.push(item(
                format!("livebgs-{}", text_of(&entry["id"])),
                tidy(&truthy(entry.get("title")).map(text_of).unwrap_or_default()),
                truthy(entry.get("thumbnailImageUrl")).map(text_of).unwrap_or_default(),
                text_of(link),
                ".mp4",
            ));
        }
    }
    let pages = if entries.len() as i64 >= LIVEBGS_PAGE { page + 1 } else { page };
    Ok((pages, items))
}

fn moewalls(query: &str, page: i64) -> Listing {
    let mut url = format!("https://moewalls.com/page/{page}/");
    if !query.is_empty() {
        url += &format!("?s={}", quote(query, "", true));
    }
    Ok(moewalls_parse(&get(&url)?, page))
}

fn moewalls_parse(body: &str, page: i64) -> (i64, Vec<Item>) {
    let card = re(concat!(
        r#"<a title="([^"]*)" class="g1-frame" href="(https://moewalls\.com/[^"]+)">"#,
        r#"<div class="g1-frame-inner"><img [^>]*?src="([^"]+)""#
    ));
    let (mut items, mut seen) = (Vec::new(), std::collections::HashSet::new());
    for c in card.captures_iter(body) {
        let link = c[2].to_string();
        if seen.insert(link.clone()) {
            let slug = link.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            items.push(item(format!("moewalls-{slug}"), tidy(&c[1]), c[3].to_string(), link, ".webm"));
        }
    }
    let pages = re(r"/page/(\d+)/").captures_iter(body).filter_map(|c| c[1].parse().ok()).chain([page]).max();
    (pages.unwrap(), items)
}

fn wpe_catalog(query: &str) -> Result<Vec<(String, String, String, String)>, Error> {
    let mut items = Vec::new();
    for entry in fs::read_dir(&*WPE_ITEMS)?.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        let Ok(raw) = fs::read(format!("{}/{id}/project.json", *WPE_ITEMS)) else { continue };
        let Ok(project) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&raw)) else { continue };
        let title = truthy(project.get("title")).map(text_of).unwrap_or_else(|| id.clone());
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let kind = project.get("type").map(text_of).unwrap_or_default().to_lowercase();
        if (kind == "scene" || kind == "video") && title.to_lowercase().contains(&query.to_lowercase()) {
            let preview = project.get("preview").and_then(Value::as_str).unwrap_or("").to_string();
            items.push((title.to_lowercase(), title, id, preview));
        }
    }
    items.sort();
    Ok(items)
}

fn wpe_thumb(id: &str, preview: &str) -> String {
    let source = format!("{}/{id}/{preview}", *WPE_ITEMS);
    if !preview.to_lowercase().ends_with(".gif") {
        return source;
    }
    let target = format!("{}/wpe-{id}.jpg", *THUMBS);
    if let (false, Some(ffmpeg)) = (Path::new(&target).exists(), which("ffmpeg")) {
        let _ = fs::create_dir_all(&*THUMBS);
        if let Ok(mut child) = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-i", &source, "-frames:v", "1", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            wait_timeout(&mut child, Duration::from_secs(15));
        }
    }
    target
}

fn wpe(query: &str, page: i64) -> Listing {
    let catalog = wpe_catalog(query)?;
    let start = ((page.max(1) - 1) as usize * WPE_PAGE).min(catalog.len());
    let chosen = &catalog[start..(start + WPE_PAGE).min(catalog.len())];
    let thumbs: Vec<std::sync::Mutex<String>> = chosen.iter().map(|_| Default::default()).collect();
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(row) = chosen.get(i) else { break };
                *thumbs[i].lock().unwrap() = wpe_thumb(&row.2, &row.3);
            });
        }
    });
    let items = chosen
        .iter()
        .zip(thumbs)
        .map(|(row, thumb)| item(format!("wpe-{}", row.2), tidy(&row.1), thumb.into_inner().unwrap(), row.2.clone(), ".wpe"))
        .collect();
    Ok((1.max(catalog.len().div_ceil(WPE_PAGE) as i64), items))
}

fn noctalia_get(path: &str) -> String {
    capture(Command::new("noctalia").args(["msg", "config-get", path]), Duration::from_secs(5))
        .map(|s| s.trim().trim_matches('\'').to_string())
        .unwrap_or_default()
}

// linux-wallpaperengine has no center or tile, so those crop like span does on one screen.
fn wpe_scaling(mode: &str) -> &'static str {
    match mode {
        "fit" => "fit",
        "stretch" => "stretch",
        _ => "fill",
    }
}

// mpv cannot tile a video, so repeat and span crop.
fn mpv_fill(mode: &str) -> &'static str {
    match mode {
        "center" => "keepaspect=yes panscan=0 video-unscaled=yes",
        "fit" => "keepaspect=yes panscan=0",
        "stretch" => "keepaspect=no panscan=0",
        _ => "keepaspect=yes panscan=1.0",
    }
}

fn fill(mode: &str) -> Result<(), String> {
    if !FILL_MODES.contains(&mode) {
        return Err(format!("unknown fill mode {mode:?}, use one of: {}", FILL_MODES.join(" ")));
    }
    run_quiet("noctalia", &["msg", "config-set", "wallpaper.fill_mode", &format!("\"{mode}\"")]);
    let mpv = mpv_fill(mode);
    if noctalia_get(MPV_OPTIONS) != mpv {
        run_quiet("noctalia", &["msg", "config-set", MPV_OPTIONS, &format!("\"{mpv}\"")]);
    }
    Ok(())
}

// The engine saves one frame of what it renders; that frame becomes Noctalia's wallpaper underneath,
// so colors, Discord and the other templates follow the Workshop wallpaper instead of the last still.
fn wpe_launch(id: &str) {
    let _ = fs::create_dir_all(&*WPE_SNAPS);
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let snap = format!("{}/{id}-{stamp}.jpg", *WPE_SNAPS);
    let mut command = Command::new("linux-wallpaperengine");
    command
        .args(["--screen-root", "DP-1", "--bg", &format!("{}/{id}", *WPE_ITEMS), "--assets-dir", &WPE_ASSETS])
        .args(["--scaling", wpe_scaling(&noctalia_get("wallpaper.fill_mode")), "--silent"])
        .args(["--screenshot", &snap, "--screenshot-delay", "5"]);
    if let Ok(mut child) = detached(&mut command).spawn() {
        thread::spawn(move || child.wait());
        wpe_theme(&snap);
        if let Ok(me) = env::current_exe() {
            let _ = detached(Command::new(me).args(["wpe-film", id])).spawn().map(|mut c| thread::spawn(move || c.wait()));
        }
    }
}

fn detached(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        })
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        unsafe { libc::kill(self.0.id() as i32, libc::SIGTERM) };
        if wait_timeout(&mut self.0, Duration::from_secs(1)).is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

const FILM_SECONDS: u64 = 12;
const FILM_KEEP: usize = 40;
// The pointer starts on the last screen, so the wallpaper is filmed on the first.
const FILM_SCREENS: &str = r#"[general]
show_cheatsheet = false

[output.HEADLESS-1]
mode = "2580x1080@60"
position = [0, 0]

[output.HEADLESS-2]
mode = "640x360@30"
position = [2580, 0]
"#;
// A bus of its own that starts no desktop services.
const FILM_BUS: &str = r#"<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#;

// Discord can only play a video, so a scene is filmed once on a hidden screen and kept as a seamless loop.
fn wpe_film(id: &str) -> Result<(), Error> {
    let Some(Workshop::Scene(target)) = tools::wpe_kind(id) else { return Ok(()) };
    let lock = fs::File::create(format!("/run/user/{}/wpe-film.lock", uid()))?;
    unsafe {
        libc::nice(10);
        libc::flock(lock.as_raw_fd(), libc::LOCK_EX);
    }
    if Path::new(&target).exists() || fs::read_to_string(&*WPE_LAST)?.trim() != id {
        return Ok(());
    }
    let dir = format!("/run/user/{}/wpe-film-{}", uid(), std::process::id());
    std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&dir)?;
    let made = film(id, &dir, &target);
    let _ = fs::remove_dir_all(&dir);
    made
}

fn film(id: &str, dir: &str, target: &str) -> Result<(), Error> {
    fs::write(format!("{dir}/screens.toml"), FILM_SCREENS)?;
    fs::write(format!("{dir}/bus.conf"), FILM_BUS)?;
    let mut shoot = Command::new("dbus-run-session");
    shoot.arg(format!("--config-file={dir}/bus.conf")).arg("--").arg(env::current_exe()?).args(["wpe-shoot", id, dir]);
    let mut shoot = detached(&mut shoot).spawn()?;
    if !wait_timeout(&mut shoot, Duration::from_secs(FILM_SECONDS + 30)).is_some_and(|s| s.success()) {
        return Err("filming failed".into());
    }
    let raw = format!("{dir}/raw.mp4");
    let mut probe = Command::new("ffprobe");
    probe.args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", &raw]);
    let length: f64 = capture(&mut probe, Duration::from_secs(10)).ok_or("no film")?.trim().parse()?;
    if length < 5.0 {
        return Err("film too short".into());
    }
    let folder = Path::new(target).parent().ok_or("no folder")?;
    fs::create_dir_all(folder)?;
    let part = format!("{target}.part");
    // The last second fades into the first, so the loop has no visible jump.
    let filter = format!(
        "[0:v]fps=30,format=yuv420p,split[a][b];[a]trim=start=1,setpts=PTS-STARTPTS[main];[b]trim=end=1,setpts=PTS-STARTPTS[head];[main][head]xfade=transition=fade:duration=1:offset={:.3}",
        length - 2.0
    );
    let done = detached(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i", &raw, "-filter_complex", &filter]).args([
        "-an", "-c:v", "libx264", "-preset", "fast", "-crf", "21", "-movflags", "+faststart", "-f", "mp4", &part,
    ]))
    .status()?;
    if !done.success() {
        let _ = fs::remove_file(&part);
        return Err("could not make the loop".into());
    }
    fs::rename(&part, target)?;
    let mut loops: Vec<_> = fs::read_dir(folder)?.flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    loops.sort();
    for (_, old) in loops.iter().rev().skip(FILM_KEEP) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

fn wpe_shoot(id: &str, dir: &str) -> Result<(), Error> {
    if !tools::workshop_id_ok(id) {
        return Err("bad id".into());
    }
    let hidden = |program: &str| {
        let mut command = Command::new(program);
        command.env("XDG_RUNTIME_DIR", dir).env("HOME", dir).env_remove("DISPLAY").env("PULSE_SERVER", "unix:/nonexistent");
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
    };
    let (items, assets) = (format!("{}/{id}", *WPE_ITEMS), &*WPE_ASSETS);
    let _screen = Running(
        hidden("umbriel")
            .env_remove("WAYLAND_DISPLAY")
            .env("WLR_BACKENDS", "headless")
            .env("WLR_HEADLESS_OUTPUTS", "2")
            .args(["-c", &format!("{dir}/screens.toml")])
            .spawn()?,
    );
    let socket = (0..50)
        .find_map(|_| {
            thread::sleep(Duration::from_millis(200));
            fs::read_dir(dir).ok()?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).find(|n| re(r"^wayland-\d+$").is_match(n))
        })
        .ok_or("no hidden screen")?;
    thread::sleep(Duration::from_millis(800));
    // The frame rate comes first, so WPE_PATTERN never takes this one for the real wallpaper.
    let _engine = Running(
        hidden("linux-wallpaperengine")
            .env("WAYLAND_DISPLAY", &socket)
            .args(["--fps", "30", "--screen-root", "HEADLESS-1", "--bg", &items, "--assets-dir", assets])
            .args(["--scaling", "fill", "--silent", "--no-audio-processing", "--no-fullscreen-pause"])
            .spawn()?,
    );
    thread::sleep(Duration::from_secs(5));
    let mut camera = hidden("wf-recorder")
        .env("WAYLAND_DISPLAY", &socket)
        .args(["-o", "HEADLESS-1", "-f", &format!("{dir}/raw.mp4"), "-c", "h264_nvenc", "-r", "30", "-y", "--no-dmabuf", "-D"])
        .args(["-p", "cq=20", "-p", "preset=p5"])
        .spawn()?;
    thread::sleep(Duration::from_secs(FILM_SECONDS));
    unsafe { libc::kill(camera.id() as i32, libc::SIGINT) };
    if wait_timeout(&mut camera, Duration::from_secs(5)).is_none() {
        let _ = camera.kill();
        return Err("the recorder hung".into());
    }
    Ok(())
}

// An engine that lost its screen ignores SIGTERM.
fn wpe_kill() {
    for signal in ["-TERM", "-KILL"] {
        let _ = Command::new("pkill").args([signal, "-f", WPE_PATTERN]).stderr(Stdio::null()).status();
        for _ in 0..20 {
            let running = Command::new("pgrep").args(["-f", WPE_PATTERN]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            if !running.is_ok_and(|s| s.success()) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn wpe_held() -> bool {
    let held = fs::metadata(&*WPE_HOLD).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    held.is_some_and(|age| age < Duration::from_secs(30))
}

#[derive(Default)]
struct Screen {
    on: bool,
    drawn: bool,
}

impl Screen {
    fn update(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else { return };
        let Some(data) = event["data"].as_array() else { return };
        match event["event"].as_str() {
            Some("outputs") => self.on = data.iter().any(|o| o["name"] == "DP-1" && o["enabled"] == true),
            Some("layers") => {
                self.drawn = data
                    .iter()
                    .any(|l| l["namespace"] == "linux-wallpaperengine" && l["output"] == "DP-1" && l["mapped"] == true)
            }
            _ => {}
        }
    }
}

fn wpe_wait(tries: u32) -> Duration {
    Duration::from_secs(10 << tries.min(5))
}

// The engine never makes a new layer after its monitor disconnects, so start it again when the layer is missing.
fn wpe_watch() {
    let Ok(mut events) = Command::new("umbriel")
        .args(["subscribe", "outputs,layers"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let Some(out) = events.stdout.take() else { return };
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let mut screen = Screen::default();
    let mut since = Instant::now();
    let mut tries = 0;
    loop {
        let before = (screen.on, screen.drawn);
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(line) => screen.update(&line),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if before != (screen.on, screen.drawn) {
            since = Instant::now();
        }
        if !screen.on || (screen.drawn && since.elapsed() > Duration::from_secs(60)) {
            tries = 0;
        }
        if !screen.on || screen.drawn || since.elapsed() < wpe_wait(tries) || wpe_held() {
            continue;
        }
        let id = fs::read_to_string(&*WPE_LAST).unwrap_or_default();
        if !tools::workshop_id_ok(id.trim()) {
            continue;
        }
        wpe_kill();
        wpe_launch(id.trim());
        tries += 1;
        since = Instant::now();
    }
    let _ = events.wait();
}

fn wpe_theme(snap: &str) {
    let mut last = 0;
    for _ in 0..80 {
        thread::sleep(Duration::from_millis(250));
        let size = fs::metadata(snap).map_or(0, |m| m.len());
        if size > 0 && size == last {
            run_quiet("noctalia", &["msg", "wallpaper-set", snap]);
            for old in fs::read_dir(&*WPE_SNAPS).into_iter().flatten().flatten() {
                if old.path() != Path::new(snap) {
                    let _ = fs::remove_file(old.path());
                }
            }
            return;
        }
        last = size;
    }
}

fn wpe_stop() {
    if wpe_held() {
        return;
    }
    wpe_kill();
    let _ = fs::remove_file(&*WPE_LAST);
}

fn wpe_restore() {
    let Ok(id) = fs::read_to_string(&*WPE_LAST) else { return };
    let id = id.trim();
    if id.is_empty() {
        return;
    }
    let _ = fs::File::create(&*WPE_HOLD);
    thread::sleep(Duration::from_secs(20));
    if env::var_os("WPE_DRY").is_some_and(|v| !v.is_empty()) {
        println!("would launch {id}");
        std::process::exit(0);
    }
    wpe_launch(id);
}

fn wpe_hold(seconds: u64) {
    if let Ok(file) = fs::File::create(&*WPE_HOLD) {
        let when = SystemTime::now() - Duration::from_secs(30 - seconds);
        let _ = file.set_times(fs::FileTimes::new().set_accessed(when).set_modified(when));
    }
}

fn forget_static() {
    let _ = fs::remove_file(format!("/run/user/{}/wall-static-last", uid()));
}

fn live_apply(path: &str) {
    forget_static();
    wpe_stop();
    run_quiet("noctalia", &["msg", "plugin", "noctalia/mpvpaper:service", "all", "set", path]);
}

fn wpe_apply(id: &str) {
    if !tools::workshop_id_ok(id) {
        eprintln!("wall-sites: workshop id must be digits, got {id:?}");
        std::process::exit(2);
    }
    forget_static();
    wpe_hold(30);
    run_quiet("noctalia", &["msg", "plugin", "noctalia/mpvpaper:service", "all", "clear-all"]);
    wpe_kill();
    let _ = fs::write(&*WPE_LAST, id);
    wpe_launch(id);
    wpe_hold(8);
}

fn steam(query: &str, page: i64) -> Listing {
    let mut params = vec![
        ("appid", "431960".to_string()),
        ("section", "readytouseitems".into()),
        ("numperpage", "24".into()),
        ("p", page.to_string()),
    ];
    if query.is_empty() {
        params.extend([("browsesort", "trend".into()), ("actualsort", "trend".into()), ("days", "7".into())]);
    } else {
        params.extend([("searchtext", query.to_string()), ("browsesort", "textsearch".into()), ("actualsort", "textsearch".into())]);
    }
    let encoded: Vec<String> = params.iter().map(|(k, v)| format!("{}={}", quote(k, "", true), quote(v, "", true))).collect();
    Ok(steam_parse(&get(&format!("https://steamcommunity.com/workshop/browse/?{}", encoded.join("&")))?, page))
}

fn steam_parse(body: &str, page: i64) -> (i64, Vec<Item>) {
    let data = body.replace("\\\\\"", "\0").replace("\\\"", "\"");
    let header = re(r#""publishedfileid":"(\d+)""#);
    let card = re(r#""preview_url":"([^"]+)","title":"([^"]*)""#);
    let (mut items, mut seen, mut pos) = (Vec::new(), std::collections::HashSet::new(), 0);
    while let Some(head) = header.captures_at(&data, pos) {
        let whole = head.get(0).unwrap();
        let limit = data[whole.end()..].find("\"publishedfileid\"").map_or(data.len(), |i| whole.end() + i);
        match card.captures_at(&data, whole.end()).filter(|c| c.get(0).unwrap().start() < limit) {
            Some(c) => {
                let id = head[1].to_string();
                if seen.insert(id.clone()) {
                    items.push(item(
                        format!("steam-{id}"),
                        tidy(&c[2].replace('\0', "\"")),
                        c[1].replace("\\/", "/") + "?imw=480&imh=270&ima=fit",
                        id,
                        ".steam",
                    ));
                }
                pos = c.get(0).unwrap().end();
            }
            None => pos = whole.start() + 1,
        }
    }
    let count = re(r"([\d,]+) entries")
        .captures(body)
        .and_then(|c| c[1].replace(',', "").parse::<i64>().ok())
        .unwrap_or(items.len() as i64);
    items.truncate(24);
    (page.max((count + 23).div_euclid(24)), items)
}

fn notify(title: &str, message: &str, urgent: bool) {
    let mut command = Command::new("notify-send");
    command.args(["-a", "Wallpapers"]);
    if urgent {
        command.args(["-u", "critical"]);
    }
    let _ = command.args([title, message]).stderr(Stdio::null()).status();
}

fn steam_download(id: &str) -> Option<String> {
    let user = fs::read_to_string(&*STEAM_USER).map(|u| u.trim().to_string()).unwrap_or_default();
    if user.is_empty() {
        return Some("Steam login needed: run steamcmd-login in a terminal.".into());
    }
    let target = format!("{}/{id}", *WPE_ITEMS);
    let _ = fs::create_dir_all(&*STEAM_HOME);
    let lock = fs::File::create(format!("{}/download.lock", *STEAM_HOME)).ok()?;
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
    if Path::new(&target).is_dir() {
        return None;
    }
    let out = capture(
        Command::new("steamcmd").args(["+login", &user, "+workshop_download_item", "431960", id, "+quit"]).env("HOME", &*STEAM_HOME),
        Duration::from_secs(3000),
    )
    .unwrap_or_default();
    if out.contains("Invalid Password") {
        return Some("Steam login expired: run steamcmd-login in a terminal.".into());
    }
    let Some(found) = re(r#"Success\. Downloaded item \d+ to "([^"]+)""#).captures(&out) else {
        let plain = re(r"\x1b\[[0-9;]*m").replace_all(&out, "");
        let last = plain.lines().filter(|l| l.contains("ERROR")).last();
        return Some(last.map_or("steamcmd did not finish the download.".into(), |l| l.chars().take(160).collect()));
    };
    let from = found[1].to_string();
    if fs::canonicalize(&from).ok() != fs::canonicalize(&target).ok() {
        let _ = fs::create_dir_all(&*WPE_ITEMS);
        if fs::rename(&from, &target).is_err() {
            let _ = Command::new("mv").args(["--", &from, &target]).status();
        }
    }
    None
}

fn applying() -> bool {
    env::var_os("WALL_SITES_NO_APPLY").is_none_or(|v| v.is_empty())
}

fn steam_fetch(id: &str, title: &str) {
    if let Some(problem) = steam_download(id) {
        return notify("Steam Workshop", &problem, true);
    }
    if applying() {
        wpe_apply(id);
    }
    notify("Steam Workshop", &format!("{title} is set."), false);
}

fn moewalls_video(page: &str) -> Option<String> {
    let body = get(page).ok()?;
    let found = re(r#"<source src="(/wp-content/uploads/preview/[^"]+)""#).captures(&body)?;
    Some(format!("https://moewalls.com{}", &found[1]))
}

fn video_fetch(id: &str, extension: &str, url: &str, title: &str) {
    let folder = expand("~/Pictures/Live Wallpapers");
    let _ = fs::create_dir_all(&folder);
    let name = re("[^a-z0-9]+").replace_all(&title.to_lowercase(), "-").trim_matches('-').to_string();
    let prefix = if name.is_empty() { String::new() } else { name + "_" };
    let mut dest = format!("{folder}/{prefix}{id}{extension}");
    let (exact, suffix) = (format!("{id}{extension}"), format!("_{id}{extension}"));
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file == exact || file.ends_with(&suffix) {
            dest = format!("{folder}/{file}");
        }
    }
    if fs::metadata(&dest).map_or(true, |m| m.len() == 0) {
        let mut url = url.to_string();
        if extension == ".webm" {
            match moewalls_video(&url) {
                Some(video) => url = video,
                None => return notify("Wallpapers", &format!("No video found for {title}"), true),
            }
        }
        let part = format!("{dest}.part");
        let ok = Command::new("curl")
            .args(["-fsSL", "-A", AGENT, "-o", &part, &url])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            let _ = fs::remove_file(&part);
            return notify("Wallpapers", &format!("Download failed: {title}"), true);
        }
        let _ = fs::rename(&part, &dest);
    }
    if applying() {
        forget_static();
        wpe_stop();
        run_quiet("noctalia", &["msg", "plugin", "noctalia/mpvpaper:service", "all", "set", &dest]);
    }
    notify("Wallpapers", &format!("{title} is set."), false);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    match arg(1) {
        "preview" => match moewalls_video(arg(2)) {
            Some(video) => println!("{video}"),
            None => std::process::exit(1),
        },
        "steam-fetch" => steam_fetch(arg(2), arg(3)),
        "video-fetch" => video_fetch(arg(2), arg(3), arg(4), arg(5)),
        "wpe-apply" => wpe_apply(arg(2)),
        "wpe-stop" => wpe_stop(),
        "wpe-film" | "wpe-shoot" => {
            let done = if arg(1) == "wpe-film" { wpe_film(arg(2)) } else { wpe_shoot(arg(2), arg(3)) };
            if let Err(e) = done {
                eprintln!("wall-sites: {e}");
                std::process::exit(1);
            }
        }
        "wpe-restore" => {
            wpe_restore();
            wpe_watch();
        }
        "live-apply" => live_apply(arg(2)),
        "fill" => {
            if let Err(e) = fill(arg(2)) {
                eprintln!("wall-sites: {e}");
                std::process::exit(2);
            }
        }
        site => {
            let lister: fn(&str, i64) -> Listing = match site {
                "motionbgs" => motionbgs,
                "livebgs" => livebgs,
                "moewalls" => moewalls,
                "wpe" => wpe,
                "steam" => steam,
                _ => {
                    eprintln!("usage: wall-sites <motionbgs|livebgs|moewalls|wpe|steam> PAGE [QUERY...]");
                    eprintln!("       wall-sites <preview|steam-fetch|video-fetch|wpe-apply|wpe-stop|wpe-film|wpe-restore|live-apply|fill> ...");
                    std::process::exit(2);
                }
            };
            let Ok(page) = arg(2).trim().parse::<i64>() else {
                eprintln!("wall-sites: bad page number {:?}", arg(2));
                std::process::exit(2);
            };
            let query = args.get(3..).unwrap_or_default().join(" ").trim().to_string();
            match lister(&query, page) {
                Ok((pages, items)) => {
                    let mut out = format!("{pages}\n");
                    for (a, b, c, d, e) in items {
                        let fields = [a, b, c, d, e].map(|f| f.replace('\t', " "));
                        out += &fields.join("\t");
                        out.push('\n');
                    }
                    print!("{out}");
                }
                Err(e) => {
                    eprintln!("wall-sites: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_rejects_unknown_modes() {
        for bad in ["", "bogus", "Crop", "crop\" panscan=9", "stretch\nfit", "../crop"] {
            assert!(fill(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn screen_follows_the_monitor_and_the_engine() {
        let mut screen = Screen::default();
        let layer = r#"{"event":"layers","data":[{"namespace":"linux-wallpaperengine","output":"DP-1","mapped":true}]}"#;
        screen.update(r#"{"event":"outputs","data":[{"name":"DP-1","enabled":true}]}"#);
        screen.update(layer);
        assert!(screen.on && screen.drawn);
        screen.update(r#"{"event":"layers","data":[{"namespace":"noctalia-wallpaper","output":"DP-1","mapped":true}]}"#);
        screen.update(r#"{"event":"outputs","data":[]}"#);
        assert!(!screen.on && !screen.drawn);
        screen.update(r#"{"event":"outputs","data":[{"name":"DP-1","enabled":true}]}"#);
        assert!(screen.on && !screen.drawn);
        for bad in ["", "not json", "[]", r#"{"event":"outputs"}"#, r#"{"event":"layers","data":7}"#] {
            screen.update(bad);
            assert!(screen.on && !screen.drawn, "{bad:?} changed the state");
        }
    }

    #[test]
    fn relaunch_waits_grow_and_stop_growing() {
        assert_eq!(wpe_wait(0).as_secs(), 10);
        assert_eq!(wpe_wait(1).as_secs(), 20);
        assert_eq!(wpe_wait(99).as_secs(), 320);
    }

    #[test]
    fn every_mode_maps_for_video_and_workshop() {
        for mode in FILL_MODES {
            assert!(["fill", "fit", "stretch"].contains(&wpe_scaling(mode)));
            assert!(mpv_fill(mode).starts_with("keepaspect="));
        }
        assert_eq!(wpe_scaling("crop"), "fill");
        assert_eq!(mpv_fill("stretch"), "keepaspect=no panscan=0");
        assert!(mpv_fill("center").contains("video-unscaled=yes"));
    }
}
