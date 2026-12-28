use std::{env, fs, process::Command, thread, time::Duration};
use tools::expand;

const HZ: [f64; 10] = [60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0];
const Q: f64 = 1.41;

const ARENA: &str = "eq_arena9";
const DEVICES: [(&str, &str); 2] = [("arctis", "eq_arctis"), ("arena9", ARENA)];

const PRESETS: [(&str, [f64; 10]); 21] = [
    ("flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("anime", [3.0, 1.5, -1.0, 0.0, 1.0, 2.5, 0.0, 1.5, 1.0, 0.5]),
    ("movies", [4.0, 2.0, -1.5, 0.0, 1.5, 3.0, 1.5, 0.0, 0.0, 0.0]),
    ("classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
    ("club", [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
    ("dance", [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
    ("fullbass", [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
    ("fullbasstreble", [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0]),
    ("fulltreble", [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 16.0, 16.0, 16.0, 16.8]),
    ("headphones", [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.8, 14.4]),
    ("largehall", [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0]),
    ("live", [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4]),
    ("party", [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
    ("pop", [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
    ("reggae", [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
    ("rock", [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
    ("ska", [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
    ("soft", [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
    ("softrock", [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8]),
    ("techno", [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
    ("smooth", [1.0, 1.5, 0.5, 0.0, -1.0, -3.5, -4.5, -3.0, -3.0, -3.0]),
];

// SteelSeries GG's own Sonar presets (Hz, dB), all with GG's width of 0.707. Numbers from
// https://github.com/loteran/Arctis-Sound-Manager/tree/main/src/arctis_sound_manager/gui/presets
const GG_Q: f64 = 0.707;
const GG_PRESETS: [(&str, &[(f64, f64)]); 18] = [
    ("flat", &[]),
    ("deepbass", &[(60.0, 6.0), (150.0, 3.0), (350.0, -2.5), (11000.0, 3.0)]),
    ("punchy", &[(60.0, 5.0), (350.0, -2.5), (11000.0, 5.0)]),
    ("bright", &[(350.0, -2.5), (5000.0, 3.0), (11000.0, 5.0)]),
    ("edm", &[(55.0, 2.0), (100.0, 3.0), (200.0, -1.0), (2200.0, 2.5)]),
    ("trap", &[(80.0, 4.1), (200.0, 2.0), (6710.0, 1.5)]),
    ("hiphop", &[(45.0, 2.5), (150.0, 2.8)]),
    ("pop", &[(102.0, 2.0), (1500.0, 1.0), (4000.0, 2.2)]),
    ("rock", &[(120.0, 2.0), (1800.0, 1.0), (4130.0, 2.0)]),
    ("metal", &[(118.5, 2.5), (1500.0, 1.5), (4000.0, 2.5)]),
    ("kpop", &[(100.0, 2.5), (2460.0, 2.0), (6210.0, 1.5)]),
    ("synthwave", &[(100.0, 2.8), (5000.0, 3.0)]),
    ("lofi", &[(100.0, 2.0), (1330.0, -1.0), (7500.0, 1.0)]),
    ("reggae", &[(110.0, 2.5), (2500.0, 1.5)]),
    ("afrobeats", &[(150.0, 2.0), (2500.0, 1.5)]),
    ("jazz", &[(110.0, 1.6), (6500.0, -1.0)]),
    ("classical", &[(80.0, 1.5), (150.0, 1.5), (4570.0, 1.6)]),
    ("immersion", &[(80.0, 4.0), (150.0, 2.0), (500.0, -2.5), (6000.0, 3.0), (12000.0, 4.0)]),
];

type Band = (f64, f64, f64);

// These two start with a low shelf in GG. The first two bands here draw the same curve.
const GG_SHELVES: [(&str, &[Band]); 2] = [
    ("clearvocals", &[(38.0, -1.9, 0.402), (126.0, -1.0, 0.981), (350.0, -2.5, GG_Q), (1000.0, 4.0, GG_Q), (3000.0, 4.0, GG_Q)]),
    ("dialogs", &[(33.0, -2.6, 0.817), (76.0, -1.9, 0.948), (600.0, 3.0, GG_Q), (2000.0, 4.0, GG_Q), (8000.0, 3.0, GG_Q)]),
];

#[derive(Clone, Debug, PartialEq)]
struct Curve {
    gains: Vec<f64>,
    hz: Vec<f64>,
    q: Vec<f64>,
}

impl Curve {
    fn plain(gains: Vec<f64>) -> Self {
        Curve { gains, hz: HZ.to_vec(), q: vec![Q; 10] }
    }

    // Each point takes over the slider closest to it, the others stay where they are at 0 dB.
    fn from_points(points: &[Band]) -> Self {
        let mut curve = Curve::plain(vec![0.0; 10]);
        let mut next = 0;
        for (done, (hz, gain, q)) in points.iter().enumerate() {
            let last = 10 - (points.len() - done);
            let far = |i: &usize| (HZ[*i] / hz).ln().abs();
            let slot = (next..=last).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(next);
            (curve.hz[slot], curve.gains[slot], curve.q[slot]) = (*hz, *gain, *q);
            next = slot + 1;
        }
        curve
    }

    fn parse(gains: &str, hz: Option<&str>, q: Option<&str>) -> Option<Self> {
        let numbers = |text: &str| -> Vec<f64> { text.split_whitespace().filter_map(|v| v.parse().ok()).collect() };
        let bands = |text: Option<&str>, low: f64, high: f64| text.map(numbers).filter(|v| v.len() == 10 && v.iter().all(|x| (low..=high).contains(x)));
        let gains = numbers(gains);
        if gains.len() != 10 {
            return None;
        }
        let mut curve = Curve::plain(gains);
        if let (Some(hz), Some(q)) = (bands(hz, 20.0, 20000.0), bands(q, 0.1, 10.0)) {
            (curve.hz, curve.q) = (hz, q);
        }
        Some(curve)
    }

    fn text(&self, between: &str) -> String {
        let gains: Vec<String> = self.gains.iter().map(|g| format!("{g:.1}")).collect();
        let plain = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>().join(" ");
        [gains.join(" "), plain(&self.hz), plain(&self.q)].join(between)
    }
}

fn presets_for(device: &str) -> Vec<(&'static str, Curve)> {
    if device != "arena9" {
        return PRESETS.iter().map(|(n, g)| (*n, Curve::plain(g.to_vec()))).collect();
    }
    let peaks = GG_PRESETS.iter().map(|(n, p)| (*n, p.iter().map(|(hz, gain)| (*hz, *gain, GG_Q)).collect::<Vec<_>>()));
    let shelves = GG_SHELVES.iter().map(|(n, p)| (*n, p.to_vec()));
    peaks.chain(shelves).map(|(n, p)| (n, Curve::from_points(&p))).collect()
}

fn usage() -> ! {
    eprintln!("usage: eq status");
    eprintln!("       eq presets");
    eprintln!("       eq <arctis|arena9> <preset>");
    eprintln!("       eq <arctis|arena9> set <10 gains in dB>");
    eprintln!("       eq <arctis|arena9> save <name>");
    eprintln!("       eq <arctis|arena9> delete <name>");
    eprintln!("       eq presets <arctis|arena9>");
    eprintln!("       eq viz <arctis|arena9>");
    eprintln!("       eq restore");
    std::process::exit(2);
}

fn state_file(device: &str) -> String {
    expand(&format!("~/.local/state/eq/{device}"))
}

fn node_id(node: &str) -> Option<u64> {
    let out = Command::new("pw-dump").output().ok()?;
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    data.as_array()?.iter().find_map(|o| {
        let name = o.pointer("/info/props/node.name")?.as_str()?;
        if name == node {
            o.get("id")?.as_u64()
        } else {
            None
        }
    })
}

fn read_gains(node: &str) -> Option<Vec<f64>> {
    let id = node_id(node)?;
    let out = Command::new("pw-dump").arg(id.to_string()).output().ok()?;
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut gains = vec![0.0; 10];
    for object in data.as_array()? {
        let Some(props) = object.pointer("/info/params/Props").and_then(|p| p.as_array()) else {
            continue;
        };
        for entry in props {
            let Some(params) = entry.get("params").and_then(|p| p.as_array()) else {
                continue;
            };
            for pair in params.chunks(2) {
                if let [key, value] = pair {
                    let key = key.as_str().unwrap_or("");
                    if let Some(band) = key.strip_prefix('b').and_then(|k| k.strip_suffix(":Gain")) {
                        if let (Ok(i), Some(v)) = (band.parse::<usize>(), value.as_f64()) {
                            if i < 10 {
                                gains[i] = (v * 10.0).round() / 10.0;
                            }
                        }
                    }
                }
            }
        }
    }
    Some(gains)
}

// On the Arena 9 a slider changes its own band and nothing else. The headset is turned down by its highest slider.
fn preamp(node: &str, gains: &[f64]) -> f64 {
    if node == ARENA { 0.0 } else { -gains.iter().cloned().fold(0.0, f64::max) }
}

fn set(node: &str, params: &str) -> bool {
    let Some(id) = node_id(node) else {
        return false;
    };
    Command::new("pw-cli")
        .args(["set-param", &id.to_string(), "Props", &format!("{{ params = [ {params} ] }}")])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn apply(node: &str, curve: &Curve) -> bool {
    let mut params = format!("\"pre:Gain\" {:.1}", preamp(node, &curve.gains));
    for i in 0..10 {
        params += &format!(" \"b{i}:Freq\" {:.1} \"b{i}:Q\" {:.3} \"b{i}:Gain\" {:.1}", curve.hz[i], curve.q[i], curve.gains[i]);
    }
    set(node, &params)
}

fn save(device: &str, label: &str, curve: &Curve) {
    let path = state_file(device);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, format!("{label}\n{}\n", curve.text("\n")));
}

fn load(device: &str) -> Option<(String, Curve)> {
    let text = fs::read_to_string(state_file(device)).ok()?;
    let mut lines = text.lines();
    let label = lines.next()?.to_string();
    Some((label, Curve::parse(lines.next()?, lines.next(), lines.next())?))
}

fn node_for(device: &str) -> &'static str {
    DEVICES.iter().find(|(d, _)| *d == device).map(|(_, n)| *n).unwrap_or_else(|| usage())
}

fn show(curve: &Curve) -> String {
    curve.hz.iter().zip(&curve.gains).map(|(hz, g)| format!("{hz}:{g:+.1}")).collect::<Vec<_>>().join(" ")
}

const OUTPUTS: [(&str, &str); 2] = [
    ("arctis", "alsa_output.usb-SteelSeries_Arctis_Nova_Pro_Wireless-00.iec958-stereo"),
    ("arena9", "alsa_output.usb-SteelSeries_SteelSeries_Arena_9-00.analog-surround-51"),
];
const VIZ_BARS: usize = 32;
const VIZ_WINDOW: usize = 2048;
const VIZ_HOP: usize = 1024;

fn user_file(device: &str) -> String {
    expand(&format!("~/.local/state/eq/presets-{device}"))
}

fn clean_name(name: &str) -> Option<String> {
    let kept: String = name.chars().filter(|c| !c.is_control()).collect();
    let name: String = kept.trim().chars().take(32).collect();
    (!name.is_empty()).then_some(name)
}

fn parse_user(text: &str) -> Vec<(String, Curve)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some((parts.next()?.to_string(), Curve::parse(parts.next()?, parts.next(), parts.next())?))
        })
        .collect()
}

fn format_user(list: &[(String, Curve)]) -> String {
    list.iter().map(|(name, curve)| format!("{name}\t{}\n", curve.text("\t"))).collect()
}

fn user_presets(device: &str) -> Vec<(String, Curve)> {
    parse_user(&fs::read_to_string(user_file(device)).unwrap_or_default())
}

fn write_user(device: &str, list: &[(String, Curve)]) {
    let path = user_file(device);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, format_user(list));
}

fn bar_freq(i: usize) -> f32 {
    40.0 * (16000.0_f32 / 40.0).powf(i as f32 / (VIZ_BARS - 1) as f32)
}

fn goertzel(samples: &[f32], freq: f32, rate: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * freq / rate;
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
    for &x in samples {
        let s = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0)
}

fn bars(samples: &[f32], rate: f32) -> Vec<f32> {
    let n = samples.len();
    let windowed: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, x)| x * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (n - 1) as f32).cos()))
        .collect();
    let half_step = (16000.0_f32 / 40.0).powf(0.5 / (VIZ_BARS - 1) as f32);
    (0..VIZ_BARS)
        .map(|i| {
            let center = bar_freq(i);
            let (lo, hi) = (center / half_step, center * half_step);
            let points = 4;
            let power: f32 = (0..points)
                .map(|k| goertzel(&windowed, lo * (hi / lo).powf((k as f32 + 0.5) / points as f32), rate))
                .sum::<f32>()
                / points as f32;
            let amp = power.sqrt() / (n as f32 / 4.0);
            let db = 20.0 * amp.max(1e-9).log10();
            ((db + 72.0) / 66.0).clamp(0.0, 1.0)
        })
        .collect()
}

fn viz(device: &str) {
    let target = OUTPUTS.iter().find(|(d, _)| *d == device).map(|(_, n)| *n).unwrap_or_else(|| usage());
    let run = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let (out, alive, pid_file) = (format!("{run}/eq-viz"), format!("{run}/eq-viz.alive"), format!("{run}/eq-viz.pid"));
    if let Ok(old) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = old.trim().parse::<i32>() {
            if pid != std::process::id() as i32 && std::path::Path::new(&format!("/proc/{pid}")).exists() {
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
        }
    }
    let _ = fs::write(&pid_file, std::process::id().to_string());
    let _ = fs::write(&alive, "");
    let Ok(mut child) = Command::new("pw-record")
        .args(["--target", target, "-P", "{ stream.capture.sink = true node.name = eq-viz }", "--channels", "2", "--format", "f32", "--rate", "48000", "-"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return;
    };
    let Some(mut pipe) = child.stdout.take() else { return };
    let mut window = vec![0.0_f32; VIZ_WINDOW];
    let mut shown = vec![0.0_f32; VIZ_BARS];
    let mut raw = vec![0u8; VIZ_HOP * 2 * 4];
    loop {
        if std::io::Read::read_exact(&mut pipe, &mut raw).is_err() {
            break;
        }
        let fresh = fs::metadata(&alive).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(3));
        let mine = fs::read_to_string(&pid_file).map(|p| p.trim() == std::process::id().to_string()).unwrap_or(false);
        if !fresh || !mine {
            break;
        }
        window.drain(..VIZ_HOP);
        for frame in raw.chunks_exact(8) {
            let l = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
            let r = f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
            window.push((l + r) * 0.5);
        }
        for (s, v) in shown.iter_mut().zip(bars(&window, 48000.0)) {
            *s = if v > *s { *s * 0.4 + v * 0.6 } else { *s * 0.82 + v * 0.18 };
        }
        let text: Vec<String> = shown.iter().map(|v| format!("{v:.2}")).collect();
        let tmp = format!("{out}.tmp");
        if fs::write(&tmp, text.join(" ")).is_ok() {
            let _ = fs::rename(&tmp, &out);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if fs::read_to_string(&pid_file).map(|p| p.trim() == std::process::id().to_string()).unwrap_or(false) {
        let _ = fs::remove_file(&pid_file);
        let _ = fs::remove_file(&out);
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["presets"] => {
            for (name, _) in PRESETS {
                println!("{name}");
            }
        }
        ["presets", device] => {
            for (name, _) in presets_for(device) {
                println!("builtin\t{name}");
            }
            for (name, _) in user_presets(device) {
                println!("user\t{name}");
            }
        }
        ["viz", device] => viz(device),
        ["status"] => {
            for (device, node) in DEVICES {
                let (label, curve) = load(device).unwrap_or_else(|| ("flat".into(), Curve::plain(vec![0.0; 10])));
                match read_gains(node) {
                    Some(gains) => println!("{device} ({label}): {}", show(&Curve { gains, ..curve })),
                    None => println!("{device}: EQ not running"),
                }
            }
        }
        ["restore"] => {
            for (device, node) in DEVICES {
                let Some((_, curve)) = load(device) else {
                    continue;
                };
                for _ in 0..60 {
                    if apply(node, &curve) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
        [device, "set", gains @ ..] => {
            let node = node_for(device);
            let gains: Vec<f64> = gains.iter().filter_map(|g| g.parse().ok()).collect();
            if gains.len() != 10 || gains.iter().any(|g| g.abs() > 24.0) {
                eprintln!("eq: give 10 gains between -24 and 24 dB");
                std::process::exit(2);
            }
            let curve = match load(device) {
                Some((_, now)) => Curve { gains, ..now },
                None => Curve::plain(gains),
            };
            if !apply(node, &curve) {
                eprintln!("eq: {device} EQ is not running");
                std::process::exit(1);
            }
            save(device, "custom", &curve);
            println!("{device}: {}", show(&curve));
        }
        [device, "save", name @ ..] => {
            let node = node_for(device);
            let Some(name) = clean_name(&name.join(" ")) else {
                eprintln!("eq: give the preset a name");
                std::process::exit(2);
            };
            if presets_for(device).iter().any(|(n, _)| *n == name.to_lowercase()) {
                eprintln!("eq: {name} is a built-in preset, pick another name");
                std::process::exit(2);
            }
            let now = load(device).map(|(_, c)| c);
            let live = read_gains(node).map(|gains| match &now {
                Some(c) => Curve { gains, ..c.clone() },
                None => Curve::plain(gains),
            });
            let Some(curve) = live.or(now) else {
                eprintln!("eq: {device} EQ is not running");
                std::process::exit(1);
            };
            let mut list = user_presets(device);
            list.retain(|(n, _)| *n != name);
            list.push((name.clone(), curve.clone()));
            write_user(device, &list);
            save(device, &name, &curve);
            println!("{device}: saved {name}");
        }
        [device, "delete", name @ ..] => {
            node_for(device);
            let name = name.join(" ");
            let mut list = user_presets(device);
            let before = list.len();
            list.retain(|(n, _)| *n != name);
            if list.len() == before {
                eprintln!("eq: no saved preset named {name}");
                std::process::exit(2);
            }
            write_user(device, &list);
            println!("{device}: deleted {name}");
        }
        [device, preset @ ..] if !preset.is_empty() => {
            let node = node_for(device);
            let preset = preset.join(" ");
            let builtin = presets_for(device).into_iter().find(|(n, _)| *n == preset).map(|(n, c)| (n.to_string(), c));
            let Some((name, curve)) = builtin.or_else(|| user_presets(device).into_iter().find(|(n, _)| *n == preset)) else {
                eprintln!("eq: unknown preset {preset}, see: eq presets {device}");
                std::process::exit(2);
            };
            if !apply(node, &curve) {
                eprintln!("eq: {device} EQ is not running");
                std::process::exit(1);
            }
            save(device, &name, &curve);
            println!("{device} ({name}): {}", show(&curve));
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  YouTube\tfix\n "), Some("YouTubefix".to_string()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(50)).map(|n| n.len()), Some(32));
    }

    #[test]
    fn user_presets_round_trip() {
        let old = "Mine\t1.0 -2.5 0.0 0.0 0.0 0.0 0.0 0.0 0.0 3.0\n";
        let mine = vec![("Mine".to_string(), Curve::plain(vec![1.0, -2.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0]))];
        assert_eq!(parse_user(old), mine);
        assert_eq!(parse_user(&format_user(&mine)), mine);
        let rock = vec![("My rock".to_string(), presets_for("arena9").into_iter().find(|(n, _)| *n == "rock").unwrap().1)];
        assert_eq!(parse_user(&format_user(&rock)), rock);
        assert!(parse_user("bad line\nname\t1 2 3\n").is_empty());
        let bad = parse_user("x\t0 0 0 0 0 0 0 0 0 0\t0 0 0 0 0 0 0 0 0 0\t1 1 1 1 1 1 1 1 1 1\n");
        assert_eq!(bad[0].1.hz, HZ.to_vec());
    }

    #[test]
    fn sine_lights_its_own_bar() {
        let rate = 48000.0;
        let samples: Vec<f32> = (0..2048).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate).sin() * 0.5).collect();
        let b = bars(&samples, rate);
        assert_eq!(b.len(), VIZ_BARS);
        let top = b.iter().enumerate().fold((0, 0.0), |a, (i, v)| if *v > a.1 { (i, *v) } else { a }).0;
        assert!((bar_freq(top) / 1000.0).log2().abs() < 0.35, "top bar {top} at {} Hz", bar_freq(top));
    }

    // The Audio EQ Cookbook peak and low shelf: https://www.w3.org/TR/audio-eq-cookbook/
    fn db(freq: f64, hz: f64, gain: f64, q: f64, shelf: bool) -> f64 {
        let turn = |f: f64| 2.0 * std::f64::consts::PI * f / 48000.0;
        let (a, w0, w) = (10f64.powf(gain / 40.0), turn(hz), turn(freq));
        let (alpha, c) = (w0.sin() / (2.0 * q), w0.cos());
        let s = 2.0 * a.sqrt() * alpha;
        let (top, bottom) = if shelf {
            (
                [a * (a + 1.0 - (a - 1.0) * c + s), 2.0 * a * (a - 1.0 - (a + 1.0) * c), a * (a + 1.0 - (a - 1.0) * c - s)],
                [a + 1.0 + (a - 1.0) * c + s, -2.0 * (a - 1.0 + (a + 1.0) * c), a + 1.0 + (a - 1.0) * c - s],
            )
        } else {
            ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
        };
        let power = |k: [f64; 3]| (k[0] + k[1] * w.cos() + k[2] * (2.0 * w).cos()).powi(2) + (k[1] * w.sin() + k[2] * (2.0 * w).sin()).powi(2);
        10.0 * (power(top) / power(bottom)).log10()
    }

    #[test]
    fn arena_presets_match_gg() {
        let list = presets_for("arena9");
        for (name, curve) in &list {
            assert!(curve.hz.windows(2).all(|w| w[0] < w[1]), "{name}: {:?}", curve.hz);
        }
        for (name, points) in GG_PRESETS {
            let curve = &list.iter().find(|(n, _)| *n == name).unwrap().1;
            let used: Vec<(f64, f64)> = (0..10).filter(|i| curve.gains[*i] != 0.0).map(|i| (curve.hz[i], curve.gains[i])).collect();
            assert_eq!(used, points, "{name}");
        }
        let shelves = [("clearvocals", 200.0, -2.0), ("dialogs", 120.0, -3.0)];
        for (name, hz, gain) in shelves {
            let points = GG_SHELVES.iter().find(|(n, _)| *n == name).unwrap().1;
            for i in 0..=100 {
                let f = 30.0 * 533f64.powf(i as f64 / 100.0);
                let ours: f64 = points[..2].iter().map(|(h, g, q)| db(f, *h, *g, *q, false)).sum();
                assert!((ours - db(f, hz, gain, GG_Q, true)).abs() < 0.2, "{name} at {f:.0} Hz");
            }
        }
    }

    #[test]
    fn the_song_is_not_turned_down() {
        for (name, curve) in presets_for("arena9") {
            assert_eq!(preamp(ARENA, &curve.gains), 0.0, "{name}");
        }
        assert_eq!(preamp("eq_arctis", &[7.2, 0.0, -3.0]), -7.2);
    }
}
