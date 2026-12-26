use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::Read,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use regex::Regex;
use serde_json::Value;

const UA: &str = "searxng-engines/0.1 (self-hosted SearXNG)";
const WIKIPEDIA: &str = "https://en.wikipedia.org/w/api.php";
const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";
const MAX_BODY: u64 = 8 << 20;
const KEEP: Duration = Duration::from_secs(24 * 3600);
const KEPT: usize = 256;
// https://www.mediawiki.org/wiki/Wikimedia_APIs/Rate_limits: 10 requests a minute without contact details.
const PER_MINUTE: usize = 9;
const PASSAGE: usize = 320;
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Date,
    Age,
    Number,
    Name,
    Meaning,
}

#[derive(Debug)]
pub struct Ask {
    pub kind: Kind,
    pub entity: String,
    props: &'static [&'static str],
}

#[derive(Clone, Debug)]
pub struct Fact {
    pub answer: String,
    pub url: String,
    pub proof: Vec<String>,
    pub sure: bool,
    // The title is the searched name itself, so "rust" can be both the language and the game.
    pub exact: bool,
}

pub struct Page {
    pub title: String,
    pub url: String,
    pub passage: String,
}

#[derive(Default)]
pub struct Lookup {
    pub pages: Vec<Page>,
    pub facts: Vec<Fact>,
}

