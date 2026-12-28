use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use regex::Regex;

use crate::facts::{ask, sentences, Day, Fact, Kind, MONTHS};

const PASSAGE: usize = 320;
const ASKING: [&str; 26] = [
    "what", "whats", "what's", "who", "whos", "who's", "when", "where", "which", "why", "how", "is", "are", "was", "were",
    "can", "could", "do", "does", "did", "will", "should", "has", "have", "whose", "whom",
];
const MOST: [&str; 37] = [
    "largest", "biggest", "smallest", "tallest", "highest", "lowest", "longest", "shortest", "fastest", "slowest", "oldest",
    "youngest", "richest", "poorest", "deepest", "strongest", "heaviest", "lightest", "hottest", "coldest", "closest",
    "nearest", "farthest", "widest", "loudest", "greatest", "brightest", "rarest", "hardest", "deadliest", "busiest", "driest",
    "wettest", "smartest", "softest", "most", "least",
];
const PLAIN: [&str; 121] = [
    "a", "about", "after", "all", "also", "an", "and", "any", "are", "around", "as", "at", "be", "because", "been", "before",
    "being", "best", "between", "both", "but", "by", "can", "did", "do", "does", "each", "even", "every", "few", "find",
    "first", "for", "from", "get", "had", "has", "have", "he", "her", "here", "his", "how", "however", "i", "if", "in", "into",
    "is", "it", "its", "just", "know", "learn", "like", "made", "make", "many", "may", "more", "most", "much", "my", "new",
    "no", "not", "now", "of", "on", "one", "only", "or", "other", "our", "out", "over", "read", "same", "see", "she", "should",
    "so", "some", "such", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those", "through",
    "time", "to", "too", "two", "under", "up", "use", "used", "using", "very", "was", "we", "well", "were", "what", "when",
    "where", "which", "while", "who", "why", "will", "with", "would", "you",
];
// "Three episodes of the second season" counts episodes, not seasons.
const APART: [&str; 20] = [
    "of", "in", "the", "and", "from", "to", "for", "on", "with", "at", "by", "per", "first", "second", "third", "fourth", "fifth",
    "final", "last", "next",
];
const COUNTED: [&str; 28] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty",
    "seventy", "eighty", "ninety",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Unit {
    Length,
    Time,
    Speed,
    Mass,
    Heat,
    Price,
    Any,
}

