use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::Read,
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use regex::Regex;
use serde_json::Value;

const UA: &str = "searxng-engines/0.1 (self-hosted SearXNG)";
const WIKIPEDIA: &str = "https://en.wikipedia.org/w/api.php";
const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";
// Free and without a key, 20 calls in 10 seconds: https://www.tvmaze.com/api
const TVMAZE: &str = "https://api.tvmaze.com";
pub const TVMAZE_PAGES: &str = "https://www.tvmaze.com/";
const MAX_BODY: u64 = 8 << 20;
const KEEP: Duration = Duration::from_secs(24 * 3600);
const KEPT: usize = 256;
// https://www.mediawiki.org/wiki/Wikimedia_APIs/Rate_limits: 10 requests a minute without contact details.
const PER_MINUTE: usize = 9;
const PASSAGE: usize = 320;
pub(crate) const MONTHS: [&str; 12] = [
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
    Text,
}

#[derive(Debug)]
pub struct Ask {
    pub kind: Kind,
    pub entity: String,
    props: &'static [&'static str],
}

impl Ask {
    pub fn counted(&self) -> Option<&'static str> {
        match self.props {
            ["P2437"] => Some("season"),
            ["P1113"] => Some("episode"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fact {
    pub answer: String,
    pub url: String,
    pub proof: Vec<String>,
    pub sure: bool,
    // The title is the searched name itself, so "rust" can be both the language and the game.
    pub exact: bool,
    // The words of the site itself, when the answer comes from one.
    pub quote: String,
    // From a list that is kept up to date, so no count of the sites can beat it.
    pub settled: bool,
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

macro_rules! so_far {
    () => {
        "(?: (?:have|has|had|are|is|were|was|got|run)(?: (?:there|out|available|aired|made|released|come out|been (?:made|released|aired)))?)?(?: (?:so far|right now|now|currently|yet|already|today|in total|total))*$"
    };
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
    (concat!(r"^(?:how many|(?:the )?number of) episodes (?:(?:are|is|were)(?: there| out| released)? (?:in|of|for)|does|did|do|has|have|is|of|in|for) (?P<e>.+?)", so_far!()), Kind::Number, &["P1113"]),
    (concat!(r"^how many (?P<e>.+?) episodes", so_far!()), Kind::Number, &["P1113"]),
    (r"^(?P<e>.+?) (?:how many|number of) episodes$", Kind::Number, &["P1113"]),
    (concat!(r"^(?:how many|(?:the )?number of) seasons (?:(?:are|is|were)(?: there| out| released)? (?:in|of|for)|does|did|do|has|have|is|of|in|for) (?P<e>.+?)", so_far!()), Kind::Number, &["P2437"]),
    (concat!(r"^how many (?P<e>.+?) seasons", so_far!()), Kind::Number, &["P2437"]),
    (r"^(?P<e>.+?) (?:how many|number of) seasons$", Kind::Number, &["P2437"]),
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

fn budget() -> &'static Mutex<Budget> {
    static BUDGET: Mutex<Budget> = Mutex::new(Budget { sent: VecDeque::new(), closed_until: None });
    &BUDGET
}

// Wikipedia pages count towards the same limit as its lookups, which come first.
pub fn may_ask() -> bool {
    let mut budget = budget().lock().unwrap();
    budget.sent.len() + 3 < PER_MINUTE && budget.take(Instant::now())
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout(Duration::from_millis(1500)).user_agent(UA).build())
}

fn json(response: ureq::Response) -> Option<Value> {
    let mut raw = Vec::new();
    response.into_reader().take(MAX_BODY).read_to_end(&mut raw).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn get(url: &str, params: &[(&str, &str)]) -> Option<Value> {
    if !budget().lock().unwrap().take(Instant::now()) {
        return None;
    }
    let mut request = agent().get(url).query("format", "json").query("formatversion", "2");
    for (key, value) in params {
        request = request.query(key, value);
    }
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, response)) => {
            let wait = response.header("retry-after").and_then(|s| s.parse().ok()).unwrap_or(60).clamp(5, 3600);
            budget().lock().unwrap().closed_until = Some(Instant::now() + Duration::from_secs(wait));
            eprintln!("facts: status {code}, waiting {wait} s");
            return None;
        }
        Err(e) => {
            eprintln!("facts: {}", e.kind());
            return None;
        }
    };
    json(response)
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

// "The Legend of Zelda: Majora's Mask" is asked for as "majora's mask".
fn subtitled(title: &str, entity: &str) -> bool {
    title.split_once(": ").is_some_and(|(_, name)| same(name, entity))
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
    const SHORT: [&str; 22] = [
        "mr", "mrs", "dr", "st", "vs", "no", "inc", "jr", "sr", "co", "ltd", "approx", "e.g", "i.e", "jan", "feb", "apr", "aug",
        "sept", "oct", "nov", "dec",
    ];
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
pub(crate) struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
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

    pub fn show(&self) -> String {
        let year = if self.year < 0 { format!("{} BC", -self.year) } else { self.year.to_string() };
        match (self.month, self.day) {
            (0, _) => year,
            (m, 0) => format!("{} {year}", MONTHS[m as usize - 1]),
            (m, d) => format!("{} {d}, {year}", MONTHS[m as usize - 1]),
        }
    }

    pub fn spellings(&self) -> Vec<String> {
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

    pub fn today() -> Day {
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
        Kind::Meaning | Kind::Text => None,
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
    let meaning = ask.kind == Kind::Meaning;
    if !meaning && !hits.iter().any(|(_, _, _, same)| *same) {
        hits.iter_mut().for_each(|(title, _, _, same)| *same = subtitled(title, &ask.entity));
    }
    hits.sort_by_key(|(_, _, _, same)| !same);
    hits.truncate(5);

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
            Some(Fact { proof: vec![answer.clone()], answer, url: article(title), sure: true, exact: false, quote: String::new(), settled: false })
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
            out.facts.push(Fact { answer, url: article(title), proof, sure: *named, exact: *same, quote: String::new(), settled: false });
        }
    }
    Some(out)
}

fn tv(path: &str, params: &[(&str, &str)]) -> Option<Value> {
    let request = params.iter().fold(agent().get(&format!("{TVMAZE}{path}")), |r, (key, value)| r.query(key, value));
    json(request.call().map_err(|e| eprintln!("tvmaze: {}", e.kind())).ok()?)
}

fn aired(value: &Value) -> Option<Day> {
    let mut parts = value.as_str()?.splitn(3, '-').map(str::parse::<u32>);
    let mut next = || parts.next()?.ok();
    let (year, month, day) = (next()?, next()?, next()?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(Day { year: year as i32, month, day })
}

// "Dan Da Dan" is listed as "Dandadan", and "The Office" is asked for as "office".
fn bare(name: &str) -> String {
    let words = plain(name);
    let skip = usize::from(words.len() > 1 && ["the", "a", "an"].contains(&words[0].as_str()));
    words[skip..].concat()
}

fn seasons(show: &Value, thing: &str, several: bool, today: Day) -> Option<(Page, Fact)> {
    let name = show["name"].as_str()?;
    let name = match show["premiered"].as_str().and_then(|p| p.get(..4)) {
        Some(year) if several => format!("{name}, {year}"),
        _ => name.to_string(),
    };
    let url = show["url"].as_str().filter(|u| u.starts_with(TVMAZE_PAGES))?.to_string();
    let fact = |answer: String, proof, settled| {
        let page = Page { title: format!("{name} - TVmaze"), url: url.clone(), passage: answer.clone() };
        (page, Fact { quote: answer.clone(), answer, url: url.clone(), proof, sure: true, exact: true, settled })
    };
    let out = |d: &Day| *d <= today;
    let list = |key: &str| show["_embedded"][key].as_array().map(Vec::as_slice).unwrap_or_default();
    let verb = |n: usize| if n == 1 { "is" } else { "are" };
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let count = |n: usize| format!("{} {thing}{}", grouped(n as f64), plural(n));
    let spelled = |n: usize| ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"].get(n.wrapping_sub(1));
    if thing == "episode" {
        let n = list("episodes").iter().filter_map(|e| aired(&e["airdate"])).filter(out).count();
        let answer = format!("{} {} out ({name}).", count(n), verb(n));
        return (n > 0).then(|| fact(answer, vec![count(n)], false));
    }
    let all: Vec<(u64, Option<Day>)> =
        list("seasons").iter().filter_map(|s| Some((s["number"].as_u64().filter(|n| *n > 0)?, aired(&s["premiereDate"])))).collect();
    // Some long shows are listed by year, which nobody calls a season.
    if all.is_empty() || all.iter().any(|(number, _)| *number > 1900) {
        return None;
    }
    let dated = || all.iter().filter_map(|(number, day)| Some((*number, (*day)?)));
    let n = dated().filter(|(_, day)| out(day)).count();
    let mut answer = if n == 0 { format!("No season is out yet ({name}).") } else { format!("{} {} out ({name}).", count(n), verb(n)) };
    if let Some((number, day)) = dated().rfind(|(_, day)| out(day)) {
        answer += &format!(" Season {number} came out on {}.", day.show());
    }
    if let Some((number, day)) = dated().find(|(_, day)| !out(day)) {
        answer += &format!(" Season {number} comes out on {}.", day.show());
    } else if show["status"] == "Ended" {
        answer += " The show has ended.";
    }
    let mut proof = vec![count(n)];
    proof.extend(spelled(n).map(|word| format!("{word} season{}", plural(n))));
    proof.push(format!("season {n}"));
    Some(fact(answer, proof, true))
}

// None when the list could not be asked, which is not the same as a show it does not have.
fn shows(thing: &str, entity: &str) -> Option<Vec<(Page, Fact)>> {
    let found = tv("/search/shows", &[("q", entity)])?;
    let weight = |s: &Value| s["weight"].as_i64().unwrap_or(0);
    let named = |s: &&Value| s["name"].as_str().is_some_and(|n| bare(n) == bare(entity));
    let mut hits: Vec<&Value> = found.as_array()?.iter().map(|h| &h["show"]).filter(named).collect();
    hits.sort_by_key(|s| -weight(s));
    let best = hits.first().map_or(0, |s| weight(s));
    // Two shows with one name, such as both of The Office, are both shown when both are well known.
    hits.retain(|s| best - weight(s) <= 5);
    hits.truncate(2);
    let mut facts = Vec::new();
    for hit in &hits {
        let show = tv(&format!("/shows/{}", hit["id"].as_u64()?), &[("embed[]", "seasons"), ("embed[]", "episodes")])?;
        facts.extend(seasons(&show, thing, hits.len() > 1, Day::today()));
    }
    let all = facts.len() == hits.len();
    facts.iter_mut().for_each(|(_, f)| f.settled &= all);
    Some(facts)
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
    let ask = ask(q)?;
    let (found, listed) = thread::scope(|s| {
        let listed = ask.counted().map(|thing| s.spawn(|| shows(thing, &ask.entity)));
        (fetch(&ask, &score), listed.map(|job| job.join().unwrap_or_default()))
    });
    let failed = matches!(listed, Some(None));
    let listed = listed.flatten().unwrap_or_default();
    if found.is_none() && listed.is_empty() {
        return None;
    }
    let mut found = found.unwrap_or_default();
    if !listed.is_empty() {
        let (pages, facts): (Vec<_>, _) = listed.into_iter().unzip();
        found.pages.splice(0..0, pages);
        found.facts = facts;
    }
    let found = Arc::new(found);
    // Without the list the answer is worth asking for again after a minute.
    let at = if failed { Instant::now().checked_sub(KEEP - Duration::from_secs(60)) } else { None }.unwrap_or_else(Instant::now);
    let mut cache = cache().lock().unwrap();
    cache.retain(|_, (at, _)| at.elapsed() < KEEP);
    if cache.len() >= KEPT {
        cache.clear();
    }
    cache.insert(q.to_string(), (at, Arc::clone(&found)));
    Some(found)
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
            ("how many seasons of dan da dan are out?", Kind::Number, "dan da dan"),
            ("how many seasons does The Bear have so far", Kind::Number, "bear"),
            ("how many seasons are there of one piece", Kind::Number, "one piece"),
            ("how many stranger things seasons are there", Kind::Number, "stranger things"),
            ("severance how many seasons", Kind::Number, "severance"),
            ("how many episodes of inside out", Kind::Number, "inside out"),
            ("how many episodes does chernobyl have", Kind::Number, "chernobyl"),
            ("what is a monad", Kind::Meaning, "monad"),
        ] {
            let ask = ask(q).unwrap_or_else(|| panic!("{q}"));
            assert_eq!((ask.kind, ask.entity.as_str()), (kind, entity), "{q}");
        }
        assert!(ask("rust borrow checker error e0502").is_none());
        assert!(ask("how much does a ps5 cost").is_none());
        assert!(ask("").is_none());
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
    fn counts_seasons() {
        let today = Day { year: 2026, month: 12, day: 28 };
        let show = |seasons: Value| {
            json!({ "name": "Dandadan", "premiered": "2024-10-03", "status": "Running", "url": "https://www.tvmaze.com/shows/73023/dandadan",
                "_embedded": { "seasons": seasons, "episodes": [{ "airdate": "2024-10-03" }, { "airdate": "2027-07-01" }, { "airdate": "" }] } })
        };
        let two = json!([{ "number": 1, "premiereDate": "2024-10-03" }, { "number": 2, "premiereDate": "2025-07-03" }, { "number": 3, "premiereDate": null }]);
        let read = |show: &Value, thing| seasons(show, thing, false, today).map(|(_, f)| f.answer);
        assert_eq!(read(&show(two.clone()), "season").unwrap(), "2 seasons are out (Dandadan). Season 2 came out on July 3, 2025.");
        assert_eq!(read(&show(two.clone()), "episode").unwrap(), "1 episode is out (Dandadan).");
        assert_eq!(seasons(&show(two.clone()), "season", true, today).unwrap().1.answer.split('.').next(), Some("2 seasons are out (Dandadan, 2024)"));
        let soon = json!([{ "number": 1, "premiereDate": "2026-12-28" }, { "number": 2, "premiereDate": "2027-07-01" }]);
        assert_eq!(read(&show(soon), "season").unwrap(), "1 season is out (Dandadan). Season 1 came out on December 28, 2026. Season 2 comes out on July 1, 2027.");
        assert_eq!(read(&show(json!([{ "number": 1, "premiereDate": "2027-01-22" }])), "season").unwrap(), "No season is out yet (Dandadan). Season 1 comes out on January 22, 2027.");
        assert!(read(&show(json!([{ "number": 1999, "premiereDate": "1999-10-20" }])), "season").is_none());
        for odd in [json!([]), json!("x"), json!([{ "number": -1, "premiereDate": "2024-10-03" }]), json!([{ "number": "1" }])] {
            assert!(read(&show(odd), "season").is_none());
        }
        assert_eq!(read(&show(json!([{ "number": 1, "premiereDate": "2024-99-99" }])), "season").unwrap(), "No season is out yet (Dandadan).");
        let mut elsewhere = show(two);
        elsewhere["url"] = json!("https://www.tvmaze.com.evil.example/");
        assert!(read(&elsewhere, "season").is_none());
        assert_eq!((bare("Dan Da Dan"), bare("The Office")), (bare("Dandadan"), bare("office")));
        assert_ne!(bare("The One Piece"), bare("One Piece Fan Letter"));
    }

    #[test]
    fn name_after_a_colon() {
        assert!(subtitled("The Legend of Zelda: Majora's Mask", "majora's mask"));
        assert!(!subtitled("The Legend of Zelda: Majora's Mask 3D", "majora's mask"));
        assert!(!subtitled("Majora's Mask", "majora's mask") && !subtitled("Zelda: ", "majora's mask"));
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
}