type Pattern = (&'static str, Kind, &'static [&'static str]);

// The property numbers are Wikidata's: P577 is publication date, P57 director, P2044 elevation and so on.
const PATTERNS: &[Pattern] = &[
    (r"^(?:when|what (?:year|date|day)) (?:did|does|do|will|was|were|is|are) (?P<e>.+?)(?: first| originally| officially| finally| initially)* (?:come out|came out|coming out|be released|get released|released?|launch(?:ed)?|premiered?|debut(?:ed)?|publish(?:ed)?|air(?:ed)?)(?: (?:in|at) .+)?$", Kind::Date, &["P577", "P580", "P571"]),
    (r"^(?:what (?:is|was) )?(?:the )?(?:original |first |initial )?(?:release|launch|premiere|publication) (?:date|year) (?:of|for) (?P<e>.+)$", Kind::Date, &["P577", "P580", "P571"]),
    (r"^(?P<e>.+?)(?: original| first| initial)? (?:release|launch|premiere|publication) (?:date|year)$", Kind::Date, &["P577", "P580", "P571"]),
    (r"^(?:when|what (?:year|date|day)) (?:was|were|is) (?P<e>.+?) born$", Kind::Date, &["P569"]),
    (r"^(?P<e>.+?) (?:birthday|birth ?date|date of birth)$", Kind::Date, &["P569"]),
    (r"^(?:when|what year) did (?P<e>.+?) (?:die|pass away)$", Kind::Date, &["P570"]),
    (r"^(?:when|what year) did (?P<e>.+?) (?:start|begin)$", Kind::Date, &["P580", "P571", "P577"]),
    (r"^(?:when|what year) did (?P<e>.+?) (?:end|finish|stop)$", Kind::Date, &["P582", "P576"]),
    (r"^(?:when|what year) (?:was|were) (?P<e>.+?)(?: first| originally)? (?:founded|created|established|built|formed|started|invented|discovered|made|written|opened)$", Kind::Date, &["P571", "P575", "P577", "P1619"]),
    (r"^(?:when|what year) (?:was|were|is|did) (?P<e>.+?)(?: happen| take place| occur)?$", Kind::Date, &["P585", "P580"]),
    (r"^how old (?:is|are|was) (?P<e>.+)$", Kind::Age, &["P569", "P571"]),
    (r"^who (?:directed|is the director of|was the director of) (?P<e>.+)$", Kind::Name, &["P57"]),
    (r"^who (?:wrote|is the author of|was the author of|authored) (?P<e>.+)$", Kind::Name, &["P50", "P58", "P676", "P170"]),
    (r"^who (?:founded|started|is the founder of|was the founder of) (?P<e>.+)$", Kind::Name, &["P112", "P170"]),
    (r"^who (?:invented|discovered) (?P<e>.+)$", Kind::Name, &["P61", "P170"]),
    (r"^who (?:created|made|makes|developed|designed|built) (?P<e>.+)$", Kind::Name, &["P178", "P170", "P287", "P176", "P61", "P84", "P50"]),
    (r"^who (?:composed|scored) (?P<e>.+)$", Kind::Name, &["P86"]),
    (r"^who produced (?P<e>.+)$", Kind::Name, &["P162"]),
    (r"^who published (?P<e>.+)$", Kind::Name, &["P123"]),
    (r"^who (?:sang|sings|performed|performs) (?P<e>.+)$", Kind::Name, &["P175"]),
    (r"^who owns (?P<e>.+)$", Kind::Name, &["P127", "P749"]),
    (r"^who (?:stars|starred|acted|is|was) in (?P<e>.+)$", Kind::Name, &["P161"]),
    (r"^(?:who (?:is|was) )?(?:the )?(?:current )?ceo of (?P<e>.+)$", Kind::Name, &["P169"]),
    (r"^(?:who (?:is|was) )?(?:the )?(?:current )?president of (?P<e>.+)$", Kind::Name, &["P35"]),
    (r"^(?:who (?:is|was) )?(?:the )?(?:current )?(?:prime minister|mayor|governor) of (?P<e>.+)$", Kind::Name, &["P6"]),
    (r"^who (?:is|was) (?P<e>.+?) married to$", Kind::Name, &["P26"]),
    (r"^(?:what (?:is|was) )?(?:the )?capital(?: city)? of (?P<e>.+)$", Kind::Name, &["P36"]),
    (r"^(?:what (?:is|was) )?(?:the )?currency (?:of|in) (?P<e>.+)$", Kind::Name, &["P38"]),
    (r"^where (?:was|is) (?P<e>.+?) born$", Kind::Name, &["P19"]),
    (r"^where did (?P<e>.+?) die$", Kind::Name, &["P20"]),
    (r"^where (?:is|are) (?P<e>.+?) (?:headquartered|based)$", Kind::Name, &["P159"]),
    (r"^(?:how (?:tall|high) (?:is|are|was)|what is the (?:height|elevation) of) (?P<e>.+)$", Kind::Number, &["P2048", "P2044"]),
    (r"^(?:how long (?:is|was)|what is the length of) (?P<e>.+)$", Kind::Number, &["P2043", "P2047"]),
    (r"^how deep (?:is|was) (?P<e>.+)$", Kind::Number, &["P4511"]),
    (r"^(?:how (?:big|large) is|what is the area of) (?P<e>.+)$", Kind::Number, &["P2046"]),
    (r"^how heavy (?:is|was) (?P<e>.+)$", Kind::Number, &["P2067"]),
    (r"^how much (?:does|did) (?P<e>.+?) weigh$", Kind::Number, &["P2067"]),
    (r"^(?:what is the )?population of (?P<e>.+)$", Kind::Number, &["P1082"]),
    (r"^how many people (?:live|are) in (?P<e>.+)$", Kind::Number, &["P1082"]),
    (r"^(?P<e>.+?) population$", Kind::Number, &["P1082"]),
    (r"^how many episodes (?:are (?:there )?in|does|of|in) (?P<e>.+?)(?: have)?$", Kind::Number, &["P1113"]),
    (r"^how many seasons (?:are (?:there )?in|does|of|in) (?P<e>.+?)(?: have)?$", Kind::Number, &["P2437"]),
    (r"^(?:what is )?(?:the )?(?:latest|newest|current)(?: stable)? version of (?P<e>.+)$", Kind::Name, &["P348"]),
    (r"^(?:latest|newest|current) (?P<e>.+?) version$", Kind::Name, &["P348"]),
    (r"^(?P<e>.+?) (?:latest|newest|current) version$", Kind::Name, &["P348"]),
    (r"^(?:what|who|where) (?:is|are|was|were) (?P<e>.+)$", Kind::Meaning, &[]),
    (r"^(?:define|definition of|meaning of) (?P<e>.+)$", Kind::Meaning, &[]),
    (r"^(?P<e>.+?) (?:meaning|definition)$", Kind::Meaning, &[]),
];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

pub fn ask(q: &str) -> Option<Ask> {
    static ALL: OnceLock<Vec<Regex>> = OnceLock::new();
    let all = ALL.get_or_init(|| PATTERNS.iter().map(|(p, _, _)| re(p)).collect());
    let q = q.to_lowercase().replace('’', "'");
    let q = q.trim().trim_end_matches(['?', '!', '.', ' ']);
    let q = ["what", "who", "when", "where", "how"]
        .iter()
        .find_map(|w| q.strip_prefix(w)?.strip_prefix("'s ").map(|rest| format!("{w} is {rest}")))
        .unwrap_or_else(|| q.to_string());
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    all.iter().zip(PATTERNS).find_map(|(pattern, (_, kind, props))| {
        let entity = pattern.captures(&q)?.name("e")?.as_str();
        let entity = ["the ", "a ", "an "].iter().find_map(|a| entity.strip_prefix(a)).unwrap_or(entity);
        (!entity.is_empty()).then(|| Ask { kind: *kind, entity: entity.to_string(), props })
    })
}

// What sort of value a question wants, also for questions that have no pattern above.
pub struct Want {
    pub kind: Kind,
    count: Option<Regex>,
    price: bool,
    first: bool,
}

pub fn wants(q: &str) -> Option<Want> {
    let q = q.trim().to_lowercase();
    let thing = q.strip_prefix("how many ").and_then(|r| r.split_whitespace().next()).map(regex::escape);
    let count = thing.and_then(|t| Regex::new(&format!(r"(?i)\b(\d[\d,]*)\s+(?:[a-z]+\s+){{0,2}}{t}")).ok());
    let price = q.starts_with("how much ") && !q.contains(" weigh");
    let first = ["first", "original", "release", "come out", "came out"].iter().any(|w| q.contains(w));
    asked_kind(&q).map(|kind| Want { kind, count, price, first })
}

fn asked_kind(q: &str) -> Option<Kind> {
    if let Some(ask) = ask(q) {
        return Some(ask.kind);
    }
    if ["when ", "what year ", "what date ", "what day "].iter().any(|w| q.starts_with(w)) {
        return Some(Kind::Date);
    }
    ["how many ", "how much ", "how tall ", "how high ", "how long ", "how far ", "how fast ", "how deep ", "how heavy ", "how hot ", "how cold "]
        .iter()
        .any(|w| q.starts_with(w))
        .then_some(Kind::Number)
}

struct Budget {
    sent: VecDeque<Instant>,
    closed_until: Option<Instant>,
}

impl Budget {
    fn take(&mut self, now: Instant) -> bool {
        while self.sent.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60)) {
            self.sent.pop_front();
        }
        if self.sent.len() >= PER_MINUTE || self.closed_until.is_some_and(|until| now < until) {
            return false;
        }
        self.sent.push_back(now);
        true
    }
}