// What sort of answer a search wants. Searches that ask nothing have none.
#[derive(Debug)]
pub struct Want {
    pub kind: Kind,
    unit: Unit,
    near: Option<String>,
    first: bool,
    place: bool,
    yes_no: bool,
    how_to: bool,
    compare: bool,
    why: bool,
    then: bool,
    next: bool,
    person: bool,
    route: Option<(String, String)>,
    year: Option<i32>,
    typed: HashSet<String>,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

macro_rules! pattern {
    ($text:expr) => {{
        static KEPT: OnceLock<Regex> = OnceLock::new();
        KEPT.get_or_init(|| re($text))
    }};
}

fn singular(word: &str) -> String {
    match word {
        "teeth" => "tooth".into(),
        "feet" => "foot".into(),
        "people" => "person".into(),
        "children" => "child".into(),
        _ if word.ends_with("ies") && word.len() > 4 => format!("{}y", &word[..word.len() - 3]),
        _ if word.len() > 3 && !word.ends_with("ss") => word.trim_end_matches('s').into(),
        _ => word.into(),
    }
}

pub fn wants(q: &str) -> Option<Want> {
    let q = q.to_lowercase().replace('’', "'");
    let asks = q.trim().ends_with('?');
    let q = q.trim().trim_end_matches(['?', '!', '.', ' ']);
    let words: Vec<&str> = q.split_whitespace().collect();
    let start = *words.first()?;
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let begins = |list: &[&str]| list.iter().any(|s| q.starts_with(s));
    let ends = |list: &[&str]| list.iter().any(|s| q.ends_with(s));
    let known = ask(q);
    let mut want = Want {
        kind: Kind::Text,
        unit: Unit::Any,
        near: None,
        first: ["first", "original", "release", "come out", "came out"].iter().any(|w| q.contains(w)),
        place: false,
        yes_no: ["is", "are", "can", "could", "do", "does", "did", "will", "should", "has", "have", "was", "were"].contains(&start),
        how_to: q.contains("how to ") || begins(&["how do i ", "how do you ", "how can i ", "how can you ", "how should i "]),
        why: start == "why",
        then: q.starts_with("what happens"),
        next: has(&["next", "upcoming"]),
        person: ["who", "whose"].contains(&start),
        route: pattern!(r"\bfrom (.+?) to (.+)$").captures(q).map(|c| (c[1].to_string(), c[2].to_string())),
        compare: q.contains("difference") || words.iter().any(|w| ["vs", "versus"].contains(w)),
        year: pattern!(r"\b(?:1\d{3}|20\d{2})\b").find(q).and_then(|m| m.as_str().parse().ok()),
        typed: q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect(),
    };
    if pattern!(r"\b(?:(?:the|in) us|usa|u\.s|united states)\b").is_match(q) {
        want.typed.extend(["us", "usa", "united", "states", "america"].map(str::to_string));
    }
    let measured = pattern!(
        r"^(?:(?:what|how much)(?:'s| is| are| was| were)? )?(?:the |a |an )?(?:average |normal |maximum |max |minimum |min |total |current )*(?P<a>boiling point|melting point|freezing point|temperature|temp|top speed|speed|height|elevation|altitude|depth|length|distance|diameter|radius|circumference|wingspan|weight|mass|population|atomic number|port number|port|area code|zip code|number|lifespan|price|cost)\b(?P<rest>.*)$"
    );
    let tail = pattern!(
        r" (?P<a>boiling point|melting point|temperature|top speed|speed|height|elevation|depth|length|diameter|weight|mass|population|atomic number|port|lifespan|price|cost)$"
    );
    let measure = |name: &str| match name {
        "boiling point" | "melting point" | "freezing point" | "temperature" | "temp" => (Unit::Heat, None),
        "top speed" | "speed" => (Unit::Speed, None),
        "height" | "elevation" | "altitude" | "depth" | "length" | "distance" | "diameter" | "radius" | "circumference" | "wingspan" => {
            (Unit::Length, None)
        }
        "weight" | "mass" => (Unit::Mass, None),
        "lifespan" => (Unit::Time, None),
        "price" | "cost" => (Unit::Price, None),
        other => (Unit::Any, other.split(' ').next_back().map(str::to_string)),
    };
    let dated = begins(&["when ", "what year", "what date", "what day", "what month"])
        || ends(&[" release date", " launch date", " premiere date", " birthday", " release year", " birth date", " date"])
        || known.as_ref().is_some_and(|a| a.kind == Kind::Date);
    if let Some(thing) = known.as_ref().and_then(|a| a.counted()) {
        want.kind = Kind::Number;
        want.near = Some(thing.to_string());
    } else if dated && !begins(&["when to ", "when should ", "when do i ", "when can i ", "when i "]) {
        want.kind = Kind::Date;
    } else if start == "how" && words.len() > 2 {
        let price = has(&["cost", "costs", "price", "worth", "pay", "charge"]) || begins(&["how much is ", "how much are "]);
        let unit = match words[1] {
            "much" if price => Some(Unit::Price),
            "much" if has(&["weigh"]) => Some(Unit::Mass),
            "many" | "much" => Some(Unit::Any),
            "long" if ["is", "was", "are"].contains(&words[2]) => Some(Unit::Any),
            "long" | "old" | "soon" => Some(Unit::Time),
            "far" | "tall" | "high" | "deep" | "wide" => Some(Unit::Length),
            "big" | "large" | "thick" => Some(Unit::Any),
            "fast" => Some(Unit::Speed),
            "heavy" => Some(Unit::Mass),
            "hot" | "cold" => Some(Unit::Heat),
            _ => None,
        };
        if let Some(unit) = unit {
            want.kind = Kind::Number;
            want.unit = unit;
            let counts = ["many", "much"].contains(&words[1]) && unit == Unit::Any;
            want.near = counts.then(|| singular(words[2]));
        }
    } else if let Some(found) = measured.captures(q).filter(|c| c["rest"].is_empty() || !c["rest"].starts_with(" of the day")).or_else(|| tail.captures(q)) {
        want.kind = Kind::Number;
        (want.unit, want.near) = measure(&found["a"]);
    } else if start == "who" || known.as_ref().is_some_and(|a| a.kind == Kind::Name) || (start == "whose") {
        let about = known.as_ref().is_some_and(|a| a.kind == Kind::Meaning) && !has(&MOST) && !has(&["the"]);
        want.kind = if about { Kind::Meaning } else { Kind::Name };
    } else if start == "where" && words.len() > 2 && ["is", "are", "was", "were", "did", "does"].contains(&words[1]) {
        want.kind = Kind::Name;
        want.place = true;
    } else if (["what", "which"].contains(&start) && words.len() > 3 && asked_thing(&words))
        || MOST.contains(&start)
        || (has(&MOST) && pattern!(r"^(?:what|which|who|where)(?:'s| is| are| was| were)? (?:the )?(?:[a-z]+ )?[a-z]+est\b").is_match(q))
    {
        want.kind = Kind::Name;
    } else if known.as_ref().is_some_and(|a| a.kind == Kind::Meaning) {
        want.kind = Kind::Meaning;
    } else if known.is_none() && !asks && !ASKING.contains(&start) && !want.how_to && !want.compare {
        return None;
    }
    if want.kind == Kind::Name {
        let most = words.iter().position(|w| MOST.contains(w)).filter(|_| start != "who");
        let at = most.or_else(|| ["what", "which"].contains(&start).then_some(0));
        want.near = at.and_then(|i| words.get(i + 1)).map(|w| w.to_string());
    }
    Some(want)
}

// "what language do", "which country has", "what is the capital of" ask for a name.
fn asked_thing(words: &[&str]) -> bool {
    let verb = |w: &str| ["is", "are", "was", "were", "do", "does", "did", "has", "have", "had", "won", "can"].contains(&w);
    let thing = ["capital", "currency", "language", "name", "symbol", "author", "nickname", "planet", "country", "city", "state"];
    if verb(words[1]) {
        return words.iter().skip(2).take(4).any(|w| thing.contains(w)) && !words.contains(&"mean");
    }
    !["causes", "happens", "happened", "if", "to", "kind", "type", "makes", "about"].contains(&words[1])
        && words.iter().skip(2).take(2).any(|w| verb(w))
}

pub struct Source<'a> {
    pub host: String,
    pub url: &'a str,
    pub title: &'a str,
    pub texts: Vec<&'a str>,
    pub low: bool,
    pub high: bool,
    pub place: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Value {
    key: String,
    shown: String,
    at: usize,
    day: Option<Day>,
    size: Option<(f64, String)>,
    aside: bool,
}

fn dates(want: &Want, text: &str) -> Vec<Value> {
    const M: &str = "(jan|feb|mar|apr|may|june?|july?|aug|sept?|oct|nov|dec)[a-z]*\\.?";
    static ALL: OnceLock<Regex> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        re(&format!(
            r"(?i)\b{M} (\d{{1,2}})(?:st|nd|rd|th)?\b(?:,? (\d{{4}})\b)?|\b(\d{{1,2}})(?:st|nd|rd|th)? (?:of )?{M}(?:,? (\d{{4}})\b)?|\b{M},? (\d{{4}})\b|\b(\d{{1,2}},?\d{{3}}|\d{{3,4}}) ?(?:bce?\b|b\.c\.)|\b(1\d{{3}}|20\d{{2}})(s?)\b"
        ))
    });
    let month = |name: &str| MONTHS.iter().position(|m| name.len() >= 3 && m[..3].eq_ignore_ascii_case(&name[..3])).map_or(0, |m| m as u32 + 1);
    all.captures_iter(text)
        .filter_map(|c| {
            let part = |i: usize| c.get(i).map(|m| m.as_str());
            let number = |i: usize| part(i).and_then(|t| t.replace(',', "").parse::<i32>().ok());
            let day = if let Some(name) = part(1) {
                Day { year: number(3).or(want.year)?, month: month(name), day: number(2)? as u32 }
            } else if let Some(name) = part(5) {
                Day { year: number(6).or(want.year)?, month: month(name), day: number(4)? as u32 }
            } else if let Some(name) = part(7) {
                Day { year: number(8)?, month: month(name), day: 0 }
            } else if let Some(year) = number(9) {
                Day { year: -year, month: 0, day: 0 }
            } else {
                Day { year: number(10).filter(|_| part(11) == Some(""))?, month: 0, day: 0 }
            };
            let odd = (want.next && !ahead(&day)) || day.day > 31 || (want.year == Some(day.year) && day.day == 0);
            (!odd).then(|| Value { key: day.year.to_string(), shown: day.show(), at: c.get(0).unwrap().start(), day: Some(day), size: None, aside: false })
        })
        .collect()
}

// The next eclipse is never one that is over.
fn ahead(day: &Day) -> bool {
    let now = Day::today();
    let from = (now.year, now.month, if day.day == 0 { 0 } else { now.day });
    (day.year, day.month, day.day) >= from
}

pub fn fits(want: &Want, fact: &Fact) -> bool {
    !(want.kind == Kind::Date && want.next && dates(want, &fact.answer).is_empty())
}

fn worded(text: &str) -> Option<f64> {
    let at = COUNTED.iter().position(|w| *w == text)?;
    Some(if at <= 20 { at as f64 } else { (at as f64 - 18.0) * 10.0 })
}

// A$, C$ and "$800 AUD" are no US dollars.
fn foreign(want: &Want, text: &str, price: regex::Match) -> bool {
    let after = pattern!(r"^\s?(AUD|CAD|NZD|SGD|HKD)\b").captures(&text[price.end()..]).map(|c| c[1].to_lowercase());
    let before = pattern!(r"\b(?:A|AU|C|CA|NZ|S|SG|HK)$").is_match(&text[..price.start()]);
    before || after.is_some_and(|code| !want.typed.contains(&code))
}

