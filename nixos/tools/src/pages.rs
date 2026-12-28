use std::{
    collections::HashMap,
    io::{self, Read},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use regex::Regex;
use url::Url;

use crate::facts;

const UA: &str = "searxng-engines/0.1 (self-hosted SearXNG)";
const KEEP: Duration = Duration::from_secs(600);
const KEPT: usize = 200;
const AT_ONCE: usize = 24;
const MAX_PAGE: u64 = 1 << 20;
const MAX_TEXT: usize = 150_000;
// These need a login or a browser to show any text.
const CLOSED: [&str; 14] = [
    "youtube.com", "youtu.be", "reddit.com", "facebook.com", "instagram.com", "tiktok.com", "x.com", "twitter.com",
    "linkedin.com", "pinterest.com", "quora.com", "prezi.com", "scribd.com", "threads.net",
];

struct Slot {
    at: Instant,
    done: bool,
    text: Option<Arc<str>>,
}

type Slots = (Mutex<HashMap<String, Slot>>, Condvar);

fn slots() -> &'static Slots {
    static SLOTS: OnceLock<Slots> = OnceLock::new();
    SLOTS.get_or_init(Default::default)
}

fn allowed(url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    let host = url.host_str()?;
    let closed = CLOSED.iter().any(|c| host == *c || host.strip_suffix(c).is_some_and(|rest| rest.ends_with('.')));
    let file = url.path().rsplit('.').next().is_some_and(|end| {
        ["pdf", "zip", "gz", "jpg", "jpeg", "png", "gif", "mp4", "mp3", "exe", "iso", "doc", "docx"].contains(&end.to_lowercase().as_str())
    });
    (["http", "https"].contains(&url.scheme()) && url.port().is_none() && url.username().is_empty() && !closed && !file)
        .then_some(url)
}

// A result can point anywhere, so nothing on this machine or the home network may be opened.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 168)
                || (a == 192 && b == 0 && (c == 0 || c == 2))
                || (a == 198 && (b == 18 || b == 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            (0x2000..0x4000).contains(&s[0]) && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] == 0 || s[1] == 0xdb8))
        }
    }
}

fn resolve(address: &str) -> io::Result<Vec<SocketAddr>> {
    let found: Vec<SocketAddr> =
        address.to_socket_addrs()?.filter(|a| public(a.ip()) && [80, 443].contains(&a.port())).collect();
    if found.is_empty() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "not a public address"));
    }
    Ok(found)
}

fn fetch(url: &Url) -> Option<Arc<str>> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    if url.host_str()?.ends_with("wikipedia.org") && !facts::may_ask() {
        return None;
    }
    let agent = AGENT.get_or_init(|| {
        ureq::AgentBuilder::new().timeout(Duration::from_millis(2500)).redirects(4).user_agent(UA).resolver(resolve).build()
    });
    let response = agent.request_url("GET", url).set("Accept", "text/html").set("Accept-Language", "en").call().ok()?;
    if response.status() != 200 || !response.content_type().ends_with("html") {
        return None;
    }
    let mut raw = Vec::new();
    let read = response.into_reader().take(MAX_PAGE).read_to_end(&mut raw);
    if read.is_err() && raw.is_empty() {
        return None;
    }
    let text = plain(&String::from_utf8_lossy(&raw));
    (text.len() > 200).then(|| text.into())
}

pub fn open<'a>(urls: impl Iterator<Item = &'a str>) {
    let mut map = slots().0.lock().unwrap();
    map.retain(|_, slot| slot.at.elapsed() < KEEP);
    if map.len() > KEPT {
        map.retain(|_, slot| !slot.done);
    }
    for raw in urls {
        let busy = map.values().filter(|slot| !slot.done).count();
        let Some(url) = allowed(raw).filter(|_| busy < AT_ONCE && !map.contains_key(raw)) else { continue };
        map.insert(raw.to_string(), Slot { at: Instant::now(), done: false, text: None });
        let key = raw.to_string();
        thread::spawn(move || {
            let text = std::panic::catch_unwind(|| fetch(&url)).unwrap_or(None);
            let (map, ready) = slots();
            if let Some(slot) = map.lock().unwrap().get_mut(&key) {
                (slot.done, slot.text) = (true, text);
            }
            ready.notify_all();
        });
    }
}