fn get(url: &str, params: &[(&str, &str)]) -> Option<Value> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    static BUDGET: Mutex<Budget> = Mutex::new(Budget { sent: VecDeque::new(), closed_until: None });
    if !BUDGET.lock().unwrap().take(Instant::now()) {
        return None;
    }
    let agent =
        AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout(Duration::from_millis(1500)).user_agent(UA).build());
    let mut request = agent.get(url).query("format", "json").query("formatversion", "2");
    for (key, value) in params {
        request = request.query(key, value);
    }
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let wait = response.header("retry-after").and_then(|s| s.parse().ok()).unwrap_or(60).clamp(5, 3600);
            BUDGET.lock().unwrap().closed_until = Some(Instant::now() + Duration::from_secs(wait));
            eprintln!("facts: status {code}, waiting {wait} s");
            return None;
        }
        Err(e) => {
            eprintln!("facts: {}", e.kind());
            return None;
        }
    };
    let mut raw = Vec::new();
    response.into_reader().take(MAX_BODY).read_to_end(&mut raw).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn plain(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "ii" => "2",
            "iii" => "3",
            "iv" => "4",
            "vi" => "6",
            "vii" => "7",
            "viii" => "8",
            other => other,
        })
        .map(str::to_string)
        .collect()
}

fn named(title: &str, entity: &str) -> bool {
    let title = plain(title);
    let joined = title.concat();
    let entity = plain(entity);
    !entity.is_empty() && entity.iter().all(|w| title.contains(w) || (w.len() >= 4 && joined.contains(w.as_str())))
}

fn same(title: &str, entity: &str) -> bool {
    let bare = title.split(" (").next().unwrap_or(title);
    plain(bare) == plain(entity)
}