fn numbers(want: &Want, text: &str) -> Vec<Value> {
    let found = |at: usize, shown: &str, n: f64, unit: &str| Value {
        key: format!("{n} {unit}"),
        shown: shown.trim().to_string(),
        at,
        day: None,
        size: Some((n, unit.to_string())),
        aside: false,
    };
    let parse = |t: &str| t.replace(',', "").parse::<f64>().ok().or_else(|| worded(&t.to_lowercase()));
    if want.unit == Unit::Price {
        return pattern!(r"[$€£]\s?(\d[\d,]*(?:\.\d+)?)(?:(?:\s?[\x{2013}\x{2014}-]\s?| to )[$€£]?\d[\d,]*(?:\.\d+)?\b| and [$€£]\d[\d,]*(?:\.\d+)?\b)?(?: (million|billion|trillion))?( (?:more|less|off|cheaper|higher|lower|extra|discount|increase|price increase|savings|gift))?")
            .captures_iter(text)
            .filter(|c| c.get(3).is_none() && !foreign(want, text, c.get(0).unwrap()))
            .filter_map(|c| Some(found(c.get(0)?.start(), c[0].trim_end_matches([',', ' ']), parse(&c[1])?, c.get(2).map_or("", |m| m.as_str()))))
            .collect();
    }
    if let Some(thing) = &want.near {
        let mut out = Vec::new();
        let number = pattern!(r"(?i)\b(\d[\d,]*(?:\.\d+)?|zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)( (?:thousand|million|billion|trillion))?\b[ -]?((?:gb|tb|mb|kg|mg|g|ml|percent)\b)?");
        let word = pattern!(r"[A-Za-z']+");
        for c in number.captures_iter(text) {
            let all = c.get(0).unwrap();
            if want.typed.contains(&c[1].to_lowercase()) {
                continue;
            }
            let after = text[all.end()..].split(['.', ';', '!', '?', ':', '(']).next().unwrap_or("");
            let mut gap = 0;
            let close = word.find_iter(after).take(4).take_while(|w| !APART.contains(&w.as_str().to_lowercase().as_str()));
            let next = close.map(|w| (w.end(), singular(&w.as_str().to_lowercase()))).position(|(end, w)| {
                gap = all.end() + end;
                w == *thing
            });
            let before = word.find_iter(&text[..all.start()]).map(|w| w.as_str().to_lowercase()).collect::<Vec<_>>();
            let led = before.iter().rev().take(7).position(|w| singular(w) == *thing);
            let counted = ["number", "port", "code", "population"].contains(&thing.as_str());
            let Some(n) = parse(&c[1]) else { continue };
            let scale = c.get(2).map_or("", |m| m.as_str().trim());
            if let Some(_near) = next.filter(|_| !counted) {
                out.push(found(all.start(), &text[all.start()..gap], n, scale));
            } else if led.is_some_and(|_| counted) {
                out.push(found(all.start(), &c[0], n, scale));
            }
        }
        return out;
    }
    let all = pattern!(
        r"(?i)(\d[\d,]*(?:\.\d+)?)(?:\s?(?:-|\x{2013}|to|or)\s?(\d[\d,]*(?:\.\d+)?))?[ -]?((?:thousand|million|billion|trillion) )?(feet|foot|ft|met(?:er|re)s? (?:per|a) second|m/s|met(?:er|re)s?|km/h|kph|kilomet(?:er|re)s? (?:per|an) hour|km|kilomet(?:er|re)s?|miles (?:per|an) hour|mph|miles? (?:per|a) second|miles?|inches|cm|m|kg|kilograms?|pounds?|lbs?|tons?|tonnes?|grams?|years?|months?|weeks?|days?|hours?|hrs?|minutes?|mins?|seconds?|°\s?[cf]?|degrees?(?: (?:fahrenheit|celsius|[cf]))?)(?:\b|$|\s)"
    );
    let tall = pattern!(r#"(?i)\b(\d{1,2})(?: |-)?(?:feet|foot|ft\.?|'|’)(?:,? |-)?(\d{1,2}(?:\.\d+)?)(?: |-)?(?:inch(?:es)?\b|in\b|"|”)"#);
    let mut inches = Vec::new();
    if want.unit == Unit::Length || want.unit == Unit::Any {
        inches.extend(tall.captures_iter(text).filter_map(|c| Some((c.get(0)?, parse(&c[1])? + parse(&c[2])? / 12.0))));
    }
    let clock = pattern!(r"(?i)\b(\d{1,3}) ?h(?:(?:ou)?rs?)?,?(?: and)? ?(\d{1,2}) ?m(?:in(?:ute)?s?)?\b");
    let mut hours = Vec::new();
    if want.unit == Unit::Time || want.unit == Unit::Any {
        hours.extend(clock.captures_iter(text).filter_map(|c| Some((c.get(0)?, parse(&c[1])? + parse(&c[2])? / 60.0))));
    }
    let taken = |at: usize| inches.iter().chain(&hours).any(|(m, _)| m.range().contains(&at));
    let feet = inches.iter().map(|(m, n)| found(m.start(), m.as_str(), *n, "ft in"));
    let feet = feet.chain(hours.iter().map(|(m, n)| found(m.start(), m.as_str(), *n, "hour")));
    let rest = all.captures_iter(text).filter(|c| !taken(c.get(0).unwrap().start())).filter_map(|c| {
        let unit = c[4].to_lowercase();
        let (kind, name) = match unit.as_str() {
            "feet" | "foot" | "ft" => (Unit::Length, "ft"),
            "m" | "meter" | "metre" | "meters" | "metres" => (Unit::Length, "m"),
            "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => (Unit::Length, "km"),
            "mile" | "miles" => (Unit::Length, "mi"),
            "inches" | "cm" => (Unit::Length, unit.as_str()),
            "mph" | "km/h" | "kph" | "m/s" => (Unit::Speed, unit.as_str()),
            u if u.contains(" per ") || u.contains(" a second") || u.contains(" an hour") => (Unit::Speed, u),
            u if u.starts_with('°') || u.starts_with("degree") => {
                (Unit::Heat, if u.ends_with('f') || u.ends_with("fahrenheit") { "f" } else if u.ends_with('c') || u.ends_with("celsius") { "c" } else { "" })
            }
            u if ["kg", "kil", "pou", "lb", "ton", "gra"].iter().any(|s| u.starts_with(s)) => (Unit::Mass, u.trim_end_matches('s')),
            "hr" | "hrs" => (Unit::Time, "hour"),
            u => (Unit::Time, u.trim_end_matches('s')),
        };
        let other = [("fahrenheit", "f"), ("celsius", "c"), ("miles", "mi"), ("km", "km"), ("kilometers", "km"), ("feet", "ft"), ("meters", "m")];
        let picked = other.iter().find(|(word, _)| want.typed.contains(*word));
        if picked.is_some_and(|(_, unit)| *unit != name) {
            return None;
        }
        let long = want.unit == Unit::Any && [Unit::Length, Unit::Time].contains(&kind);
        if (want.unit != kind && !long) || want.typed.contains(&c[1]) {
            return None;
        }
        let scale = c.get(3).map_or("", |m| m.as_str().trim());
        let n = parse(&c[1])? + c.get(2).and_then(|m| parse(m.as_str())).map_or(0.0, |to| to / 1000.0);
        Some(found(c.get(0)?.start(), &c[0], n, format!("{scale} {name}").trim()))
    });
    feet.chain(rest).collect()
}

// Words that start with a capital letter in the middle of sentences are names.
fn names(proper: &HashSet<String>, want: &Want, text: &str) -> Vec<Value> {
    const JOIN: [&str; 14] = ["of", "da", "de", "van", "von", "la", "le", "du", "del", "di", "bin", "al", "der", "and"];
    let word = pattern!(r"[\p{L}\p{N}][\p{L}\p{N}'’.-]*");
    let mut out = Vec::new();
    let mut run: Vec<regex::Match> = Vec::new();
    let mut close = |run: &mut Vec<regex::Match>| {
        while run.last().is_some_and(|w| JOIN.contains(&w.as_str())) {
            run.pop();
        }
        let first = run.iter().position(|w| !["The", "A", "An", "In", "By"].contains(&w.as_str())).unwrap_or(run.len());
        let run = std::mem::take(run).split_off(first);
        let asked = |w: &regex::Match| w.as_str().to_lowercase().split(['\'', '’', '-']).next().is_some_and(|w| want.typed.contains(w.trim_end_matches('.')));
        let (Some(from), Some(to)) = (run.first(), run.last()) else { return };
        let known = |w: &regex::Match| proper.contains(w.as_str().trim_end_matches(['.', '\'', '’']));
        let thing = |w: &regex::Match| want.near.as_ref().is_some_and(|near| singular(&w.as_str().to_lowercase()) == singular(near));
        // "College World Series" is no answer to who won the World Series.
        let repeated = run.iter().filter(|w| asked(w) && !PLAIN.contains(&w.as_str().to_lowercase().trim_end_matches('.'))).count() > 1;
        let theirs = (asked(from) && !thing(from)) || (repeated && !run.iter().any(thing));
        if theirs || run.iter().all(|w| asked(w) || JOIN.contains(&w.as_str())) || !run.iter().any(known) || run.len() > 6 {
            return;
        }
        let shown = text[from.start()..to.end()].trim_end_matches(['.', '\'', '’']);
        let shown = shown.strip_suffix("'s").or(shown.strip_suffix("’s")).unwrap_or(shown);
        let cue = text[..from.start()].trim_end().rsplit(' ').next().unwrap_or("").to_lowercase();
        if want.place && !["in", "at", "near", "of", "on", "to"].contains(&cue.as_str()) {
            return;
        }
        // "the fastest animal on Earth" does not name the animal.
        let won = ["won", "win", "wins", "winner", "champion", "champions"].iter().any(|w| want.typed.contains(*w));
        let lost = won && pattern!(r"(?i)\b(?:defeat(?:ed|ing|s)?|beat(?:ing|s)?|over|against) (?:(?:the|[A-Z][a-z]+|champions?|defending|reigning) ){0,5}$").is_match(&text[..from.start()]);
        let aside = lost || !want.place && ["in", "on", "at", "from"].contains(&cue.trim_start_matches("the "));
        let day = ["Game", "Read", "Season", "Episode", "Part", "Chapter", "Photo", "Image", "Video", "News", "Home"].contains(&shown)
            || MONTHS.contains(&shown) || ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].contains(&shown);
        if shown.len() > 1 && !day {
            // J. K. Rowling, J.K. Rowling and Rowling are one person.
            let full: Vec<String> = shown.split(' ').filter(|w| w.len() > 1 && !w.contains('.')).map(str::to_lowercase).collect();
            let key = if full.is_empty() { shown.to_lowercase() } else { full.join(" ") };
            out.push(Value { key, shown: shown.to_string(), at: from.start(), day: None, size: None, aside });
        }
    };
    for m in word.find_iter(text) {
        let gap = run.last().map_or("", |last| &text[last.end()..m.start()]);
        // "J.K." does not end a sentence.
        let ended = run.last().is_some_and(|last| last.as_str().ends_with('.') && last.as_str().len() > 3 && last.as_str().matches('.').count() == 1);
        if !run.is_empty() && (gap != " " || ended) {
            close(&mut run);
        }
        let upper = m.as_str().starts_with(char::is_uppercase);
        if upper || (!run.is_empty() && JOIN.contains(&m.as_str()) && m.as_str() != "and") {
            run.push(m);
        } else {
            close(&mut run);
        }
    }
    close(&mut run);
    out
}

