pub mod agree;
pub mod facts;
pub mod pages;

use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

pub fn home() -> String {
    env::var("HOME").unwrap_or_default()
}

pub fn expand(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{}/{}", home(), rest),
        None => path.to_string(),
    }
}

pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub const WPE_ITEMS: &str = "~/.local/share/Steam/steamapps/workshop/content/431960";
pub const WPE_LAST: &str = "~/.local/state/noctalia/wpe-last";
pub const WPE_LOOPS: &str = "~/.cache/walls/loops";

pub fn workshop_id_ok(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

pub enum Workshop {
    Video(String),
    Scene(String),
}

pub fn wpe_kind(id: &str) -> Option<Workshop> {
    if !workshop_id_ok(id) {
        return None;
    }
    let dir = format!("{}/{id}", expand(WPE_ITEMS));
    let project: serde_json::Value = serde_json::from_slice(&fs::read(format!("{dir}/project.json")).ok()?).ok()?;
    if !project.get("type")?.as_str()?.eq_ignore_ascii_case("video") {
        return Some(Workshop::Scene(format!("{}/{id}.mp4", expand(WPE_LOOPS))));
    }
    let file = project.get("file")?.as_str()?;
    if file.contains("..") || file.starts_with('/') {
        return None;
    }
    Some(Workshop::Video(format!("{dir}/{file}")))
}

// The video behind the active Wallpaper Engine wallpaper. A scene has none, so its filmed loop stands in.
pub fn wpe_video() -> Option<String> {
    let id = fs::read_to_string(expand(WPE_LAST)).ok()?;
    let (Workshop::Video(path) | Workshop::Scene(path)) = wpe_kind(id.trim())?;
    std::path::Path::new(&path).is_file().then_some(path)
}

pub fn current_wallpaper() -> Option<String> {
    let text = fs::read_to_string(home() + "/.local/state/noctalia/settings.toml").ok()?;
    let data: toml::Table = text.parse().ok()?;
    let wall = data.get("wallpaper")?.as_table()?;
    let mut entries: Vec<&toml::Value> = Vec::new();
    if let Some(monitors) = wall.get("monitors").and_then(|v| v.as_table()) {
        entries.extend(monitors.values());
    }
    entries.extend(["last", "default"].iter().filter_map(|k| wall.get(*k)));
    entries
        .into_iter()
        .filter_map(|e| e.as_table()?.get("path")?.as_str())
        .find(|p| !p.is_empty())
        .map(String::from)
}

pub fn which(name: &str) -> Option<String> {
    env::var("PATH").ok()?.split(':').map(|dir| format!("{dir}/{name}")).find(|p| {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    })
}

pub fn wait_timeout(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub fn capture(cmd: &mut Command, limit: Duration) -> Option<String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let mut err = child.stderr.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut out, &mut buf).ok();
        buf
    });
    thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));
    wait_timeout(&mut child, limit)?;
    Some(String::from_utf8_lossy(&reader.join().ok()?).into_owned())
}

pub fn run_quiet(program: &str, args: &[&str]) {
    let _ = Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_id_is_digits_only() {
        assert!(workshop_id_ok("2414097680"));
        for bad in ["", "../etc", "12 34", "12;rm", "１２"] {
            assert!(!workshop_id_ok(bad), "{bad:?} passed");
        }
    }

    #[test]
    fn wpe_video_stays_in_its_folder() {
        let home = std::env::temp_dir().join(format!("wpe-video-test-{}", std::process::id()));
        let item = home.join(".local/share/Steam/steamapps/workshop/content/431960/42");
        fs::create_dir_all(&item).unwrap();
        fs::create_dir_all(home.join(".local/state/noctalia")).unwrap();
        fs::write(home.join(".local/state/noctalia/wpe-last"), "42\n").unwrap();
        fs::write(item.join("clip.mp4"), b"x").unwrap();
        env::set_var("HOME", &home);
        let video = |project: &str| {
            fs::write(item.join("project.json"), project).unwrap();
            wpe_video()
        };
        assert!(video(r#"{"type":"Video","file":"clip.mp4"}"#).unwrap().ends_with("/431960/42/clip.mp4"));
        assert_eq!(video(r#"{"type":"scene","file":"clip.mp4"}"#), None);
        fs::create_dir_all(home.join(".cache/walls/loops")).unwrap();
        fs::write(home.join(".cache/walls/loops/42.mp4"), b"x").unwrap();
        assert!(video(r#"{"type":"scene","file":"scene.json"}"#).unwrap().ends_with("/walls/loops/42.mp4"));
        assert_eq!(video(r#"{"type":"video","file":"../../../../../../../../etc/passwd"}"#), None);
        assert_eq!(video(r#"{"type":"video","file":"/etc/passwd"}"#), None);
        fs::write(home.join(".local/state/noctalia/wpe-last"), "../42").unwrap();
        assert_eq!(video(r#"{"type":"video","file":"clip.mp4"}"#), None);
        fs::remove_dir_all(&home).unwrap();
    }
}