pub fn article(title: &str) -> String {
    let mut url = String::from("https://en.wikipedia.org/wiki/");
    for b in title.replace(' ', "_").bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'~' | b':' | b'(' | b')' | b',' | b'!' | b'*' | b'/' => {
                url.push(b as char)
            }
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

pub fn sentences(text: &str) -> Vec<&str> {
    const SHORT: [&str; 14] = ["mr", "mrs", "dr", "st", "vs", "no", "inc", "jr", "sr", "co", "ltd", "approx", "e.g", "i.e"];
    let mut out = Vec::new();
    let mut from = 0;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let glued = text[..at].ends_with(char::is_lowercase) && {
            let mut after = text[end..].chars();
            after.next().is_some_and(char::is_uppercase) && after.next().is_some_and(|c| c.is_lowercase() || c == ' ')
        };
        if !matches!(c, '.' | '!' | '?' | '…') || !(glued || text[end..].starts_with(char::is_whitespace)) {
            continue;
        }
        let next = text[end..].trim_start().chars().next();
        let last = text[from..at].rsplit(char::is_whitespace).next().unwrap_or("").to_lowercase();
        let initial = last.chars().count() == 1 && last.chars().all(char::is_alphabetic);
        if c == '.' && (initial || SHORT.contains(&last.trim_start_matches('(')) || next.is_some_and(char::is_lowercase)) {
            continue;
        }
        out.push(text[from..end].trim());
        from = end;
    }
    out.push(text[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

pub fn passage(text: &str, score: impl Fn(&str) -> f64) -> String {
    let mut best = (0.0, String::new());
    let mut seen = 0;
    for line in text.lines().filter(|l| !l.starts_with("==")) {
        let parts = sentences(line);
        for i in 0..parts.len() {
            seen += 1;
            let pair = parts.get(i + 1).map(|next| format!("{} {next}", parts[i]));
            for (candidate, extra) in [(Some(parts[i].to_string()), 0.0), (pair, 0.02)] {
                let Some(candidate) = candidate.filter(|c| c.chars().count() <= PASSAGE) else { continue };
                let value = score(&candidate) - extra - 0.0002 * seen as f64;
                if value > best.0 {
                    best = (value, candidate);
                }
            }
        }
    }
    best.1
}

#[derive(Clone, Debug)]
struct Claim {
    value: Value,
    preferred: bool,
    ended: bool,
    place: Option<String>,
    asof: Option<String>,
}

fn claims(data: &Value, prop: &str) -> Vec<Claim> {
    let qualifier = |c: &Value, p: &str| c["qualifiers"][p][0]["datavalue"]["value"].clone();
    data[prop]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["rank"] != "deprecated" && c["mainsnak"]["snaktype"] == "value")
        .map(|c| Claim {
            value: c["mainsnak"]["datavalue"]["value"].clone(),
            preferred: c["rank"] == "preferred",
            ended: !c["qualifiers"]["P582"].is_null(),
            place: qualifier(c, "P291")["id"].as_str().map(str::to_string),
            asof: qualifier(c, "P585")["time"].as_str().map(str::to_string),
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
struct Day {
    year: i32,
    month: u32,
    day: u32,
}

impl Day {
    fn parse(value: &Value) -> Option<Day> {
        let precision = value["precision"].as_u64()?;
        let time = value["time"].as_str()?;
        let sign = if time.starts_with('-') { -1 } else { 1 };
        let mut parts = time.get(1..)?.split('T').next()?.split('-');
        let year = sign * parts.next()?.parse::<i32>().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        (precision >= 9 && month <= 12 && day <= 31).then_some(Day {
            year,
            month: if precision >= 10 { month } else { 0 },
            day: if precision >= 11 { day } else { 0 },
        })
    }

    fn show(&self) -> String {
        let year = if self.year < 0 { format!("{} BC", -self.year) } else { self.year.to_string() };
        match (self.month, self.day) {
            (0, _) => year,
            (m, 0) => format!("{} {year}", MONTHS[m as usize - 1]),
            (m, d) => format!("{} {d}, {year}", MONTHS[m as usize - 1]),
        }
    }

    fn spellings(&self) -> Vec<String> {
        if self.month == 0 || self.day == 0 {
            return vec![self.show()];
        }
        let month = MONTHS[self.month as usize - 1];
        let (d, y) = (self.day, self.year);
        vec![
            format!("{month} {d}, {y}"),
            format!("{} {d}, {y}", &month[..3]),
            format!("{d} {month} {y}"),
            format!("{d} {} {y}", &month[..3]),
            format!("{y}-{:02}-{d:02}", self.month),
        ]
    }

    fn today() -> Day {
        let mut out = unsafe { std::mem::zeroed::<libc::tm>() };
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            libc::localtime_r(&now, &mut out);
        }
        Day { year: out.tm_year + 1900, month: out.tm_mon as u32 + 1, day: out.tm_mday as u32 }
    }

    fn years_to(&self, end: Day) -> i32 {
        end.year - self.year - i32::from((end.month, end.day) < (self.month, self.day))
    }
}

pub fn grouped(n: f64) -> String {
    let text = format!("{:.2}", n.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    let sign = if n < 0.0 { "-" } else { "" };
    if part.is_empty() { format!("{sign}{out}") } else { format!("{sign}{out}.{part}") }
}

fn amount(n: f64, unit: &str) -> (String, Vec<String>) {
    let feet = |metres: f64| {
        let inches = (metres / 0.0254).round() as i64;
        if metres < 3.0 { format!("{} ft {} in", inches / 12, inches % 12) } else { format!("{} ft", grouped((metres / 0.3048).round())) }
    };
    let (name, other) = match unit {
        "metre" => ("m", Some(feet(n))),
        "centimetre" => ("cm", Some(feet(n / 100.0))),
        "kilometre" => ("km", Some(format!("{} miles", grouped((n / 1.609344).round())))),
        "square kilometre" => ("km²", Some(format!("{} sq mi", grouped((n / 2.589988).round())))),
        "kilogram" => ("kg", Some(format!("{} lb", grouped((n / 0.45359237).round())))),
        "foot" => ("ft", Some(format!("{} m", grouped(n * 0.3048)))),
        "minute" => ("minutes", (n >= 60.0).then(|| format!("{} h {} min", n as i64 / 60, n as i64 % 60))),
        other => (other, None),
    };
    let shown = format!("{} {name}", grouped(n)).trim_end().to_string();
    let mut proof = vec![grouped(n), grouped(n.trunc())];
    proof.extend(other.as_ref().and_then(|o| o.split(' ').next()).filter(|o| o.len() > 1).map(str::to_string));
    proof.retain(|p| p.len() > 1);
    (other.map(|o| format!("{shown} ({o})")).unwrap_or(shown), proof)
}

// Names stay the same, so each one is asked for once.
fn labels(ids: HashSet<String>) -> HashMap<String, String> {
    static NAMES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let units = [
        ("Q11573", "metre"), ("Q174728", "centimetre"), ("Q828224", "kilometre"), ("Q712226", "square kilometre"),
        ("Q11570", "kilogram"), ("Q3710", "foot"), ("Q7727", "minute"),
    ];
    let mut names = NAMES.lock().unwrap().clone();
    names.extend(units.map(|(id, name)| (id.to_string(), name.to_string())));
    let missing: Vec<String> = ids.iter().filter(|id| !names.contains_key(*id)).take(50).cloned().collect();
    if !missing.is_empty() {
        let list = missing.join("|");
        let data = get(WIKIDATA, &[("action", "wbgetentities"), ("props", "labels"), ("languages", "en|mul"), ("ids", &list)]);
        let found = data.iter().flat_map(|d| d["entities"].as_object().into_iter().flatten()).filter_map(|(id, e)| {
            let label = e["labels"]["en"]["value"].as_str().or(e["labels"]["mul"]["value"].as_str())?;
            Some((id.clone(), label.to_string()))
        });
        names.extend(found);
        let mut kept = NAMES.lock().unwrap();
        if names.len() > 5000 {
            kept.clear();
        } else {
            kept.clone_from(&names);
        }
    }
    names.into_iter().filter(|(id, _)| ids.contains(id)).collect()
}

fn dates(prop: &str, claims: &[Claim], names: &HashMap<String, String>) -> Option<(String, Vec<String>)> {
    let mut all: Vec<(Day, Option<&String>)> = claims
        .iter()
        .filter_map(|c| Some((Day::parse(&c.value)?, c.place.as_ref().and_then(|p| names.get(p)))))
        .collect();
    let exact: HashSet<i32> = all.iter().filter(|(d, _)| d.day > 0).map(|(d, _)| d.year).collect();
    all.retain(|(d, _)| d.day > 0 || !exact.contains(&d.year));
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    all.dedup_by(|b, a| a.0 == b.0);
    let mut places = HashSet::new();
    all.retain(|(_, place)| places.insert(*place));
    all.truncate(if prop == "P577" { 3 } else { 1 });
    let shown: Vec<String> = all
        .iter()
        .map(|(d, place)| match place {
            Some(place) => format!("{} in {place}", d.show()),
            None => d.show(),
        })
        .collect();
    (!all.is_empty()).then(|| (shown.join(", "), all.iter().flat_map(|(d, _)| d.spellings()).collect()))
}

fn fact(ask: &Ask, prop: &str, mut found: Vec<Claim>, names: &HashMap<String, String>) -> Option<(String, Vec<String>)> {
    if prop != "P577" && found.iter().any(|c| c.preferred) {
        found.retain(|c| c.preferred);
    }
    if found.iter().any(|c| !c.ended) {
        found.retain(|c| !c.ended);
    }
    match ask.kind {
        Kind::Date => dates(prop, &found, names),
        Kind::Age => {
            let born = Day::parse(&found.first()?.value)?;
            let age = born.years_to(Day::today());
            let verb = if prop == "P569" { "born" } else { "since" };
            Some((format!("{age} years, {verb} {}", born.show()), born.spellings()))
        }
        Kind::Number => {
            found.sort_by(|a, b| b.asof.cmp(&a.asof));
            let claim = found.first()?;
            let n: f64 = claim.value["amount"].as_str()?.parse().ok()?;
            let unit = claim.value["unit"].as_str()?.rsplit('/').next()?;
            let unit = if unit == "1" { "" } else { names.get(unit)?.as_str() };
            let (shown, proof) = amount(n, unit);
            let year = claim.asof.as_ref().filter(|_| prop == "P1082").and_then(|t| t.get(1..5));
            Some((year.map(|y| format!("{shown} ({y})")).unwrap_or(shown), proof))
        }
        Kind::Name => {
            let mut list: Vec<String> = found
                .iter()
                .filter_map(|c| match &c.value {
                    Value::String(s) => Some(s.clone()),
                    v => names.get(v["id"].as_str()?).cloned(),
                })
                .collect();
            let mut seen = HashSet::new();
            list.retain(|n| seen.insert(n.clone()));
            list.truncate(4);
            (!list.is_empty()).then(|| (list.join(", "), list))
        }
        Kind::Meaning => None,
    }
}

fn ids(claims: &[Claim]) -> impl Iterator<Item = String> + '_ {
    claims.iter().flat_map(|c| {
        let unit = c.value["unit"].as_str().and_then(|u| u.rsplit('/').next()).filter(|u| u.starts_with('Q'));
        [c.value["id"].as_str().map(str::to_string), unit.map(str::to_string), c.place.clone()].into_iter().flatten()
    })
}

// Title, page, whether the title has the searched words, whether it is exactly them.
type Hit<'a> = (&'a str, &'a Value, bool, bool);

fn fetch(ask: &Ask, score: &impl Fn(&str) -> f64) -> Option<Lookup> {
    let data = get(
        WIKIPEDIA,
        &[
            ("action", "query"), ("list", "search"), ("srsearch", &ask.entity), ("srlimit", "8"), ("srprop", "redirecttitle"),
            ("generator", "search"), ("gsrsearch", &ask.entity), ("gsrlimit", "8"), ("prop", "pageprops|extracts"),
            ("ppprop", "wikibase_item|disambiguation"), ("exintro", "1"), ("explaintext", "1"), ("exlimit", "8"),
        ],
    )?;
    let pages: HashMap<&str, &Value> =
        data["query"]["pages"].as_array()?.iter().filter_map(|p| Some((p["title"].as_str()?, p))).collect();
    let mut hits: Vec<Hit> = data["query"]["search"]
        .as_array()?
        .iter()
        .filter_map(|h| {
            let (title, other) = (h["title"].as_str()?, h["redirecttitle"].as_str().unwrap_or(""));
            let page = *pages.get(title)?;
            let is = |check: fn(&str, &str) -> bool| check(title, &ask.entity) || check(other, &ask.entity);
            page["pageprops"]["disambiguation"].is_null().then(|| (title, page, is(named), is(same)))
        })
        .collect();
    if hits.iter().any(|(_, _, named, _)| *named) {
        hits.retain(|(_, _, named, _)| *named);
    }
    hits.sort_by_key(|(_, _, _, same)| !same);
    hits.truncate(5);
    let meaning = ask.kind == Kind::Meaning;

    let opening = |page: &Value| Some(sentences(page["extract"].as_str()?.lines().next()?).first()?.to_string());
    let mut out = Lookup::default();
    for (title, page, _, _) in &hits {
        let text = page["extract"].as_str().unwrap_or("");
        let shown = if meaning { opening(page).unwrap_or_default() } else { passage(text, score) };
        if !shown.is_empty() {
            out.pages.push(Page { title: format!("{title} - Wikipedia"), url: article(title), passage: shown });
        }
    }
    if meaning {
        out.facts.extend(hits.iter().filter(|(_, _, _, same)| *same).filter_map(|(title, page, _, _)| {
            let answer = opening(page)?;
            Some(Fact { proof: vec![answer.clone()], answer, url: article(title), sure: true, exact: false })
        }));
        return Some(out);
    }

    let item = |page: &Value| page["pageprops"]["wikibase_item"].as_str().map(str::to_string);
    let list = hits.iter().filter_map(|(_, page, _, _)| item(page)).collect::<Vec<_>>().join("|");
    if list.is_empty() {
        return Some(out);
    }
    let Some(data) = get(WIKIDATA, &[("action", "wbgetentities"), ("props", "claims"), ("ids", &list)]) else {
        return Some(out);
    };
    let found: Vec<(&Hit, &str, Vec<Claim>)> = hits
        .iter()
        .filter_map(|hit| {
            let all = &data["entities"][item(hit.1)?]["claims"];
            ask.props.iter().map(|prop| (hit, *prop, claims(all, prop))).find(|(_, _, c)| !c.is_empty())
        })
        .collect();
    let names = labels(found.iter().flat_map(|(_, _, c)| ids(c)).collect());
    for ((title, _, named, same), prop, found) in found {
        if let Some((answer, proof)) = fact(ask, prop, found, &names) {
            let answer = format!("{answer} ({title})");
            out.facts.push(Fact { answer, url: article(title), proof, sure: *named, exact: *same });
        }
    }
    Some(out)
}

type Cache = Mutex<HashMap<String, (Instant, Arc<Lookup>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

pub fn known(q: &str) -> Option<Arc<Lookup>> {
    let cache = cache().lock().unwrap();
    cache.get(q).filter(|(at, _)| at.elapsed() < KEEP).map(|(_, found)| Arc::clone(found))
}

pub fn lookup(q: &str, score: impl Fn(&str) -> f64) -> Option<Arc<Lookup>> {
    if let Some(found) = known(q) {
        return Some(found);
    }
    let found = Arc::new(fetch(&ask(q)?, &score)?);
    let mut cache = cache().lock().unwrap();
    cache.retain(|_, (at, _)| at.elapsed() < KEEP);
    if cache.len() >= KEPT {
        cache.clear();
    }
    cache.insert(q.to_string(), (Instant::now(), Arc::clone(&found)));
    Some(found)
}

pub struct Source<'a> {
    pub host: String,
    pub url: &'a str,
    pub text: &'a str,
    pub low: bool,
}

fn values(want: &Want, text: &str) -> Vec<String> {
    if !matches!(want.kind, Kind::Date | Kind::Number) {
        return Vec::new();
    }
    static DATE: OnceLock<Regex> = OnceLock::new();
    static NUMBER: OnceLock<Regex> = OnceLock::new();
    let text = posted().replace(text, "");
    if want.kind == Kind::Date {
        let date = DATE.get_or_init(|| {
            re(r"(?i)\b(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.? (\d{1,2})(?:st|nd|rd|th)?,? (\d{4})\b|\b(\d{1,2}) (jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?,? (\d{4})\b")
        });
        return date
            .captures_iter(&text)
            .map(|c| {
                let part = |a: usize, b: usize| c.get(a).or(c.get(b)).map_or("", |m| m.as_str()).to_lowercase();
                format!("{} {} {}", part(1, 5), part(2, 4).trim_start_matches('0'), part(3, 6))
            })
            .collect();
    }
    if want.price {
        static PRICE: OnceLock<Regex> = OnceLock::new();
        let price = PRICE.get_or_init(|| re(r"[$€£]\s?\d[\d,]*(?:\.\d+)?"));
        return price.find_iter(&text).map(|m| m.as_str().replace([',', ' '], "")).collect();
    }
    if let Some(count) = &want.count {
        return count.captures_iter(&text).map(|c| c[1].replace(',', "")).collect();
    }
    let number = NUMBER.get_or_init(|| {
        re(r"(?i)(\$?\d[\d,]*(?:\.\d+)?)[ -]?(feet|foot|ft|met(?:er|re)s?|km/h|km|kilomet(?:er|re)s?|miles?|mph|kg|pounds?|lbs?|tons?|years?|days?|hours?|minutes?|seconds?|million|billion|trillion|percent|%|°[CF]|degrees|dollars)")
    });
    number
        .captures_iter(&text)
        .map(|c| {
            let unit = c[2].to_lowercase();
            let unit = match unit.as_str() {
                "foot" | "ft" => "feet",
                "meter" | "metre" | "metres" => "meters",
                "%" => "percent",
                other => other.trim_end_matches('s'),
            };
            format!("{} {}", c[1].replace(',', ""), unit.trim_end_matches('s'))
        })
        .collect()
}

pub fn gives(want: &Want, text: &str) -> bool {
    !values(want, text).is_empty()
}

// With no fact on Wikidata, a value counts as the answer only when several sites give the same one.
pub fn agreed(want: &Want, sources: &[Source], score: impl Fn(&str) -> f64) -> Option<Fact> {
    // Prices differ by shop and year, so sites that agree prove nothing.
    if want.price {
        return None;
    }
    let need = match want.kind {
        Kind::Date => 2,
        Kind::Number => 3,
        _ => return None,
    };
    let mut hosts: HashMap<String, HashSet<&str>> = HashMap::new();
    for source in sources {
        for value in values(want, source.text) {
            hosts.entry(value).or_default().insert(&source.host);
        }
    }
    let mut counts: Vec<(usize, &String)> = hosts.iter().map(|(v, h)| (h.len(), v)).collect();
    counts.sort_by(|a, b| b.cmp(a));
    let (count, value) = *counts.first()?;
    if count < need {
        return None;
    }
    let value = if want.kind == Kind::Date && want.first {
        // Regions get their own dates, and the first of them is when it came out.
        let known = counts.iter().filter(|(n, _)| *n >= need && n * 2 >= count).filter_map(|(_, v)| Some((day(v)?, *v)));
        known.min_by(|a, b| a.0.partial_cmp(&b.0).unwrap())?.1
    } else if counts.get(1).is_some_and(|(next, _)| next * 3 > count * 2) {
        return None;
    } else {
        value
    };
    let mut best: Option<(f64, Fact)> = None;
    for source in sources {
        let text = posted().replace(source.text, "");
        for line in sentences(&text).into_iter().filter(|s| s.chars().count() <= PASSAGE && values(want, s).contains(value)) {
            let points = score(line) - if source.low { 1.0 } else { 0.0 } - line.len() as f64 / 2000.0;
            if best.as_ref().is_none_or(|(most, _)| points > *most) {
                let answer = format!("{}.", line.trim_matches(['.', '…', ' ']));
                best = Some((points, Fact { answer, url: source.url.to_string(), proof: spelled(value), sure: true, exact: false }));
            }
        }
    }
    best.map(|(_, fact)| fact)
}

fn day(value: &str) -> Option<Day> {
    let [month, day, year] = value.split(' ').collect::<Vec<_>>()[..] else { return None };
    let month = MONTHS.iter().position(|m| m[..3].eq_ignore_ascii_case(month))? as u32 + 1;
    Some(Day { year: year.parse().ok()?, month, day: day.parse().ok()? })
}

fn spelled(value: &str) -> Vec<String> {
    match day(value) {
        Some(day) => day.spellings(),
        None => value.split(' ').next().and_then(|n| n.parse().ok()).map(|n| vec![grouped(n)]).unwrap_or_default(),
    }
}

// Google puts the day a page was posted in front of its text: "Feb 27, 2023 ...".
fn posted() -> &'static Regex {
    static POSTED: OnceLock<Regex> = OnceLock::new();
    POSTED.get_or_init(|| re(r"^\s*[A-Z][a-z]{2} \d{1,2}, \d{4} (?:\.\.\.|…|·)\s*"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn questions() {
        for (q, kind, entity) in [
            ("when did majora's mask first come out", Kind::Date, "majora's mask"),
            ("When was The Matrix released?", Kind::Date, "matrix"),
            ("majoras mask release date", Kind::Date, "majoras mask"),
            ("when was ada lovelace born", Kind::Date, "ada lovelace"),
            ("who directed blade runner", Kind::Name, "blade runner"),
            ("how tall is mount everest", Kind::Number, "mount everest"),
            ("what's the capital of france", Kind::Name, "france"),
            ("how old is keanu reeves", Kind::Age, "keanu reeves"),
            ("latest version of rust", Kind::Name, "rust"),
            ("what is a monad", Kind::Meaning, "monad"),
        ] {
            let ask = ask(q).unwrap_or_else(|| panic!("{q}"));
            assert_eq!((ask.kind, ask.entity.as_str()), (kind, entity), "{q}");
        }
        assert!(ask("rust borrow checker error e0502").is_none());
        assert!(ask("how much does a ps5 cost").is_none());
        assert!(ask("").is_none());
        let bones = wants("how many bones are in the human body").unwrap();
        assert_eq!(values(&bones, "The adult body has 206 bones and 32 teeth."), ["206"]);
        assert!(wants("nixos searx settings").is_none());
        let cost = wants("how much does a ps5 cost").unwrap();
        assert_eq!(values(&cost, "It costs $1,099.99 and weighs 9 kg."), ["$1099.99"]);
    }

    fn date(time: &str, precision: u64, place: &str) -> Value {
        json!({ "rank": "normal", "mainsnak": { "snaktype": "value", "datavalue": { "value": { "time": time, "precision": precision } } },
            "qualifiers": { "P291": [{ "datavalue": { "value": { "id": place } } }] } })
    }

    #[test]
    fn release_dates() {
        let data = json!({ "P577": [
            date("+2000-10-26T00:00:00Z", 11, "Q49"), date("+2000-04-27T00:00:00Z", 11, "Q17"),
            date("+2000-00-00T00:00:00Z", 9, "Q1"), date("+2004-03-18T00:00:00Z", 11, "Q17"),
        ] });
        let names = HashMap::from([("Q17".into(), "Japan".into()), ("Q49".into(), "North America".into())]);
        let ask = ask("when did majora's mask first come out").unwrap();
        let (answer, proof) = fact(&ask, "P577", claims(&data, "P577"), &names).unwrap();
        assert_eq!(answer, "April 27, 2000 in Japan, October 26, 2000 in North America");
        assert!(proof.contains(&"Apr 27, 2000".to_string()));
    }

    #[test]
    fn odd_data_is_ignored() {
        for bad in [json!({}), json!([]), json!({ "P577": "x" }), json!({ "P577": [{}, 5] })] {
            assert!(claims(&bad, "P577").is_empty());
        }
        for time in ["", "+", "+2000", "+2000-13-01T", "+99999999999-01-01T", "é"] {
            assert!(Day::parse(&json!({ "time": time, "precision": 11 })).is_none(), "{time}");
        }
    }

    #[test]
    fn amounts() {
        assert_eq!(amount(8848.86, "metre").0, "8,848.86 m (29,032 ft)");
        assert_eq!(amount(186.0, "centimetre").0, "186 cm (6 ft 1 in)");
        assert_eq!(amount(8804190.0, "").0, "8,804,190");
    }

    #[test]
    fn titles() {
        assert!(named("The Legend of Zelda: Majora's Mask", "majoras mask"));
        assert!(!named("Ben Drowned", "majora's mask"));
        assert!(same("World War II", "world war 2"));
        assert!(same("Dune (novel)", "dune"));
        assert_eq!(article("Majora's Mask"), "https://en.wikipedia.org/wiki/Majora%27s_Mask");
    }

    #[test]
    fn reads_sentences() {
        let text = "Dr. Smith met J. Doe in St. Louis. It was cold! See v1.2 for more.The end.";
        assert_eq!(sentences(text), ["Dr. Smith met J. Doe in St. Louis.", "It was cold!", "See v1.2 for more.", "The end."]);
        let found = passage("== History ==\nOne thing. The game was released in 2000. Other.", |s| f64::from(s.contains("released")));
        assert_eq!(found, "The game was released in 2000.");
    }

    #[test]
    fn keeps_to_the_limit() {
        let mut budget = Budget { sent: VecDeque::new(), closed_until: None };
        let start = Instant::now();
        assert_eq!((0..20).filter(|_| budget.take(start)).count(), PER_MINUTE);
        assert!(budget.take(start + Duration::from_secs(61)));
        budget.closed_until = Some(start + Duration::from_secs(200));
        assert!(!budget.take(start + Duration::from_secs(190)));
        assert!(budget.take(start + Duration::from_secs(201)));
    }

    #[test]
    fn sites_must_agree() {
        let source = |host: &str, text: &'static str| Source { host: host.into(), url: "https://x.test/", text, low: false };
        let agreed = |want: &Want, sources: &[Source]| agreed(want, sources, |s| f64::from(s.contains("opened")));
        let want = wants("when did the thing open").unwrap();
        let one = [source("a", "Opened May 5, 1999 in Ohio.")];
        assert!(agreed(&want, &one).is_none());
        let two = [source("a", "Feb 27, 2023 ... It opened May 5, 1999 in Ohio."), source("b", "Open since 5 May 1999."), source("c", "Feb 27, 2023 ... Hi")];
        assert_eq!(agreed(&want, &two).unwrap().answer, "It opened May 5, 1999 in Ohio.");
        let split = [source("a", "May 5, 1999"), source("b", "May 5, 1999"), source("c", "May 6, 1999"), source("d", "May 6, 1999")];
        assert!(agreed(&want, &split).is_none());
        let want = wants("when did the game first come out").unwrap();
        assert_eq!(agreed(&want, &split).unwrap().answer, "May 5, 1999.");
    }
}