fn values(want: &Want, proper: &HashSet<String>, text: &str) -> Vec<Value> {
    match want.kind {
        Kind::Date => dates(want, text),
        Kind::Number | Kind::Age => numbers(want, text),
        Kind::Name => names(proper, want, text),
        _ => Vec::new(),
    }
}

pub fn gives(want: &Want, text: &str) -> bool {
    match want.kind {
        Kind::Date => !dates(want, text).is_empty(),
        Kind::Number | Kind::Age => !numbers(want, text).is_empty(),
        _ => false,
    }
}

// Google puts the day a page was posted in front of its text: "Feb 27, 2023 ...".
pub fn posted() -> &'static Regex {
    pattern!(r"^\s*[A-Z][a-z]{2} \d{1,2}, \d{4} (?:\.\.\.|…|·)\s*")
}

// Sales talk, questions and headings are not answers.
pub fn dull(text: &str) -> f64 {
    let end = text.trim_end_matches(['"', '”', ' ']);
    let mut off = 0.0;
    if end.ends_with('?') || text.contains("? ") {
        off += if end.ends_with('?') { 0.8 } else { 0.25 };
    }
    if end.ends_with("...") || end.ends_with('…') {
        off += 0.12;
    } else if !end.ends_with(['.', '!', '?']) && !end.ends_with(".)") {
        off += 0.25;
    }
    if pattern!(r"^(?:This article|This page|This is a list|For other|For the|Not to be confused|In conclusion|To learn|Share|Skip|Image|Photo|Source|Related)\b").is_match(text) {
        off += 0.6;
    }
    if pattern!(r"^(?:Yeah|Hi|Hello|Hey|Thanks|Well|Lol|LOL|Please|Ok|OK|Yep|Nope|Edit|Same)\b|\blol\b").is_match(text) {
        off += 0.4;
    }
    if pattern!(r"(?i)\b(?:stressful|frustrating|overwhelming|confusing|daunting|scary|nightmare|wondering|asking|worst|perhaps)\b").is_match(text) {
        off += 0.4;
    }
    if pattern!(r"(?i)\b(?:several|many|a few|a number of|various) (?:\w+ )?(?:things|factors|reasons|causes|ways|options|considerations|variables)\b|\b(?:common|top|main|possible) (?:reasons|causes)\b|\bshortlist\b|\bdepend(?:s|ing)?\b|\bvar(?:y|ies)\b").is_match(text) {
        off += 0.3;
    }
    if pattern!(r"\b(?:This is a list|List of [a-z]+)\b").is_match(text) {
        off += 0.6;
    }
    // An entry in a list of sources, and its title.
    if pattern!(r#"\((?:[A-Z][a-z]+ \d{1,2}, )?\d{4}\)\. ["“]"#).is_match(text) {
        off += 0.6;
    }
    if text.starts_with(['"', '“']) {
        off += 0.3;
    }
    if !pattern!(r"(?i)\b(?:is|are|was|were|be|has|have|had|do|does|did|can|could|will|would|may|began|sank|won|made|came|took|went|wrote|sang|use|run|press|type|\w{2,}ed|[a-z]{3,}s)\b").is_match(text) {
        off += 0.15;
    }
    if pattern!(r"^(?:Learn|Discover|Explore|Find|Here|In this|Click|Read|Watch|Check|See|Have you|If you|Let's|Let’s|Get|Join|Sign|Subscribe|Looking|Want|Copyright|©|Posted|Updated|Published|By )").is_match(text) {
        off += 0.35;
    }
    if pattern!(r"\b(?:I|I'm|I’m|my|me|we'll|we’ll|cookies|newsletter|subscribe|TIL)\b").is_match(text) {
        off += 0.25;
    }
    // Promises an answer further down.
    if pattern!(r"(?i)\b(?:explains?|explained|below|the following|this (?:article|guide|post|video|page)|find out|here(?:'s| is| are)|read more|learn (?:how|more|about))\b").is_match(text) {
        off += 0.35;
    }
    if text.chars().count() < 25 {
        off += 0.3;
    }
    let words: Vec<&str> = text.split(' ').collect();
    let capital = words.iter().filter(|w| w.starts_with(char::is_uppercase)).count();
    if capital * 10 > words.len() * 6 {
        off += 0.3;
    }
    off
}