// The pages that are open by then. One in four may be slow without anyone waiting for it.
pub fn read(urls: &[&str], wait: Duration) -> HashMap<String, Arc<str>> {
    let (map, ready) = slots();
    let waiting = |map: &mut HashMap<String, Slot>| {
        urls.iter().filter(|u| map.get(**u).is_some_and(|slot| !slot.done)).count() * 4 > urls.len()
    };
    let (map, _) = ready.wait_timeout_while(map.lock().unwrap(), wait, waiting).unwrap();
    urls.iter().filter_map(|u| Some((u.to_string(), map.get(*u)?.text.clone()?))).collect()
}

pub fn plain(html: &str) -> String {
    const DROPPED: [&str; 13] = [
        "script", "style", "noscript", "svg", "template", "nav", "footer", "aside", "button", "select", "iframe",
        "head", "textarea",
    ];
    const INLINE: [&str; 22] = [
        "a", "abbr", "b", "bdi", "cite", "code", "em", "font", "i", "kbd", "mark", "q", "s", "samp", "small", "span",
        "strong", "sub", "sup", "time", "u", "wbr",
    ];
    static NOTE: OnceLock<Regex> = OnceLock::new();
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 4);
    let mut at = 0;
    while let Some(open) = html[at..].find('<').map(|i| at + i) {
        out.push_str(&html[at..open].replace(['\n', '\r', '\t'], " "));
        let rest = &lower[open + 1..];
        if rest.starts_with("!--") {
            at = rest.find("-->").map_or(html.len(), |i| open + 1 + i + 3);
            continue;
        }
        let closing = rest.starts_with('/');
        let name: &str = rest[usize::from(closing)..].split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
        if name.is_empty() {
            out.push('<');
            at = open + 1;
            continue;
        }
        let end = rest.find('>').map_or(html.len(), |i| open + 1 + i + 1);
        at = end;
        if !closing && DROPPED.contains(&name) {
            let close = format!("</{name}");
            if let Some(i) = lower[end..].find(&close) {
                at = lower[end + i..].find('>').map_or(html.len(), |j| end + i + j + 1);
            }
        }
        if !INLINE.contains(&name) {
            out.push('\n');
        }
    }
    out.push_str(&html[at..]);
    let note = NOTE.get_or_init(|| Regex::new(r"\[(?:\d+|[a-z]|note \d+|citation needed)\]").unwrap());
    let text = html_escape::decode_html_entities(&out).into_owned();
    let mut lines = String::new();
    for line in note.replace_all(&text, "").lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.split(' ').count() > 1 && lines.len() + line.len() < MAX_TEXT {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_network_stays_closed() {
        for ip in [
            "127.0.0.1", "10.1.2.3", "192.168.50.2", "172.17.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "224.0.0.1",
            "::1", "fe80::1", "fd00::1", "::ffff:127.0.0.1", "::ffff:192.168.1.1", "64:ff9b::7f00:1", "2002:7f00:1::",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "2606:4700::1111"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
        for name in ["localhost:80", "127.0.0.1:443", "[::1]:443", "1.1.1.1:22", "2130706433:80"] {
            assert!(resolve(name).is_err(), "{name}");
        }
    }

    #[test]
    fn only_plain_web_pages() {
        for url in [
            "file:///etc/passwd", "ftp://a.com/x", "http://a.com:8888/", "https://me@a.com/", "https://www.youtube.com/watch?v=1",
            "https://x.com/a", "https://a.com/paper.PDF", "javascript:alert(1)", "",
        ] {
            assert!(allowed(url).is_none(), "{url}");
        }
        for url in ["https://www.netflix.com/title", "http://example.com/a?b=c"] {
            assert!(allowed(url).is_some(), "{url}");
        }
    }

    #[test]
    fn reads_the_text() {
        let html = "<html><head><title>No title</title></head><body><nav>Home page</nav><h2>When was it &amp; why?</h2>\
            <script>var a = '<p>not this</p>';</script><p>It was <b>Alexander</b>\n Bain<sup>[1]</sup> in 1843.</p><!-- not <p>that --></body>";
        assert_eq!(plain(html), "When was it & why?\nIt was Alexander Bain in 1843.\n");
        for odd in ["", "<", "<p", "a < b and c", "<script>open", "</", "<é>é", "<!-- open"] {
            plain(odd);
        }
        assert_eq!(plain("one < two"), "one < two\n");
    }
}