struct Line<'a> {
    source: usize,
    text: String,
    url: &'a str,
    fit: f64,
    values: Vec<Value>,
}

#[derive(Default)]
struct Tally<'a> {
    hosts: HashMap<&'a str, f64>,
    shown: HashMap<String, f64>,
    size: Option<(f64, String)>,
}

pub struct Agreed {
    pub fact: Fact,
    // How many sites give the value, 0 when the answer is only a passage.
    pub sites: usize,
    pub clear: bool,
}

fn lines<'a>(want: &Want, terms: &[String], sources: &'a [Source], score: &(dyn Fn(&str) -> f64 + Sync)) -> Vec<Line<'a>> {
    let roots: Vec<&str> = terms.iter().map(|t| t.get(..4).unwrap_or(t)).collect();
    let read = |at: usize, source: &'a Source| {
        let title = score(source.title);
        let mut out = Vec::new();
        for (part, text) in source.texts.iter().enumerate() {
            let mut heading = 0.0;
            let mut left = 0u8;
            for line in posted().replace(text, "").replace(" · ", "\n").lines() {
                let short = line.len() < 120 && !line.ends_with('.');
                if short {
                    heading = score(line);
                    left = 3;
                }
                let lower = line.to_lowercase();
                let about = left > 0 && heading >= 0.8;
                left = if short { left } else { left.saturating_sub(1) };
                if !about && !roots.iter().any(|r| lower.contains(r)) {
                    continue;
                }
                let parts = sentences(line);
                for i in 0..parts.len().min(60) {
                    let pair = parts.get(i + 1).map(|next| format!("{} {next}", parts[i]));
                    for (one, text) in [(true, Some(parts[i].to_string())), (false, pair)] {
                        let Some(text) = text.filter(|t| t.chars().count() <= PASSAGE) else { continue };
                        let own = score(&text);
                        let context = title.max(if about { heading } else { 0.0 }).min(1.0);
                        let fit = 0.75 * own + 0.25 * context.min(own + 0.5) + if about && i == 0 && !short { 0.12 } else { 0.0 };
                        let fit = fit - if one { 0.0 } else { 0.04 } - if part > 0 { 0.0 } else { 0.02 };
                        if fit >= 0.45 {
                            out.push(Line { source: at, text, url: source.url, fit, values: Vec::new() });
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| b.fit.total_cmp(&a.fit));
        out.truncate(60);
        out
    };
    let mut all: Vec<Line> = std::thread::scope(|s| {
        let jobs: Vec<_> = sources.iter().enumerate().map(|(at, source)| s.spawn(move || read(at, source))).collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    });
    let mut upper: HashMap<String, i32> = HashMap::new();
    if want.kind == Kind::Name {
        for line in &all {
            for (i, word) in line.text.split(' ').enumerate() {
                let word = word.trim_matches(|c: char| !c.is_alphanumeric());
                let word = word.strip_suffix("'s").or(word.strip_suffix("’s")).unwrap_or(word);
                if word.starts_with(char::is_uppercase) && i > 0 {
                    *upper.entry(word.to_string()).or_default() += 1;
                } else if word.starts_with(char::is_lowercase) {
                    let mut chars = word.chars();
                    let big: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
                    *upper.entry(big).or_default() -= 1;
                }
            }
        }
    }
    let proper: HashSet<String> = upper.into_iter().filter(|(_, n)| *n > 0).map(|(w, _)| w).collect();
    for line in &mut all {
        line.values = values(want, &proper, &line.text);
    }
    all
}

// "It is out on consoles, but not on PC" gives no date for the PC.
fn left_out(want: &Want, terms: &[String], stem: &dyn Fn(&str) -> Vec<String>, text: &str, at: usize) -> bool {
    if want.route.as_ref().is_some_and(|(from, to)| {
        let text = text.to_lowercase();
        text.contains(&format!("{to} to {from}")) && !text.contains(&format!("{from} to {to}"))
    }) {
        return true;
    }
    let Some(turn) = pattern!(r"(?i)[,;]? \b(?:but|while|whereas|although|though|however)\b").find(text) else { return false };
    let (one, two) = (stem(&text[..turn.start()]), stem(&text[turn.end()..]));
    let (here, there) = if at < turn.start() { (one, two) } else { (two, one) };
    let only = terms.iter().filter(|t| there.contains(t) && !here.contains(t)).count();
    only > 0 && terms.iter().any(|t| here.contains(t))
}

// The first release is not the newest one.
fn debut(want: &Want, text: &str, at: usize) -> f64 {
    let from = text[..at].rfind(". ").map_or(0, |i| i + 2);
    let to = text[at..].find(". ").map_or(text.len(), |i| at + i);
    let near = &text[from..to];
    if want.kind != Kind::Date || !want.first {
        1.0
    } else if pattern!(r"(?i)\b(?:latest|newest|current|currently|most recent|upcoming|updated)\b").is_match(near) {
        0.2
    } else if want.typed.contains("first") && pattern!(r"(?i)\b(?:first|initial|initially|original|originally)\b").is_match(near) {
        2.0
    } else {
        1.0
    }
}

fn undated(text: &str) -> bool {
    pattern!(r"(?i)\b(?:no|not|never|yet to|without)\b.{0,40}\b(?:announced?|confirmed?|revealed|date|news|set)\b|n['’]t (?:\w+ ){0,3}(?:announced?|confirmed?|revealed|given?|have a)\b").is_match(text)
}

fn guess(text: &str) -> bool {
    pattern!(r"(?i)\b(?:could|(?-i:may)|might|expect(?:ed|s)?|rumou?r(?:s|ed)?|estimated?|likely|reported(?:ly)?|aiming|favou?red|if|speculat\w+|predict\w*)\b").is_match(text)
}

// "Milwaukee has never won" names a team that did not win.
fn denied(want: &Want, text: &str) -> f64 {
    let no = want.kind == Kind::Name && pattern!(r"(?i)^no\b|\b(?:never|not|nobody|yet to)\b|n['’]t\b").is_match(text);
    let hopes = pattern!(r"(?i)\b(?:pursu(?:es?|ing|it)|hop(?:es?|ing)|qualif\w+|chas(?:es?|ing)|heading to|bid for)\b");
    if no { 0.7 } else if want.kind == Kind::Name && (guess(text) || hopes.is_match(text)) { 0.4 } else { 0.0 }
}

// A value close to the searched words says more than one further along the sentence.
fn closeness(terms: &[String], stem: &dyn Fn(&str) -> Vec<String>, text: &str, at: usize) -> f64 {
    let here = text[..at].split(' ').count();
    let mut nearest = vec![30; terms.len()];
    for (i, word) in text.split(' ').enumerate() {
        for word in stem(word) {
            if let Some(t) = terms.iter().position(|t| *t == word) {
                nearest[t] = nearest[t].min((i + 1).abs_diff(here));
            }
        }
    }
    nearest.iter().map(|n| 1.0 / (1.0 + *n as f64 / 8.0)).sum::<f64>() / terms.len().max(1) as f64
}

pub fn agreed(
    want: &Want,
    terms: &[String],
    sources: &[Source],
    score: &(dyn Fn(&str) -> f64 + Sync),
    stem: &dyn Fn(&str) -> Vec<String>,
) -> Option<Agreed> {
    let all = lines(want, terms, sources, score);
    let mut tallies: HashMap<String, Tally> = HashMap::new();
    // "The most people", "the price" and "the president" change, so newer pages count for more.
    let now = Day::today().year;
    let fresh: Vec<f64> = sources
        .iter()
        .map(|s| s.texts.iter().filter_map(|t| posted().find(t)?.as_str().split(' ').nth(2)?.parse::<i32>().ok()).max())
        .map(|year| year.map_or(0.9, |year| 1.0 / (1.0 + 0.08 * (now - year).clamp(0, 12) as f64)))
        .collect();
    let most = want.typed.iter().any(|w| MOST.contains(&w.as_str()));
    for line in &all {
        let source = &sources[line.source];
        for value in &line.values {
            if left_out(want, terms, stem, &line.text, value.at) || (most && value.aside) {
                continue;
            }
            let points = line.fit.min(1.2).powi(2)
                * closeness(terms, stem, &line.text, value.at)
                * if source.low { 0.5 } else if source.high { 1.2 } else { 1.0 }
                * if value.aside { 0.2 } else { 1.0 }
                * debut(want, &line.text, value.at)
                // Halo is where Master Chief is from, Steve Downes is who voices him.
                * if want.person && !value.key.contains(' ') { 0.7 } else { 1.0 }
                * if want.kind == Kind::Name && pattern!(r"(?i)\b(?:never|nobody|yet to)\b").is_match(&line.text) { 0.3 } else { 1.0 }
                * fresh[line.source]
                / (1.0 + 0.03 * source.place as f64);
            let tally = tallies.entry(value.key.clone()).or_default();
            let host = tally.hosts.entry(&source.host).or_insert(0.0);
            *host = host.max(points);
            *tally.shown.entry(value.shown.clone()).or_default() += points;
            tally.size = value.size.clone();
        }
    }
    let merged = merge(want, &tallies);
    let total: HashSet<&str> = all.iter().filter(|l| l.fit >= 0.6).map(|l| sources[l.source].host.as_str()).collect();
    let best = pick(want, &tallies, merged).filter(|b| want.kind != Kind::Name || b.sites * 5 >= total.len() * 2);
    let whole = |line: &Line| score(&line.text) >= 1.0;
    let hosts = |says: &dyn Fn(&Line) -> bool| all.iter().filter(|l| says(l)).map(|l| sources[l.source].host.as_str()).collect::<HashSet<_>>().len();
    let open = want.kind == Kind::Date && {
        let none = hosts(&|l| undated(&l.text) && score(&l.text) >= 0.7);
        let some = hosts(&|l| {
            let mut told = l.values.iter().filter(|v| best.as_ref().is_some_and(|b| b.keys.contains(&v.key)));
            whole(l) && !guess(&l.text) && !undated(&l.text) && told.any(|v| !left_out(want, terms, stem, &l.text, v.at))
        });
        none > 1 && none > some
    };
    // The next eclipse somewhere else is no answer: one page must tie the date to every searched word.
    let backed = |b: &Best| {
        all.iter().any(|l| {
            l.values.iter().any(|v| b.keys.contains(&v.key) && !left_out(want, terms, stem, &l.text, v.at))
                && score(&format!("{} {}", sources[l.source].title, l.text)) >= 1.0
        })
    };
    let best = best.filter(|b| !open && (!want.next || backed(b)));
    let mut common: HashMap<String, HashSet<&str>> = HashMap::new();
    let bare = |w: &str| w.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    for line in all.iter().filter(|l| l.fit >= 0.6) {
        for word in line.text.split(' ').map(bare).filter(|w| w.len() > 1 && !PLAIN.contains(&w.as_str()) && !want.typed.contains(w)) {
            common.entry(word).or_default().insert(&sources[line.source].host);
        }
    }
    let shared = |text: &str| {
        let words: HashSet<String> = text.split(' ').map(bare).collect();
        let mut rates: Vec<f64> = words.iter().filter_map(|w| Some((common.get(w)?.len() - 1) as f64 / total.len().max(1) as f64)).collect();
        rates.sort_by(|a, b| b.total_cmp(a));
        rates.iter().take(4).sum::<f64>() / 8.0 + rates.iter().sum::<f64>() / rates.len().max(4) as f64
    };
    let holds = |line: &Line| best.as_ref().is_some_and(|b| line.values.iter().any(|v| b.keys.contains(&v.key)));
    let exact = |line: &Line| best.as_ref().is_some_and(|b| line.values.iter().any(|v| b.proof.contains(&v.shown)));
    let direct = |line: &Line| {
        let Some(best) = &best else { return 0.0 };
        let near = line.values.iter().filter(|v| best.keys.contains(&v.key)).map(|v| closeness(terms, stem, &line.text, v.at)).fold(0.0, f64::max);
        let others = line.values.iter().filter(|v| !best.keys.contains(&v.key)).count();
        0.5 * near - 0.1 * others.min(3) as f64
    };
    let points = |line: &Line| {
        line.fit.min(1.15) + 0.8 * shared(&line.text) - dull(&line.text) + direct(line) + shape(want, terms, stem, &line.text)
            + if holds(line) { 0.6 } else { 0.0 }
            + if exact(line) { 0.2 } else { 0.0 }
            + if open && undated(&line.text) { 0.8 } else { 0.0 }
            + if want.kind == Kind::Meaning && defines(want, &line.text) { 0.4 } else { 0.0 }
            - denied(want, &line.text)
            - if sources[line.source].low { 0.3 } else { 0.0 }
            + if sources[line.source].high { 0.1 } else { 0.0 }
            - 0.01 * sources[line.source].place as f64
            + 0.3 * fresh[line.source]
            - line.text.len() as f64 / 1800.0
    };
    // Without a value the sites agree on, only a sentence that has all the words and some value is an answer:
    // poker has a World Series too.
    let valued = [Kind::Date, Kind::Number, Kind::Name].contains(&want.kind);
    let thing = want.kind == Kind::Name && !want.person && !want.place;
    let told = |line: &Line| line.values.iter().any(|v| !v.aside && !left_out(want, terms, stem, &line.text, v.at));
    let usable = |line: &Line| match &best {
        Some(_) => holds(line),
        None if open => undated(&line.text),
        None => !valued || (score(&line.text) >= 0.79 && (thing || (told(line) && dull(&line.text) < 0.25))),
    };
    let (_, line) = all.iter().filter(|l| usable(l)).map(|l| (points(l), l)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    let start = pattern!(r"^(?:[\s,;:]+|(?:TL;DR|Answer|A):\s+)").find(&line.text).map_or(0, |m| m.end());
    let passage = line.text[start..].trim_end_matches(['…', ' ']).trim_end_matches("...").trim().trim_end_matches([',', ':', ';', '-']);
    let ended = passage.ends_with(['.', '!', '?', ')', '"', '”']);
    let passage = if ended { passage.to_string() } else if line.text.len() - start > passage.len() { format!("{passage} …") } else { format!("{passage}.") };
    let (answer, proof, sites, clear) = match best {
        Some(best) => {
            // 384,000 km above a text that says 238,855 miles would look like two answers.
            let own = line.values.iter().filter(|v| best.keys.contains(&v.key) && want.kind == Kind::Number);
            let lead = own.map(|v| &v.shown).max_by_key(|v| (**v == best.shown, v.len())).unwrap_or(&best.shown);
            (format!("{lead}: {passage}"), best.proof, best.sites, best.clear)
        }
        None => match line.values.iter().find(|v| want.unit == Unit::Price && v.shown.matches(char::is_numeric).count() > 1 && v.shown.contains([' ', '-', '\u{2013}', '\u{2014}'])) {
            Some(range) => (format!("{}: {passage}", range.shown), vec![range.shown.clone()], 1, false),
            None => (passage.clone(), Vec::new(), 0, false),
        },
    };
    Some(Agreed { fact: Fact { answer, url: line.url.to_string(), proof, sure: true, exact: false, quote: passage, settled: false }, sites, clear })
}

// "No, dogs cannot", "To restart it, run", "TCP is ..., while UDP is".
fn shape(want: &Want, terms: &[String], stem: &dyn Fn(&str) -> Vec<String>, text: &str) -> f64 {
    let mut points = 0.0;
    if pattern!(r"^(?:Without|Although|However|But|Therefore|Of course|And|So|Because|Despite|Since|Also|While|Though|Even)\b").is_match(text) {
        points -= 0.15;
    }
    if text.split(' ').take(3).any(|w| stem(w).iter().any(|s| terms.contains(s))) {
        points += 0.12;
    }
    if want.yes_no && pattern!(r"^(?:Yes|No)(?:[,.:;!]| [\x{2013}\x{2014}-])").is_match(text) {
        points += 0.4;
    }
    if want.how_to && pattern!(r"(?i)^(?:use|run|type|press|open|click|you can)\b|\b(?:with|using|run|running|type|press|sudo)\b (?:the )?(?:command )?\S+").is_match(text) {
        points += 0.3;
    }
    // The command itself, such as ":q", "--soft" or "Ctrl + C".
    if want.how_to && pattern!(r"(?:^|\s)[:/][a-z]+!?|\s--?[a-z]+|\b(?:sudo|Ctrl|Alt|Shift|Esc)\b").is_match(text) {
        points += 0.2;
    }
    if want.why && pattern!(r"(?i)\b(?:because|due to|caused by|reasons? (?:is|are|for this)|in order to|helps?|result of)\b").is_match(text) {
        points += 0.25;
    }
    if want.then && pattern!(r"(?i)\b(?:you(?:'ll|’ll| will| must| are| may| still| have to| need)|will be|your responsibility|pays?|responsible|liable|fine[sd]?|penalt(?:y|ies)|suspend(?:ed)?|suspension|lose|jail|results? in|leads? to|causes?)\b").is_match(text) {
        points += 0.3;
    }
    if want.compare && pattern!(r"(?i)\b(?:while|whereas|unlike|but|main difference|key difference)\b").is_match(text) {
        points += 0.3;
    }
    points
}

fn defines(want: &Want, text: &str) -> bool {
    let Some(at) = pattern!(r"(?i)\b(?:is|are|was|were|refers|means|stands)\b").find(text) else { return false };
    let subject = text[..at.start()].to_lowercase();
    let mut words = subject.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    subject.len() < 60 && words.next().is_some_and(|w| want.typed.contains(w) || ["the", "a", "an"].contains(&w))
}

struct Best {
    keys: HashSet<String>,
    shown: String,
    proof: Vec<String>,
    sites: usize,
    clear: bool,
}

type Merged = Vec<(f64, usize, HashSet<String>)>;

// 4.5 and 4.54 billion are one answer, and so are Bell and Alexander Graham Bell.
fn merge(want: &Want, tallies: &HashMap<String, Tally>) -> Merged {
    let mut out: Merged = tallies
        .iter()
        .map(|(key, tally)| {
            let mut keys = HashSet::from([key.clone()]);
            for (other, theirs) in tallies {
                let same = match (&tally.size, &theirs.size) {
                    (Some((a, unit)), Some((b, other))) => unit == other && want.unit != Unit::Price && (a - b).abs() <= if want.unit == Unit::Time && unit == "hour" { 0.1 } else { 0.015 } * a.abs(),
                    _ => want.kind == Kind::Name && key.contains(' ') && key.split(' ').any(|w| w == other),
                };
                if same {
                    keys.insert(other.clone());
                }
            }
            let mut hosts: HashMap<&str, f64> = HashMap::new();
            for key in &keys {
                for (host, points) in &tallies[key].hosts {
                    let most = hosts.entry(host).or_insert(0.0);
                    *most = most.max(*points);
                }
            }
            let own: f64 = tally.hosts.values().sum();
            let sum: f64 = hosts.values().sum();
            // A long name must stand on its own in enough places to speak for the short one.
            let sum = if keys.len() > 1 && want.kind == Kind::Name && own < 0.3 * sum { own } else { sum + 0.01 * own };
            (sum, hosts.len(), keys)
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    out
}

fn pick(want: &Want, tallies: &HashMap<String, Tally>, merged: Merged) -> Option<Best> {
    let (most, _, top) = merged.first()?.clone();
    let mut chosen = merged.first()?.clone();
    if want.kind == Kind::Date && (want.first || want.next) {
        let year = |keys: &HashSet<String>| keys.iter().filter_map(|k| k.parse::<i32>().ok()).min().unwrap_or(i32::MAX);
        chosen = merged.iter().filter(|(points, sites, _)| points * 1.6 >= most && *sites > 1).min_by_key(|(_, _, keys)| year(keys)).cloned().unwrap_or(chosen);
    }
    let (points, sites, keys) = chosen;
    let rival = merged.iter().find(|(_, _, other)| other.is_disjoint(&keys)).map_or(0.0, |(points, _, _)| *points);
    let alone = sites < 2 && points < 0.9;
    let split = match want.kind {
        Kind::Date => false,
        Kind::Name => rival > 0.75 * points,
        _ => rival > 0.85 * points && sites < 3,
    };
    if alone || split || (top != keys && points * 2.0 < most) {
        return None;
    }
    let mut shown: HashMap<&str, f64> = HashMap::new();
    for key in &keys {
        for (text, n) in &tallies[key].shown {
            *shown.entry(text).or_default() += n;
        }
    }
    let mut forms: Vec<(f64, &str)> = shown.into_iter().map(|(text, n)| (n, text)).collect();
    forms.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(a.1)));
    let lead = match want.kind {
        Kind::Date => {
            let year = forms.iter().map(|(n, _)| n).sum::<f64>();
            let exact = forms.iter().find(|(_, t)| t.contains(", ")).filter(|(n, _)| *n > 0.5 && n * 8.0 >= year);
            exact.or_else(|| forms.iter().find(|(_, t)| !t.contains(' ') || t.ends_with(" BC"))).or(forms.first())?.1
        }
        Kind::Name => forms.iter().filter(|(n, _)| n * 3.0 >= forms[0].0).max_by_key(|(_, t)| t.split(' ').count())?.1,
        _ => forms.first()?.1,
    };
    let mut proof = vec![lead.to_string()];
    if want.kind == Kind::Date {
        if let Some(day) = dates(want, lead).first().and_then(|v| v.day) {
            proof.extend(day.spellings());
        }
    } else {
        proof.extend(forms.iter().take(6).map(|(_, t)| t.to_string()));
    }
    let mut seen = HashSet::new();
    proof.retain(|p| seen.insert(p.clone()));
    Some(Best { keys, shown: lead.to_string(), proof, sites, clear: rival * 1.5 < points })
}


#[cfg(test)]
mod tests {
    use super::*;

    fn stem(word: &str) -> Vec<String> {
        word.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(singular).collect()
    }

    fn found(q: &str, texts: &[&str]) -> Option<Agreed> {
        let want = wants(q).unwrap();
        let terms: Vec<String> = stem(q).into_iter().filter(|w| !PLAIN.contains(&w.as_str())).collect();
        let sources: Vec<Source> = texts
            .iter()
            .enumerate()
            .map(|(i, text)| Source { host: format!("{i}.test"), url: "https://x.test/", title: "", texts: vec![text], low: false, high: false, place: i })
            .collect();
        let score = |text: &str| {
            let words = stem(text);
            terms.iter().filter(|t| words.contains(t)).count() as f64 / terms.len() as f64
        };
        agreed(&want, &terms, &sources, &score, &stem)
    }

    #[test]
    fn kinds() {
        for (q, kind) in [
            ("when was the fax machine invented", Kind::Date),
            ("gta 6 release date", Kind::Date),
            ("when is thanksgiving 2026", Kind::Date),
            ("how many ounces in a gallon", Kind::Number),
            ("how much does a ps5 cost", Kind::Number),
            ("eiffel tower height", Kind::Number),
            ("what temperature to cook chicken", Kind::Number),
            ("what port does ssh use", Kind::Number),
            ("who invented the telephone", Kind::Name),
            ("where is mount kilimanjaro", Kind::Name),
            ("what is the largest planet in the solar system", Kind::Name),
            ("longest river in the world", Kind::Name),
            ("what language do they speak in brazil", Kind::Name),
            ("who is linus torvalds", Kind::Meaning),
            ("why is the sky blue", Kind::Text),
            ("how to restart a systemd service", Kind::Text),
            ("can dogs eat grapes", Kind::Text),
            ("what causes thunder", Kind::Text),
        ] {
            assert_eq!(wants(q).map(|w| w.kind), Some(kind), "{q}");
        }
        for q in ["nixos searx settings", "best mechanical keyboard switches", "rust borrow checker e0502", ""] {
            assert!(wants(q).is_none(), "{q}");
        }
    }

    #[test]
    fn sites_agree() {
        let year = found(
            "when was the fax machine invented",
            &["The fax machine was invented in 1964 by Xerox.", "Alexander Bain invented the fax machine in 1843.", "Invented in 1843, the fax machine is old."],
        );
        assert!(year.unwrap().fact.answer.starts_with("1843: "));
        let day = found(
            "when did the titanic sink",
            &["The Titanic did sink on April 15, 1912.", "On 15 April 1912 the Titanic began to sink.", "Titanic: the ship to sink in 1912."],
        );
        assert!(day.unwrap().fact.answer.starts_with("April 15, 1912: "));
        let legs = found("how many legs does a spider have", &["Spiders have eight legs.", "A spider has 8 legs, not 6.", "All spider legs count: 8 legs."]);
        assert!(legs.unwrap().fact.proof.contains(&"8 legs".to_string()));
        let name = found(
            "who invented the telephone",
            &["The telephone was invented by Alexander Graham Bell.", "It was Alexander Graham Bell who invented the telephone.", "Did Bell invent the telephone? Yes, Bell invented it."],
        );
        assert!(name.unwrap().fact.answer.starts_with("Alexander Graham Bell: "));
        let posted = found("when did the thing open", &["Feb 27, 2023 ... The thing is open now.", "Feb 27, 2023 ... Open the thing."]);
        assert!(posted.is_none_or(|p| p.sites == 0));
        assert!(found("who invented the telephone", &[]).is_none());
    }

    #[test]
    fn answers_what_was_asked() {
        let q = "who won the world series 2026";
        let poker = "The 2026 World Series of Poker was the 57th World Series, a festival of poker.";
        assert!(found(q, &[poker]).is_none());
        let won = [
            poker,
            "In 2026 the Milwaukee Brewers won the World Series.",
            "Fans saw how the Milwaukee Brewers won the 2026 World Series, and they beat the Tampa Bay Rays.",
            "By 2025 the Milwaukee Brewers never won the World Series, unlike 2026.",
            "They won the 2026 College World Series. Few saw the 2026 World Series.",
        ];
        let won = found(q, &won).unwrap().fact;
        assert!(won.answer.starts_with("Milwaukee Brewers: ") && !won.quote.contains("never"), "{}", won.answer);

        let q = "when is the next solar eclipse in the us";
        let over = "The next solar eclipse in the US is on April 8, 2024.";
        let ahead = "The next solar eclipse in the US is on August 23, 2944.";
        assert!(found(q, &[over, over, over]).is_none());
        assert!(found(q, &[over, over, ahead, ahead]).unwrap().fact.answer.starts_with("August 23, 2944: "));

        let q = "how long does it take to fly from new york to london";
        let back = "To fly from London to New York does take 8 hours, so long.";
        let there = "To fly from New York to London does take 7h 30min, so long.";
        assert!(found(q, &[back, back, there, there]).unwrap().fact.answer.starts_with("7h 30min: "));

        let q = "when does gta 6 release on pc";
        let consoles = "GTA 6 did release on November 19, 2026, for consoles, but PC players have to wait.";
        let none = "Rockstar has not announced when GTA 6 will release on PC.";
        let open = found(q, &[consoles, none, none, consoles]).unwrap().fact;
        assert!(open.answer.starts_with("Rockstar has not"), "{}", open.answer);
        let dated = "GTA 6 does release on PC on March 4, 2027.";
        assert!(found(q, &[dated, dated, dated, none, none]).unwrap().fact.answer.starts_with("March 4, 2027: "));
    }

    #[test]
    fn reads_values() {
        let read = |q: &str, text: &str| values(&wants(q).unwrap(), &HashSet::new(), text).into_iter().map(|v| v.shown).collect::<Vec<_>>();
        assert_eq!(read("when was it made", "Made 4 July 1776, May 1800, 3500 BC and the 1960s."), ["July 4, 1776", "May 1800", "3500 BC"]);
        assert_eq!(read("when is easter 2027", "Easter 2027 is on March 28th."), ["March 28, 2027"]);
        assert_eq!(read("how many bones are in the body", "Of 206 bones, 32 are teeth."), ["206 bones"]);
        let film = "Evil Eye is a film consisting of the first three episodes of second season of the anime.";
        assert!(read("how many seasons of dan da dan are out", film).is_empty());
        assert_eq!(read("how many dan da dan seasons are there", "There are two full seasons."), ["two full seasons"]);
        assert_eq!(read("how far is the moon", "It is 238,855 miles away and 4.5 billion years old."), ["238,855 miles"]);
        assert_eq!(read("how tall is lebron james", "He is 6 feet 9 inches or 2.06 m, once 6'8\" tall."), ["6 feet 9 inches", "6'8\"", "2.06 m"]);
        assert_eq!(read("how much does a ps5 cost", "It costs $1,099.99 and weighs 9 kg."), ["$1,099.99"]);
        assert_eq!(read("how much is gap insurance", "It is $20 to $400, $5\u{2013}$9 or $700 to buy."), ["$20 to $400", "$5\u{2013}$9", "$700"]);
        assert_eq!(read("how much is a transmission", "It is A$900, $800 AUD or $1,500."), ["$1,500"]);
        for odd in ["", "é 5é ft", "but", ", but é", "$5 to $", "A: ", "TL;DR:", "99999999999999999999 BC", "Jan 99, 2000", "$", "\u{1F600} 5 bones"] {
            for q in ["when was it made", "how far is it", "how much does it cost", "how many bones", "who is the boss"] {
                read(q, odd);
            }
        }
    }
}
