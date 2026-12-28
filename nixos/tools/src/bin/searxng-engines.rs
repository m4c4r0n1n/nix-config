use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    io::Read,
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};

use regex::Regex;
use serde_json::{json, Value};
use tiny_http::{Header, Request, Response, Server};
use tools::{
    agree::{self, Want},
    facts::{self, Kind},
    pages,
};
use url::{form_urlencoded, Url};

const ORIGINS: [&str; 2] = ["http://127.0.0.1:8888", "http://localhost:8888"];
const UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const MAX_QUERY: usize = 4096;
const MAX_BODY: u64 = 64 << 20;
const MAX_RANK: u64 = 4 << 20;
const WORKERS: usize = 16;
const BASES: [&str; 3] = ["yandex", "duckduckgo", "google cse"];
const MODES_URL: &str = "https://hashcat.net/wiki/doku.php?id=example_hashes";
const SHOWN: usize = 8;
const OPENED: usize = 9;
// The ways to write the first date of an answer.
const SPELLINGS: usize = 5;
const PATIENCE: Duration = Duration::from_millis(450);

// Checked first so the usual CTF answers lead the list.
const COMMON: [u32; 41] = [
    0, 1000, 100, 1400, 1700, 3200, 1800, 500, 7400, 1600, 400, 13100, 18200, 5600, 5500, 2100, 10, 20, 110, 120,
    1410, 1420, 1710, 1720, 1100, 300, 200, 3000, 900, 2600, 1300, 10800, 17400, 17600, 6000, 16500, 22000, 7900,
    10000, 124, 34000,
];

enum Fail {
    Input,
    Upstream(String),
}

type Found = Result<Vec<Value>, Fail>;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

fn searxng() -> String {
    env::var("SEARXNG_URL").unwrap_or_else(|_| "http://127.0.0.1:8888".into())
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(18)).user_agent(UA).build())
}

fn body(request: ureq::Request) -> Result<String, Fail> {
    let response = request.call().map_err(|e| Fail::Upstream(e.to_string()))?;
    let mut text = String::new();
    response
        .into_reader()
        .take(MAX_BODY)
        .read_to_string(&mut text)
        .map_err(|e| Fail::Upstream(e.to_string()))?;
    Ok(text)
}

fn fetch_json(request: ureq::Request) -> Result<Value, Fail> {
    serde_json::from_str(&body(request)?).map_err(|e| Fail::Upstream(e.to_string()))
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn result(url: String, title: String, content: String, thumbnail: String) -> Value {
    json!({ "url": url, "title": title, "content": content, "thumbnail": thumbnail })
}

fn encode(value: &str) -> String {
    form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn strip_scheme(query: &str) -> &str {
    let query = query.trim();
    query.strip_prefix("https://").or_else(|| query.strip_prefix("http://")).unwrap_or(query)
}

fn domain(query: &str) -> Option<String> {
    let name = strip_scheme(&query.to_lowercase()).split('/').next().unwrap_or("").to_string();
    let ok = !name.is_empty()
        && name.len() <= 253
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '*' | '_'));
    ok.then_some(name)
}

fn crtsh(params: &HashMap<String, String>) -> Found {
    let name = domain(params.get("q").ok_or(Fail::Input)?).ok_or(Fail::Input)?;
    let rows = fetch_json(
        agent().get("https://crt.sh/").query("q", &format!("%.{name}")).query("output", "json"),
    )?;
    let mut seen: BTreeMap<String, &Value> = BTreeMap::new();
    for row in rows.as_array().into_iter().flatten() {
        for line in text(&row["name_value"]).lines() {
            let line = line.trim().to_lowercase();
            if !line.is_empty() {
                seen.entry(line).or_insert(row);
            }
        }
    }
    Ok(seen
        .into_iter()
        .map(|(name, row)| {
            let issuer_name = text(&row["issuer_name"]);
            let issuer = issuer_name.rsplit("O=").next().unwrap_or("").split(',').next().unwrap_or("");
            let first: String = text(&row["not_before"]).chars().take(10).collect();
            result(
                format!("https://crt.sh/?q={}", encode(&name)),
                name,
                format!("certificate from {issuer}, valid from {first}"),
                String::new(),
            )
        })
        .collect())
}

fn wayback(params: &HashMap<String, String>) -> Found {
    let target = strip_scheme(params.get("q").ok_or(Fail::Input)?).trim_end_matches('/');
    if target.is_empty() || target.len() > 2048 || target.chars().any(char::is_whitespace) {
        return Err(Fail::Input);
    }
    let rows = fetch_json(
        agent()
            .get("https://web.archive.org/cdx/search/cdx")
            .query("url", &format!("{target}/*"))
            .query("output", "json")
            .query("fl", "original,timestamp,statuscode,mimetype")
            .query("collapse", "urlkey")
            .query("limit", "200"),
    )?;
    Ok(rows
        .as_array()
        .into_iter()
        .flatten()
        .skip(1)
        .filter_map(|row| {
            let [original, stamp, status, mime] = [0, 1, 2, 3].map(|i| text(&row[i]));
            if stamp.len() < 8 || !stamp.is_ascii() {
                return None;
            }
            let content = format!("{status} {mime}, archived {}-{}-{}", &stamp[..4], &stamp[4..6], &stamp[6..8]);
            Some(result(format!("https://web.archive.org/web/{stamp}/{original}"), original, content, String::new()))
        })
        .collect())
}

fn page(params: &HashMap<String, String>) -> Result<u32, Fail> {
    match params.get("page").map(String::as_str) {
        None | Some("") => Ok(1),
        Some(n) => n.parse().ok().filter(|n| (1..=50).contains(n)).ok_or(Fail::Input),
    }
}

fn query(params: &HashMap<String, String>) -> Result<&str, Fail> {
    let q = params.get("q").map(|q| q.trim()).unwrap_or("");
    if q.is_empty() || q.len() > MAX_QUERY {
        return Err(Fail::Input);
    }
    Ok(q)
}

fn walmart_price(item: &Value) -> String {
    let mut now = String::new();
    let mut was = String::new();
    let lines = item["priceInfo"]["priceDetails"]["priceLines"].as_array();
    for value in lines.into_iter().flatten().flat_map(|line| line["values"].as_array().into_iter().flatten()) {
        match value["key"].as_str() {
            Some("PRICE") if now.is_empty() => now = text(&value["value"]),
            Some("WAS_PRICE") => was = text(&value["value"]),
            _ => {}
        }
    }
    if now.is_empty() {
        now = text(&item["price"]);
    }
    match (now.is_empty(), was.is_empty()) {
        (true, _) => String::new(),
        (false, true) => format!("${now}"),
        (false, false) => format!("${now} (was ${was})"),
    }
}

fn walmart(params: &HashMap<String, String>) -> Found {
    static DATA: OnceLock<Regex> = OnceLock::new();
    let q = query(params)?;
    let page = page(params)?;
    let mut request = agent()
        .get("https://www.walmart.com/search")
        .query("q", q)
        .set("Accept-Language", "en-US,en;q=0.9")
        .set("Accept", "text/html,application/xhtml+xml");
    if page > 1 {
        request = request.query("page", &page.to_string());
    }
    let html = body(request)?;
    let data = DATA.get_or_init(|| re(r#"(?s)<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#));
    let Some(found) = data.captures(&html) else {
        return Ok(Vec::new());
    };
    let data: Value = serde_json::from_str(&found[1]).map_err(|e| Fail::Upstream(e.to_string()))?;
    let stacks = &data["props"]["pageProps"]["initialData"]["searchResult"]["itemStacks"];
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for item in stacks.as_array().into_iter().flatten().flat_map(|s| s["items"].as_array().into_iter().flatten()) {
        let (Some(path), Some(name)) = (item["canonicalUrl"].as_str(), item["name"].as_str()) else {
            continue;
        };
        if item["__typename"] != "Product" || path.is_empty() || name.is_empty() {
            continue;
        }
        let url = format!("https://www.walmart.com{}", path.split('?').next().unwrap_or(""));
        if !seen.insert(url.clone()) {
            continue;
        }
        let mut info = vec!["Walmart".to_string()];
        if item["averageRating"].as_f64().is_some_and(|r| r > 0.0) {
            let rating = text(&item["averageRating"]);
            let reviews = text(&item["numberOfReviews"]);
            info.push(format!("{rating}/5 ({} reviews)", if reviews.is_empty() { "0" } else { &reviews }));
        }
        if let Some(seller) = item["sellerName"].as_str().filter(|s| !s.is_empty()) {
            info.push(format!("sold by {seller}"));
        }
        let thumbnail = text(&item["imageInfo"]["thumbnailUrl"]);
        results.push(product(url, name.to_string(), walmart_price(item), info, thumbnail));
    }
    Ok(results)
}

fn product(url: String, title: String, price: String, info: Vec<String>, thumbnail: String) -> Value {
    let content = std::iter::once(price.clone()).filter(|p| !p.is_empty()).chain(info).collect::<Vec<_>>().join(" · ");
    let mut found = result(url, title, content, thumbnail);
    found["price"] = json!(price);
    found
}

fn price_value(price: &str) -> Option<f64> {
    let digits: String = price
        .split('$')
        .nth(1)?
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        .filter(|c| *c != ',')
        .collect();
    digits.parse().ok().filter(|p: &f64| *p > 0.0)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let digits = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            let ordinal = matches!(&w[digits.len()..], "st" | "nd" | "rd" | "th");
            if ordinal && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) { digits.to_string() } else { w.to_string() }
        })
        .collect()
}

fn has_all(title: &str, terms: &[String]) -> bool {
    let title = words(title);
    let joined = title.concat();
    let short = |t: &str| {
        let letters = t.trim_end_matches(|c: char| c.is_ascii_digit());
        let number = &t[letters.len()..];
        !letters.is_empty()
            && !number.is_empty()
            && letters.chars().all(|c| c.is_ascii_alphabetic())
            && title.iter().any(|w| w == number)
            && title.iter().any(|w| w.starts_with(&letters[..1]))
    };
    terms.iter().all(|t| title.contains(t) || (t.len() >= 4 && joined.contains(t.as_str())) || short(t))
}

// Like Google Shopping sorted by price: real matches cheapest first. A match has a picture, every
// search word in its title, and costs at least 30% of the median match, which keeps cheap accessories
// (cases, cables, stickers) from burying the thing that was searched for.
fn by_price(q: &str, found: Vec<Value>) -> Vec<Value> {
    let terms = words(q);
    let mut matched = Vec::new();
    let mut rest = Vec::new();
    for item in found {
        let price = price_value(&text(&item["price"]));
        match price {
            Some(price) if !text(&item["thumbnail"]).is_empty() && has_all(&text(&item["title"]), &terms) => matched.push((price, item)),
            _ => rest.push(item),
        }
    }
    let mut prices: Vec<f64> = matched.iter().map(|(p, _)| *p).collect();
    prices.sort_by(f64::total_cmp);
    let floor = prices.get(prices.len() / 2).map_or(0.0, |median| median * 0.3);
    let (mut cheap_first, too_cheap): (Vec<_>, Vec<_>) = matched.into_iter().partition(|(p, _)| *p >= floor);
    cheap_first.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Value> = cheap_first.into_iter().map(|(_, item)| item).collect();
    out.extend(too_cheap.into_iter().map(|(_, item)| item));
    let (priced, unpriced): (Vec<_>, Vec<_>) = rest.into_iter().partition(|item| price_value(&text(&item["price"])).is_some());
    out.extend(priced);
    out.extend(unpriced);
    out
}

fn interleave(lists: Vec<Vec<Value>>) -> Vec<Value> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    (0..longest).flat_map(|i| lists.iter().filter_map(move |list| list.get(i).cloned())).collect()
}

fn shopping(params: &HashMap<String, String>) -> Found {
    let q = query(params)?;
    let page = page(params)?;
    let first = page == 1;
    let stores = |base: &str| {
        let mut p = params.clone();
        p.insert("base".into(), base.into());
        site(&p).unwrap_or_default()
    };
    let (walmart, bing, yandex) = thread::scope(|s| {
        let walmart = s.spawn(|| walmart(params).unwrap_or_default());
        let bing = s.spawn(|| if first { bing_shopping(params).unwrap_or_default() } else { Vec::new() });
        let yandex = s.spawn(|| if first { stores("yandex") } else { Vec::new() });
        let join = |h: thread::ScopedJoinHandle<Vec<Value>>| h.join().unwrap_or_default();
        (join(walmart), join(bing), join(yandex))
    });
    let mut seen = HashSet::new();
    let mut all = by_price(q, interleave(vec![bing, walmart]));
    all.extend(yandex);
    all.retain(|item| seen.insert(text(&item["url"])));
    Ok(all)
}

// DuckDuckGo and Yahoo show Bing's list, so together they count as one opinion.
const BING: [&str; 4] = ["bing", "duckduckgo", "duckduckgo web", "yahoo"];
const FILLER: [&str; 40] = [
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "did", "do", "does", "for", "from", "had", "has", "have",
    "how", "i", "in", "is", "it", "my", "of", "on", "or", "that", "the", "this", "to", "was", "were", "what", "when",
    "where", "which", "who", "why", "with", "you",
];
// Words for the same thing count as one word, in the search and on the page.
const ALIKE: [(&str, &[&str]); 14] = [
    ("release", &["launch", "premiere", "debut"]),
    ("write", &["wrote", "written", "writer", "author"]),
    ("direct", &["director"]),
    ("create", &["creator"]),
    ("found", &["founder"]),
    ("invent", &["inventor"]),
    ("tall", &["height", "high", "elevation"]),
    ("long", &["length"]),
    ("deep", &["depth"]),
    ("weigh", &["weight", "heavy"]),
    ("die", &["died", "death", "dead"]),
    ("born", &["birth", "birthday"]),
    ("people", &["populous", "population", "populated", "populate"]),
    ("win", &["won", "winner", "champion", "championship"]),
];
const STATES: [(&str, &str); 50] = [
    ("AL", "alabama"), ("AK", "alaska"), ("AZ", "arizona"), ("AR", "arkansas"), ("CA", "california"),
    ("CO", "colorado"), ("CT", "connecticut"), ("DE", "delaware"), ("FL", "florida"), ("GA", "georgia"),
    ("HI", "hawaii"), ("ID", "idaho"), ("IL", "illinois"), ("IN", "indiana"), ("IA", "iowa"), ("KS", "kansas"),
    ("KY", "kentucky"), ("LA", "louisiana"), ("ME", "maine"), ("MD", "maryland"), ("MA", "massachusetts"),
    ("MI", "michigan"), ("MN", "minnesota"), ("MS", "mississippi"), ("MO", "missouri"), ("MT", "montana"),
    ("NE", "nebraska"), ("NV", "nevada"), ("NH", "new hampshire"), ("NJ", "new jersey"), ("NM", "new mexico"),
    ("NY", "new york"), ("NC", "north carolina"), ("ND", "north dakota"), ("OH", "ohio"), ("OK", "oklahoma"),
    ("OR", "oregon"), ("PA", "pennsylvania"), ("RI", "rhode island"), ("SC", "south carolina"),
    ("SD", "south dakota"), ("TN", "tennessee"), ("TX", "texas"), ("UT", "utah"), ("VT", "vermont"),
    ("VA", "virginia"), ("WA", "washington"), ("WV", "west virginia"), ("WI", "wisconsin"), ("WY", "wyoming"),
];

fn stem(word: String) -> String {
    if word.len() < 4 || !word.is_ascii() || word.ends_with("ss") || word.ends_with("us") || word.ends_with("is") {
        return word;
    }
    if ["tches", "nches", "rches", "shes", "xes", "sses"].iter().any(|end| word.ends_with(end)) {
        return word[..word.len() - 2].to_string();
    }
    match word.strip_suffix("ies") {
        Some(root) if root.len() > 2 => format!("{root}y"),
        _ => word.strip_suffix('s').map(str::to_string).unwrap_or(word),
    }
}

// "borrowing" and "borrowed" are "borrow", "released" is "release", "running" is "run".
fn base(word: String) -> String {
    let root = match (word.strip_suffix("ing"), word.strip_suffix("ed")) {
        (Some(root), _) if root.len() >= 3 && word.is_ascii() => root,
        (_, Some(root)) if root.len() >= 3 && word.is_ascii() && !root.ends_with('e') => root,
        _ => return word,
    };
    let tail = &root.as_bytes()[root.len() - 2..];
    if tail[0] == tail[1] && !b"lsz".contains(&tail[1]) {
        return root[..root.len() - 1].to_string();
    }
    let silent = ["at", "v", "z", "c", "u", "yp", "ang", "ag", "as", "os", "us", "ir"].iter().any(|end| root.ends_with(end));
    if silent && (!root.ends_with("eat") || root == "creat") { format!("{root}e") } else { root.to_string() }
}

// "the us", "U.S." and "United States" are one country.
fn one_country(text: &str) -> Cow<'_, str> {
    static USA: OnceLock<Regex> = OnceLock::new();
    let usa = USA.get_or_init(|| re(r"\bU\.S\.(?:A\.)?|\b(?:(?i:united states)(?: of America)?|USA?|usa|(?i:the|in) us)\b"));
    usa.replace_all(text, " usa ")
}

fn stems(text: &str) -> Vec<String> {
    static OWNER: OnceLock<Regex> = OnceLock::new();
    static WAR: OnceLock<Regex> = OnceLock::new();
    let text = OWNER.get_or_init(|| re(r"['’]s\b")).replace_all(text, "");
    let war = WAR.get_or_init(|| re(r"(?i)\b(?:world war|ww) ?(?:(ii|2|two)|i|1|one)\b|\b(?:first|(second)) world war\b"));
    let text = war.replace_all(&text, |c: &regex::Captures| if c.get(1).or(c.get(2)).is_some() { "ww2" } else { "ww1" });
    let text = one_country(&text);
    let mut out: Vec<String> = Vec::new();
    for word in words(&text) {
        if word == "out" && out.last().is_some_and(|w| ["come", "came"].contains(&w.as_str())) {
            out.pop();
            out.push("release".into());
            continue;
        }
        let word = if word == "coming" { "come".into() } else { base(stem(word)) };
        out.push(ALIKE.iter().find(|(_, same)| same.contains(&word.as_str())).map_or(word, |(name, _)| name.to_string()));
    }
    out
}

// "Greenville, SC" also counts as South Carolina, and the other way round.
fn with_states(text: &str) -> Vec<String> {
    static CODE: OnceLock<Regex> = OnceLock::new();
    let code = CODE.get_or_init(|| re(r"\b([A-Z])\.?([A-Z])\b"));
    let mut out = stems(text);
    let codes: HashSet<String> = code.captures_iter(text).map(|c| format!("{}{}", &c[1], &c[2])).collect();
    let plain = format!(" {} ", words(text).join(" "));
    for (short, name) in STATES {
        if codes.contains(short) {
            out.push(String::new());
            out.extend(stems(name));
        } else if plain.contains(&format!(" {name} ")) {
            out.push(short.to_lowercase());
        }
    }
    out
}

fn search_terms(q: &str) -> Vec<String> {
    let typed = q
        .split_whitespace()
        .filter(|w| !w.starts_with(['-', '!', ':']) && !["site:", "filetype:", "inurl:", "intitle:"].iter().any(|op| w.starts_with(op)))
        .collect::<Vec<_>>()
        .join(" ");
    let typed = one_country(&typed).into_owned();
    let filler = |w: &&str| !FILLER.contains(&w.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()));
    let useful = stems(&typed.split_whitespace().filter(filler).collect::<Vec<_>>().join(" "));
    let dated = facts::ask(&typed).is_some_and(|a| a.kind == Kind::Date);
    let counted = typed.to_lowercase().starts_with("how ");
    let extra = |w: &str| {
        (dated && ["first", "original", "originally", "year", "date", "day"].contains(&w))
            || (counted && ["many", "much", "need", "take"].contains(&w))
    };
    let mut seen = HashSet::new();
    let mut terms: Vec<String> = useful.into_iter().filter(|w| !extra(w)).collect();
    if terms.is_empty() {
        terms = stems(&typed);
    }
    terms.retain(|t| seen.insert(t.clone()));
    terms.truncate(32);
    terms
}

fn trust(engines: &Value, weights: &Value) -> f64 {
    let mut votes: HashMap<&str, f64> = HashMap::new();
    for engine in engines.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let source = if BING.contains(&engine) { "bing" } else { engine };
        let weight = weights[engine].as_f64().unwrap_or(1.0);
        let vote = votes.entry(source).or_insert(0.0);
        *vote = vote.max(weight);
    }
    votes.values().sum()
}

// How much of the search a piece of text covers, with a bonus when it holds the kind of value asked for.
fn covers(want: Option<&Want>, terms: &[String], text: &str) -> f64 {
    if terms.is_empty() || text.is_empty() {
        return 0.0;
    }
    let found = with_states(text);
    let hits = terms.iter().filter(|t| found.contains(t)).count() as f64;
    if hits == 0.0 {
        return 0.0;
    }
    let near = terms.windows(2).filter(|p| found.windows(2).any(|w| w == *p)).count() as f64;
    let value = if want.is_some_and(|w| agree::gives(w, text)) { 0.25 } else { 0.0 };
    (hits + 0.15 * near) / terms.len() as f64 + value
}

// The text of the engines or a piece of the page itself, whichever has more of the searched words and the answer.
fn preview(want: Option<&Want>, terms: &[String], proof: &[String], result: &Value, page: Option<&str>) -> String {
    let exact = &proof[..proof.len().min(SPELLINGS)];
    let score = |text: &str| {
        covers(want, terms, text) + if has_proof(text, exact) { 0.8 } else if has_proof(text, proof) { 0.6 } else { 0.0 }
    };
    let texts = result["texts"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let mut best = (-1.0, String::new());
    for text in texts.chain(result["content"].as_str()) {
        let score = score(text) - 0.3 * agree::dull(text).min(0.5);
        if score > best.0 || (score == best.0 && text.len() > best.1.len()) {
            best = (score, text.to_string());
        }
    }
    if let Some(page) = page {
        let read = |text: &str| score(text) - 0.4 * agree::dull(text);
        let found = facts::passage(page, read);
        if !found.is_empty() && read(&found) > best.0 + 0.05 {
            return found;
        }
    }
    best.1
}

fn wiki(params: &HashMap<String, String>) -> Found {
    let q = query(params)?;
    if facts::ask(q).is_none() {
        return Ok(Vec::new());
    }
    let terms = search_terms(q);
    let want = agree::wants(q);
    let Some(found) = facts::lookup(q, |s| covers(want.as_ref(), &terms, s)) else {
        return Ok(Vec::new());
    };
    Ok(found
        .pages
        .iter()
        .filter(|p| p.url.starts_with(facts::TVMAZE_PAGES) || covers(None, &terms, &format!("{} {}", p.title, p.passage)) >= 0.6)
        .map(|p| result(p.url.clone(), p.title.clone(), p.passage.clone(), String::new()))
        .collect())
}

fn even(text: &str) -> String {
    static NTH: OnceLock<Regex> = OnceLock::new();
    let nth = NTH.get_or_init(|| re(r"(\d)(?:st|nd|rd|th)\b"));
    nth.replace_all(&text.to_lowercase().replace(',', ""), "$1").into_owned()
}

fn has_proof(text: &str, proof: &[String]) -> bool {
    if proof.is_empty() {
        return false;
    }
    let text = even(text);
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    proof.iter().map(|p| even(p)).filter(|p| !p.is_empty()).any(|p| {
        text.match_indices(&p).any(|(at, _)| edge(text[..at].chars().next_back()) && edge(text[at + p.len()..].chars().next()))
    })
}

// What the sites agree on, or the fact from Wikidata when it says the same or the sites say nothing clear.
// A name with two meanings gets both facts when neither is clearly meant.
fn answer(
    known: &[facts::Fact],
    want: &Want,
    terms: &[String],
    weights: &Value,
    results: &[Value],
    sources: &[agree::Source],
) -> Vec<facts::Fact> {
    let settled: Vec<facts::Fact> = known.iter().filter(|f| f.settled).cloned().collect();
    if !settled.is_empty() {
        return settled;
    }
    let place = |url: &str| {
        let same = |r: &&Value| r["url"].as_str().is_some_and(|u| u.replace('\'', "%27") == url);
        results.iter().filter(same).map(|r| trust(&r["engines"], weights) / (1.0 + first_place(r))).fold(0.0, f64::max)
    };
    let mut all: Vec<(usize, f64, facts::Fact)> = Vec::new();
    for fact in known.iter().filter(|f| agree::fits(want, f)) {
        let votes = if want.kind == Kind::Meaning {
            0
        } else {
            sources.iter().filter(|s| s.texts.iter().any(|t| has_proof(t, &fact.proof))).count()
        };
        if fact.sure || votes > 1 {
            all.push((votes, place(&fact.url), fact.clone()));
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
    // A remake is often mentioned on as many pages as the original, whose name is the one that was typed.
    let most = all.first().map_or(0, |(votes, _, _)| *votes);
    if let Some(at) = all.iter().position(|(votes, _, f)| f.exact && *votes > 0 && votes * 2 >= most) {
        let named = all.remove(at);
        all.insert(0, named);
    }
    let votes = all.first().map_or(0, |(votes, _, _)| *votes);
    let both = matches!(&all[..], [(first, _, a), (second, _, b), ..] if a.exact && b.exact && second * 2 >= *first);
    all.truncate(if both { 2 } else { 1 });
    let facts: Vec<facts::Fact> = all.into_iter().map(|(_, _, fact)| fact).collect();
    if want.kind == Kind::Meaning && !facts.is_empty() {
        return facts;
    }
    let Some(found) = agree::agreed(want, terms, sources, &|s| covers(None, terms, s), &stems) else {
        return facts;
    };
    let same = |f: &facts::Fact| f.proof.iter().any(|p| has_proof(p, &found.fact.proof)) || found.fact.proof.iter().any(|p| has_proof(p, &f.proof));
    let full = |f: &facts::Fact| match want.kind {
        Kind::Date => f.proof.len() >= found.fact.proof.len().min(5),
        Kind::Name => f.proof.len() < 4,
        _ => true,
    };
    // The date the pages agree on can be that of the remake.
    let other = known.iter().any(|f| !f.exact && same(f));
    match facts.first() {
        Some(fact) if fact.exact && votes > 0 && other => facts,
        Some(fact) if votes > 0 && same(fact) && full(fact) => facts,
        Some(_) if found.sites == 0 || (votes > found.sites && !found.clear) => facts,
        _ => vec![found.fact],
    }
}

fn first_place(result: &Value) -> f64 {
    result["positions"].as_array().into_iter().flatten().filter_map(Value::as_f64).fold(100.0, f64::min).max(1.0)
}

// Old Google style: a page that has all the words beats a popular page that skips some, words that few
// results have count for more, and words next to each other in the search should be next to each other on the page.
fn rank(q: &str, weights: &Value, results: &[Value], texts: &[String], proof: &[String]) -> Vec<f64> {
    let terms = search_terms(q);
    let want = agree::wants(q);
    let typed = words(q).concat();
    let pages: Vec<(Vec<String>, Vec<String>)> = results
        .iter()
        .zip(texts)
        .map(|(r, t)| {
            let url = text(&r["url"]);
            let rest = format!("{t} \n {}", strip_scheme(&url));
            (with_states(&text(&r["title"])), with_states(&rest))
        })
        .collect();
    // "South Carolina" is one place, so its two words share one vote.
    let mut share = vec![1.0; terms.len()];
    for (_, name) in STATES {
        let name = stems(name);
        if let Some(at) = terms.windows(name.len()).position(|w| w == name) {
            share[at..at + name.len()].fill(1.0 / name.len() as f64);
        }
    }
    let rarity: Vec<f64> = terms
        .iter()
        .zip(&share)
        .map(|(t, share)| match pages.iter().filter(|(title, rest)| title.contains(t) || rest.contains(t)).count() {
            0 => 0.0,
            found => share * (1.0 + 0.5 * (pages.len() as f64 / found as f64).ln()),
        })
        .collect();
    let total: f64 = rarity.iter().sum();
    let mut full = 0;
    let mut scored: Vec<(f64, f64)> = results
        .iter()
        .zip(texts)
        .zip(&pages)
        .map(|((result, shown), (title, rest))| {
            let mut relevance = 1.0;
            let mut visible = 1.0;
            if total > 0.0 {
                let hits: f64 = terms
                    .iter()
                    .zip(&rarity)
                    .map(|(t, w)| if title.contains(t) { *w } else if rest.contains(t) { 0.8 * w } else { 0.0 })
                    .sum();
                relevance = hits / total;
                let found = with_states(shown);
                visible = terms.iter().zip(&rarity).filter(|(t, _)| found.contains(t)).map(|(_, w)| w).sum::<f64>() / total;
                full += usize::from(relevance >= 0.7);
                if terms.len() > 1 {
                    let near = terms.windows(2).filter(|p| title.windows(2).chain(rest.windows(2)).any(|w| w == *p)).count();
                    relevance = 0.85 * relevance + 0.15 * near as f64 / (terms.len() - 1) as f64;
                }
            }
            let best = first_place(result);
            let site = site_name(&text(&result["url"]));
            let named = if site.as_ref().is_some_and(|n| *n == typed) { 1.5 } else { 1.0 };
            let asked = site.is_some_and(|n| typed.contains(&n));
            let page = [text(&result["title"]), shown.clone()];
            let answers = if page.iter().any(|t| has_proof(t, proof)) {
                2.5
            } else if want.as_ref().is_some_and(|w| page.iter().any(|t| agree::gives(w, t))) {
                1.6
            } else {
                1.0
            };
            let host = match result["priority"].as_str() {
                Some("high") => 1.25,
                Some("low") if !asked => 0.4,
                _ => 1.0,
            };
            let score = trust(&result["engines"], weights) * relevance.powi(3) * (0.4 + 0.6 * visible) * host * named * answers;
            (score / (10.0 + best), relevance)
        })
        .collect();
    // With enough pages that have the words, the ones that skip most of them are left out.
    if full >= 10 {
        scored.iter_mut().filter(|(_, relevance)| *relevance < 0.4).for_each(|(score, _)| *score = 0.0);
    }
    scored.into_iter().map(|(score, _)| score).collect()
}

// "home depot" is a search for homedepot.com.
fn site_name(url: &str) -> Option<String> {
    let host = Url::parse(url).ok()?.host_str()?.to_string();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    host.split_once('.').map(|(name, _)| name.replace('-', ""))
}

fn rank_request(request: &mut Request) -> Result<Value, Fail> {
    let mut raw = Vec::new();
    request.as_reader().take(MAX_RANK + 1).read_to_end(&mut raw).map_err(|_| Fail::Input)?;
    if raw.len() as u64 > MAX_RANK {
        return Err(Fail::Input);
    }
    rank_body(&raw)
}

fn rank_body(raw: &[u8]) -> Result<Value, Fail> {
    let data: Value = serde_json::from_slice(raw).map_err(|_| Fail::Input)?;
    let q = data["q"].as_str().filter(|q| q.len() <= MAX_QUERY).ok_or(Fail::Input)?;
    let results = data["results"].as_array().filter(|r| r.len() <= 1000).ok_or(Fail::Input)?;
    let weights = &data["weights"];
    let terms = search_terms(q);
    let want = agree::wants(q);
    let url = |r: &'_ Value| text(&r["url"]);
    let urls: Vec<String> = results.iter().map(url).collect();
    let show = |proof: &[String], open: &HashMap<String, Arc<str>>| {
        let one = |(r, url): (&Value, &String)| preview(want.as_ref(), &terms, proof, r, open.get(url).map(|p| &**p));
        thread::scope(|s| {
            let jobs: Vec<_> = results.iter().zip(&urls).map(|pair| s.spawn(move || one(pair))).collect();
            jobs.into_iter().map(|job| job.join().unwrap_or_default()).collect::<Vec<String>>()
        })
    };
    let texts = show(&[], &HashMap::new());
    let scores = rank(q, weights, results, &texts, &[]);
    let mut order: Vec<usize> = (0..results.len()).filter(|i| scores[*i] > 0.0).collect();
    order.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
    let mut open = HashMap::new();
    if data["open"] == true {
        let top: Vec<&str> = order.iter().take(OPENED).map(|i| urls[*i].as_str()).collect();
        pages::open(top.iter().copied());
        open = pages::read(&top, PATIENCE);
        let rest: Vec<&str> = urls.iter().map(String::as_str).collect();
        open.extend(pages::read(&rest, Duration::ZERO));
    }
    let titles: Vec<String> = results.iter().map(|r| text(&r["title"])).collect();
    let sources: Vec<agree::Source> = order
        .iter()
        .take(30)
        .enumerate()
        .filter_map(|(place, &i)| {
            let mut texts: Vec<&str> = results[i]["texts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            texts.extend(results[i]["content"].as_str().filter(|_| texts.is_empty()));
            texts.extend(open.get(&urls[i]).map(|p| &**p));
            Some(agree::Source {
                host: Url::parse(&urls[i]).ok()?.host_str()?.to_string(),
                url: &urls[i],
                title: &titles[i],
                texts,
                low: results[i]["priority"] == "low",
                high: results[i]["priority"] == "high",
                place,
            })
        })
        .collect();
    let known = facts::known(q);
    let known = known.as_ref().map_or(&[][..], |k| &k.facts);
    let found = want.as_ref().map(|w| answer(known, w, &terms, weights, results, &sources)).unwrap_or_default();
    let mut proof: Vec<String> = found.iter().flat_map(|f| f.proof.clone()).collect();
    // A page that has only the year still has the answer.
    if want.as_ref().is_some_and(|w| w.kind == Kind::Date) && proof.len() >= SPELLINGS {
        proof.extend(proof[0].rsplit(' ').next().map(str::to_string));
    }
    let mut texts = if proof.is_empty() && open.is_empty() { texts } else { show(&proof, &open) };
    let from = found.iter().filter(|f| !f.quote.is_empty()).find_map(|f| Some((urls.iter().position(|u| *u == f.url)?, f)));
    if let Some((at, fact)) = from {
        texts[at] = fact.quote.clone();
    }
    let mut scores = rank(q, weights, results, &texts, &proof);
    // The first result always has the answer in its own text.
    let most = scores.iter().copied().fold(0.0, f64::max);
    let exact = &proof[..proof.len().min(SPELLINGS)];
    let shows = (0..results.len()).filter(|i| scores[*i] > 0.0 && has_proof(&texts[*i], &proof));
    let better = |i: &usize| (has_proof(&texts[*i], exact), scores[*i]);
    if let Some(first) = from.map(|(at, _)| at).or_else(|| shows.max_by(|a, b| better(a).partial_cmp(&better(b)).unwrap())) {
        scores[first] = most * 1.01;
    }
    let answers: Vec<Value> = found.iter().map(|f| json!({ "answer": f.answer, "url": f.url })).collect();
    Ok(json!({ "scores": scores, "texts": texts, "answers": answers, "bold": bold(&terms, &proof, &texts) }))
}

// The words to print in bold: other forms of the searched words, and the answer.
fn bold(terms: &[String], proof: &[String], texts: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let useful = |w: &str| !FILLER.contains(&w.to_lowercase().as_str()) && (w.len() > 1 || w.chars().all(char::is_numeric)) && !w.is_empty();
    let trim = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let answer = proof.iter().take(8).flat_map(|p| p.split_whitespace()).map(trim);
    let forms = texts.iter().flat_map(|t| t.split(|c: char| !c.is_alphanumeric())).filter(|w| w.len() > 2).map(str::to_string);
    let forms: Vec<String> = forms.filter(|w| seen.insert(w.to_lowercase())).collect::<Vec<_>>();
    let forms = forms.into_iter().filter(|w| stems(w).iter().any(|s| terms.contains(s)));
    let mut out: Vec<String> = answer.chain(forms).filter(|w| useful(w)).collect();
    let mut once = HashSet::new();
    out.retain(|w| once.insert(w.to_lowercase()));
    out.truncate(60);
    out
}

// Engines finish one by one, so the pages of the quick ones are already open when the slow ones are done.
fn open_request(request: &mut Request) -> Result<(), Fail> {
    let mut raw = Vec::new();
    request.as_reader().take(MAX_RANK + 1).read_to_end(&mut raw).map_err(|_| Fail::Input)?;
    let urls: Vec<String> = serde_json::from_slice(&raw).map_err(|_| Fail::Input)?;
    pages::open(urls.iter().take(5).map(String::as_str));
    Ok(())
}

fn valid_site(site: &str) -> bool {
    let (host, path) = site.split_once('/').unwrap_or((site, ""));
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
        && path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '~' | '/'))
}

fn sites(params: &HashMap<String, String>) -> Result<Vec<String>, Fail> {
    let list: Vec<String> = params.get("sites").ok_or(Fail::Input)?.split(',').map(String::from).collect();
    if list.is_empty() || list.len() > 32 || !list.iter().all(|s| valid_site(s)) {
        return Err(Fail::Input);
    }
    Ok(list)
}

fn on_site(url: &str, sites: &[String]) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let path = parsed.path().trim_start_matches('/');
    sites.iter().any(|site| {
        let (domain, prefix) = site.split_once('/').unwrap_or((site, ""));
        (host == domain || host.ends_with(&format!(".{domain}"))) && path.starts_with(prefix)
    })
}

fn limited(q: &str, base: &str, sites: &[String]) -> String {
    if let [site] = sites {
        return format!("{q} site:{site}");
    }
    let joiner = if base == "yandex" { " | " } else { " OR " };
    let list: Vec<String> = sites.iter().map(|s| format!("site:{s}")).collect();
    format!("{q} ({})", list.join(joiner))
}

fn site(params: &HashMap<String, String>) -> Found {
    let q = query(params)?;
    let base = params.get("base").map(String::as_str).filter(|b| BASES.contains(b)).ok_or(Fail::Input)?;
    let sites = sites(params)?;
    let lang = params.get("lang").map(String::as_str).unwrap_or("all");
    if !lang.chars().all(|c| c.is_ascii_alphabetic() || c == '-') || lang.len() > 8 {
        return Err(Fail::Input);
    }
    let data = fetch_json(
        agent()
            .get(&format!("{}/search", searxng()))
            .timeout(Duration::from_secs(8))
            .query("q", &limited(q, base, &sites))
            .query("format", "json")
            .query("engines", base)
            .query("language", lang)
            .query("safesearch", "0"),
    )?;
    Ok(data["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let url = r["url"].as_str()?;
            on_site(url, &sites).then(|| {
                result(url.to_string(), text(&r["title"]), text(&r["content"]), text(&r["thumbnail"]))
            })
        })
        .collect())
}

// Bing's own links answer with an empty page once SearXNG has cleaned them, but the data at the end of its page
// has the address at the store for each offer.
fn store_links(html: &str) -> HashMap<&str, String> {
    static PATTERNS: OnceLock<[Regex; 2]> = OnceLock::new();
    let [url, id] = PATTERNS.get_or_init(|| [re(r"^\\u0022:\\u0022(.*?)\\u0022"), re(r"\\u0022GlobalOfferId\\u0022:\\u0022(\d+)\\u0022")]);
    html.split(r"\u0022PageUrl")
        .skip(1)
        .filter_map(|part| {
            let link: String = serde_json::from_str(&format!("\"{}\"", &url.captures(part)?[1])).ok()?;
            let store = Url::parse(&link).ok().filter(|u| ["http", "https"].contains(&u.scheme()))?;
            Some((id.captures(part)?.get(1)?.as_str(), store.to_string()))
        })
        .collect()
}

fn bing_shopping(params: &HashMap<String, String>) -> Found {
    let q = query(params)?;
    let html = body(
        agent()
            .get("https://www.bing.com/shop")
            .query("q", q)
            .set("Accept-Language", "en-US,en;q=0.9")
            .set("Cookie", "_EDGE_CD=m=en-us&u=en-us"),
    )?;
    Ok(bing_offers(q, &html))
}

fn bing_offers(q: &str, html: &str) -> Vec<Value> {
    static PATTERNS: OnceLock<[Regex; 8]> = OnceLock::new();
    let [item, link, title, price, seller, image, tags, offer] = PATTERNS.get_or_init(|| {
        [
            re(r#"(?s)<li([^>]*class="[^"]*\bbr-item\b[^"]*"[^>]*)>(.*?)</li>"#),
            re(r#"(?s)<a[^>]*class="[^"]*\bbr-titlelink\b[^"]*"[^>]*>(.*?)</a>"#),
            re(r#"<span[^>]*title="([^"]*)""#),
            re(r#"(?s)<div[^>]*class="[^"]*\bpd-price\b[^"]*"[^>]*>(.*?)</div>"#),
            re(r#"(?s)<div[^>]*class="(?:[^"]* )?br-sellerName(?: [^"]*)?"[^>]*>(.*?)</div>"#),
            re(r#"<img[^>]*\bsrc="(https://th\.bing\.com/[^"]*)""#),
            re(r"<[^>]*>"),
            re(r#"data-offerId="(\d+)""#),
        ]
    });
    let clean = |html: &str| html_escape::decode_html_entities(&tags.replace_all(html, " ")).split_whitespace().collect::<Vec<_>>().join(" ");
    let stores = store_links(html);
    let mut results = Vec::new();
    for found in item.captures_iter(html) {
        let block = &found[2];
        let (Some(anchor), Some(id)) = (link.find(block), offer.captures(&found[1])) else {
            continue;
        };
        let anchor_html = anchor.as_str();
        let mut name = title.captures(anchor_html).map(|c| html_escape::decode_html_entities(&c[1]).to_string()).unwrap_or_default();
        if name.is_empty() {
            name = clean(anchor_html);
        }
        if name.is_empty() {
            continue;
        }
        let details = || format!("https://www.bing.com/shop/productdetails?goid={}&q={}", &id[1], encode(q));
        let url = stores.get(&id[1]).cloned().unwrap_or_else(details);
        let cost = price.captures(block).map(|c| clean(&c[1])).unwrap_or_default();
        let info: Vec<String> = seller.captures(block).map(|c| clean(&c[1])).into_iter().filter(|s| !s.is_empty()).collect();
        let thumbnail = image.captures(block).map(|c| html_escape::decode_html_entities(&c[1]).to_string()).unwrap_or_default();
        results.push(product(url, name, cost, info, thumbnail));
    }
    results
}

struct Hashes {
    names: HashMap<u32, String>,
    hex: HashMap<usize, Vec<u32>>,
    hexsalt: HashMap<usize, Vec<u32>>,
    prefix: HashMap<String, Vec<(u32, usize)>>,
    tagged: HashMap<String, Vec<(u32, usize)>>,
}

struct Patterns {
    hex: Regex,
    hex_salt: Regex,
    prefix: Regex,
    prefix_tag: Regex,
    bcrypt: Regex,
    netntlmv2: Regex,
    netntlmv1: Regex,
    jwt: Regex,
    b64: Regex,
    hex_bytes: Regex,
    binary: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| Patterns {
        hex: re(r"^[0-9a-fA-F]+$"),
        hex_salt: re(r"^([0-9a-fA-F]+):[^:]+$"),
        prefix: re(r"^(?:\$[A-Za-z0-9_+-]{1,20}\$|\{[A-Za-z0-9-]{1,12}\}|0x0[0-9]00|[A-Za-z][A-Za-z0-9_-]{0,19}[$:*])"),
        prefix_tag: re(r"^\*?\d{1,4}[$*]"),
        bcrypt: re(r"^\$2[abxy]\$"),
        netntlmv2: re(r"^[^:]+::[^:]*:[0-9a-fA-F]{16}:[0-9a-fA-F]{32}:[0-9a-fA-F]+$"),
        netntlmv1: re(r"^[^:]*::[^:]*:[0-9a-fA-F]{48}:[0-9a-fA-F]{48}:[0-9a-fA-F]{16}$"),
        jwt: re(r"^eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]*$"),
        b64: re(r"^[A-Za-z0-9+/_-]+={0,2}$"),
        hex_bytes: re(r"^(?:0x)?[0-9a-fA-F]{2}(?:[\s:]?[0-9a-fA-F]{2}){3,}$"),
        binary: re(r"^[01]{8}(?:\s?[01]{8})+$"),
    })
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

fn prefix_keys(text: &str) -> (Option<String>, Option<String>) {
    let p = patterns();
    let Some(m) = p.prefix.find(text) else {
        return (None, None);
    };
    let base = m.as_str();
    if p.bcrypt.is_match(base) {
        return (Some("$2a$".into()), None);
    }
    let tag = if base.ends_with('$') { p.prefix_tag.find(&text[m.end()..]) } else { None };
    (Some(base.to_string()), tag.map(|t| format!("{base}{}", t.as_str())))
}

impl Hashes {
    fn load(path: &str) -> Option<Hashes> {
        let modes: serde_json::Map<String, Value> = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
        let p = patterns();
        let mut index = Hashes {
            names: HashMap::new(),
            hex: HashMap::new(),
            hexsalt: HashMap::new(),
            prefix: HashMap::new(),
            tagged: HashMap::new(),
        };
        for (key, info) in &modes {
            let Ok(mode) = key.parse::<u32>() else {
                continue;
            };
            let example = info["example_hash"].as_str().unwrap_or("");
            let length = info["length"].as_u64().map(|n| n as usize).unwrap_or_else(|| chars(example));
            index.names.insert(mode, info["name"].as_str().unwrap_or(key.as_str()).to_string());
            let exact = length == chars(example);
            if exact && p.hex.is_match(example) {
                index.hex.entry(chars(example)).or_default().push(mode);
                continue;
            }
            if let Some(m) = p.hex_salt.captures(example).filter(|_| exact) {
                index.hexsalt.entry(chars(&m[1])).or_default().push(mode);
                continue;
            }
            let (base, tagged) = prefix_keys(example);
            if let Some(base) = base {
                index.prefix.entry(base).or_default().push((mode, length));
            }
            if let Some(tagged) = tagged {
                index.tagged.entry(tagged).or_default().push((mode, length));
            }
        }
        Some(index)
    }

    fn identify(&self, text: &str) -> Vec<u32> {
        let p = patterns();
        if p.netntlmv2.is_match(text) {
            return vec![5600];
        }
        if p.netntlmv1.is_match(text) {
            return vec![5500];
        }
        if p.jwt.is_match(text) {
            return vec![16500];
        }
        if text.len() == 41 && text.starts_with('*') && p.hex.is_match(&text[1..]) {
            return vec![300];
        }
        if p.hex.is_match(text) {
            if text.len() < 16 || text.bytes().all(|b| b.is_ascii_digit()) {
                return Vec::new();
            }
            return ranked(self.hex.get(&text.len()).cloned().unwrap_or_default(), None);
        }
        if let Some(m) = p.hex_salt.captures(text) {
            if let Some(found) = self.hexsalt.get(&m[1].len()).filter(|f| !f.is_empty()) {
                return ranked(found.clone(), None);
            }
        }
        let (base, tagged) = prefix_keys(text);
        let found = tagged
            .and_then(|t| self.tagged.get(&t))
            .filter(|f| !f.is_empty())
            .or_else(|| base.and_then(|b| self.prefix.get(&b)));
        match found.filter(|f| !f.is_empty()) {
            Some(found) => {
                let lengths: HashMap<u32, usize> = found.iter().copied().collect();
                ranked(lengths.keys().copied().collect(), Some((chars(text), &lengths)))
            }
            None => Vec::new(),
        }
    }
}

fn ranked(mut modes: Vec<u32>, length: Option<(usize, &HashMap<u32, usize>)>) -> Vec<u32> {
    modes.sort_unstable();
    modes.dedup();
    let rank = |m: &u32| COMMON.iter().position(|c| c == m).unwrap_or(COMMON.len());
    let same = |m: &u32| length.is_some_and(|(len, lengths)| lengths.get(m) == Some(&len));
    modes.sort_by_key(|m| (!same(m), rank(m), *m));
    modes
}

fn printable(raw: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(raw).ok()?;
    let shown = |c: char| matches!(c, '\r' | '\n' | '\t') || c == ' ' || !(c.is_control() || c.is_whitespace());
    (chars(text.trim()) >= 4 && text.chars().all(shown)).then(|| text.to_string())
}

fn b64(text: &str) -> Option<Vec<u8>> {
    let mut text: String = text.chars().map(|c| match c {
        '-' => '+',
        '_' => '/',
        c => c,
    }).collect();
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    let data = text.trim_end_matches('=');
    if text.len() - data.len() > 2 || data.len() % 4 == 1 {
        return None;
    }
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::new();
    let mut bits = 0u32;
    let mut count = 0;
    for c in data.bytes() {
        bits = (bits << 6) | value(c)? as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

fn decode(text: &str) -> Vec<(&'static str, String)> {
    let p = patterns();
    let mut found = Vec::new();
    if p.jwt.is_match(text) {
        let mut parts = text.split('.');
        for label in ["JWT header", "JWT payload"] {
            if let Some(value) = parts.next().and_then(b64).and_then(|raw| printable(&raw)) {
                found.push((label, value));
            }
        }
        return found;
    }
    if p.hex_bytes.is_match(text) {
        let digits: String = text.strip_prefix("0x").unwrap_or(text).chars().filter(|c| !c.is_whitespace() && *c != ':').collect();
        if digits.len().is_multiple_of(2) {
            let raw: Option<Vec<u8>> = (0..digits.len()).step_by(2).map(|i| u8::from_str_radix(&digits[i..i + 2], 16).ok()).collect();
            if let Some(value) = raw.and_then(|r| printable(&r)) {
                found.push(("Hex decoded", value));
            }
        }
    }
    if p.binary.is_match(text) {
        let bits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if bits.len().is_multiple_of(8) {
            let raw: Option<Vec<u8>> = (0..bits.len()).step_by(8).map(|i| u8::from_str_radix(&bits[i..i + 8], 2).ok()).collect();
            if let Some(value) = raw.and_then(|r| printable(&r)) {
                found.push(("Binary decoded", value));
            }
        }
    }
    if chars(text) >= 8 && p.b64.is_match(text) && !p.hex.is_match(text) {
        if let Some(value) = b64(text).and_then(|raw| printable(&raw)) {
            found.push(("Base64 decoded", value));
        }
    }
    found
}

fn answers(hashes: Option<&Hashes>, params: &HashMap<String, String>) -> Vec<Value> {
    let p = patterns();
    let text = params.get("q").map(|q| q.trim()).unwrap_or("");
    let first_page = matches!(params.get("page").map(String::as_str), None | Some("") | Some("1"));
    if !first_page || text.is_empty() || text.len() > MAX_QUERY {
        return Vec::new();
    }
    if text.contains(' ') && !(p.hex_bytes.is_match(text) || p.binary.is_match(text)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(hashes) = hashes {
        let modes = hashes.identify(text);
        if !modes.is_empty() {
            let names: Vec<String> = modes
                .iter()
                .take(SHOWN)
                .map(|m| format!("{} (-m {m})", hashes.names.get(m).cloned().unwrap_or_else(|| m.to_string())))
                .collect();
            let more = if modes.len() > SHOWN { format!(", {} more", modes.len() - SHOWN) } else { String::new() };
            out.push(json!({ "answer": format!("Hash type: {}{more}", names.join(", ")), "url": MODES_URL }));
        }
    }
    for (label, value) in decode(text) {
        let value: String = value.chars().take(1000).collect();
        out.push(json!({ "answer": format!("{label}: {value}"), "url": "" }));
    }
    out
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}

fn reply(request: Request, code: u16, data: Value, origin: Option<&str>) {
    let mut response = Response::from_string(data.to_string())
        .with_status_code(code)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"));
    if let Some(origin) = origin {
        response = response.with_header(header("Access-Control-Allow-Origin", origin));
    }
    let _ = request.respond(response);
}

fn handle(mut request: Request, hashes: Option<&Hashes>) {
    let (route, raw) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let route = route.to_string();
    let params: HashMap<String, String> = form_urlencoded::parse(raw.as_bytes()).into_owned().collect();
    if route == "/rank" && *request.method() == tiny_http::Method::Post {
        return match rank_request(&mut request) {
            Ok(scores) => reply(request, 200, scores, None),
            Err(_) => reply(request, 400, json!({}), None),
        };
    }
    if route == "/open" && *request.method() == tiny_http::Method::Post {
        let code = if open_request(&mut request).is_ok() { 200 } else { 400 };
        return reply(request, code, json!({}), None);
    }
    if *request.method() != tiny_http::Method::Get {
        return reply(request, 405, json!({}), None);
    }
    if route == "/hashid" {
        let origin = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Origin"))
            .map(|h| h.value.as_str().to_string())
            .filter(|o| ORIGINS.contains(&o.as_str()));
        return reply(request, 200, json!({ "answers": answers(hashes, &params) }), origin.as_deref());
    }
    let found = match route.as_str() {
        "/crtsh" => crtsh(&params),
        "/wayback" => wayback(&params),
        "/walmart" => walmart(&params),
        "/bing-shopping" => bing_shopping(&params),
        "/site" => site(&params),
        "/shopping" => shopping(&params),
        "/wiki" => wiki(&params),
        _ => return reply(request, 404, json!({}), None),
    };
    match found {
        Ok(results) => reply(request, 200, json!({ "results": results }), None),
        Err(Fail::Input) => reply(request, 400, json!({ "results": [] }), None),
        Err(Fail::Upstream(why)) => {
            eprintln!("{route}: {why}");
            reply(request, 502, json!({}), None)
        }
    }
}

fn main() {
    let hashes = env::var("HASHCAT_MODES").ok().and_then(|p| Hashes::load(&p)).map(Arc::new);
    if hashes.is_none() {
        eprintln!("searxng-engines: no hashcat modes, hash names are off");
    }
    let addr = env::var("SEARXNG_ENGINES_ADDR").unwrap_or_else(|_| "127.0.0.1:8890".into());
    let server = Arc::new(Server::http(&addr).expect("searxng-engines: cannot bind"));
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let server = Arc::clone(&server);
            let hashes = hashes.clone();
            thread::spawn(move || {
                while let Ok(request) = server.recv() {
                    handle(request, hashes.as_deref());
                }
            })
        })
        .collect();
    for worker in workers {
        let _ = worker.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn site_rejects_bad_input() {
        let bad = [
            vec![("q", "x"), ("base", "bing"), ("sites", "a.com")],
            vec![("q", "x"), ("base", "yandex"), ("sites", "a.com,evil site.com")],
            vec![("q", "x"), ("base", "yandex"), ("sites", "a.com) OR (site:b.com")],
            vec![("q", "x"), ("base", "yandex"), ("sites", "")],
            vec![("q", ""), ("base", "yandex"), ("sites", "a.com")],
            vec![("q", "x"), ("base", "yandex"), ("sites", "a.com"), ("lang", "en&engines=bing")],
        ];
        for pairs in bad {
            assert!(matches!(site(&params(&pairs)), Err(Fail::Input)), "{pairs:?}");
        }
        let long = "a".repeat(MAX_QUERY + 1);
        assert!(matches!(walmart(&params(&[("q", &long)])), Err(Fail::Input)));
        assert!(matches!(walmart(&params(&[("q", "tv"), ("page", "9999")])), Err(Fail::Input)));
        assert!(matches!(crtsh(&params(&[("q", "a.com; rm -rf /")])), Err(Fail::Input)));
        assert!(matches!(wayback(&params(&[("q", "a.com b")])), Err(Fail::Input)));
    }

    #[test]
    fn site_filter() {
        let sites = vec!["owasp.org".to_string(), "github.com/swisskyrepo".to_string()];
        assert!(on_site("https://cheatsheetseries.owasp.org/x", &sites));
        assert!(on_site("https://github.com/swisskyrepo/PayloadsAllTheThings", &sites));
        assert!(!on_site("https://github.com/other/repo", &sites));
        assert!(!on_site("https://notowasp.org/", &sites));
        assert!(!on_site("https://owasp.org.evil.com/", &sites));
        assert_eq!(limited("xss", "yandex", &sites), "xss (site:owasp.org | site:github.com/swisskyrepo)");
        assert_eq!(limited("xss", "duckduckgo", &sites[..1]), "xss site:owasp.org");
    }

    #[test]
    fn decoders() {
        assert_eq!(b64("aGVsbG8gd29ybGQ").unwrap(), b"hello world");
        assert!(b64("a").is_none());
        assert!(b64("ab!c").is_none());
        let found = decode("01101000 01101001 01101000 01101001");
        assert_eq!(found, vec![("Binary decoded", "hihi".to_string())]);
        let found = decode("68:65:6c:6c:6f");
        assert_eq!(found, vec![("Hex decoded", "hello".to_string())]);
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.sig";
        assert_eq!(decode(jwt).len(), 2);
    }

    #[test]
    fn shopping_order() {
        let item = |title: &str, price: &str| product(format!("https://x/{title}"), title.into(), price.into(), Vec::new(), "https://x/p.jpg".into());
        let found = vec![
            item("PS5 Console", "$499.00"),
            item("PS5 Sticker", "$4.99"),
            item("PS5 Slim Console", "$399.99"),
            item("Xbox Series X", "$1,299.00"),
            item("PS5 Digital Console", ""),
        ];
        let titles: Vec<String> = by_price("ps5", found).iter().map(|r| text(&r["title"])).collect();
        assert_eq!(titles, ["PS5 Slim Console", "PS5 Console", "PS5 Sticker", "Xbox Series X", "PS5 Digital Console"]);
        assert_eq!(price_value("$1,299.99 (was $1,499)"), Some(1299.99));
        assert_eq!(price_value("free"), None);
        assert!(has_all("Apple AirPods Pro (2nd Generation)", &words("airpods pro 2")));
        assert!(!has_all("Wireless Ear Buds Air Buds Pro (2nd Generation)", &words("airpods pro 2")));
        assert!(has_all("Apple Air Pods Pro 2", &words("airpods pro 2")));
        assert!(has_all("Playstation 5 Disc Console 1TB", &words("ps5 console")));
        assert!(!has_all("Xbox Series X Console", &words("ps5 console")));
    }
    fn order(q: &str, results: Value) -> Vec<String> {
        let weights = json!({ "google cse": 2.0, "duckduckgo": 1.5, "duckduckgo web": 1.5, "yandex": 0.8, "bing": 0.5 });
        let results = results.as_array().unwrap();
        let want = agree::wants(q);
        let texts: Vec<String> = results.iter().map(|r| preview(want.as_ref(), &search_terms(q), &[], r, None)).collect();
        let mut scored: Vec<(f64, String)> =
            rank(q, &weights, results, &texts, &[]).into_iter().zip(results).map(|(s, r)| (s, text(&r["title"]))).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().map(|(_, title)| title).collect()
    }

    #[test]
    fn rank_prefers_every_word() {
        let bing = json!(["bing", "duckduckgo", "duckduckgo web"]);
        let titles = order(
            "movie ticket prices in 2004 south carolina",
            json!([
                { "title": "Cost of a Movie Ticket the Year You Were Born", "content": "", "url": "https://a.com/", "engines": bing, "positions": [1, 1, 1] },
                { "title": "South Carolina 2004 tax credit maps", "content": "", "url": "https://e.com/", "engines": ["google cse"], "positions": [1] },
                { "title": "Movie ticket prices through the years", "content": "", "url": "https://f.com/", "engines": ["google cse"], "positions": [1] },
                { "title": "Google Translate", "content": "", "url": "https://b.com/", "engines": ["yandex"], "positions": [1] },
                { "title": "Movie ticket prices rise in Greenville, SC", "content": "June 2004", "url": "https://c.com/", "engines": ["google cse"], "positions": [9] },
                { "title": "2004 South Carolina football", "content": "", "url": "https://d.com/", "engines": ["yandex"], "positions": [2] },
            ]),
        );
        assert_eq!(titles[0], "Movie ticket prices rise in Greenville, SC");
        assert_eq!(titles[5], "Google Translate");
        let at = |title: &str| titles.iter().position(|t| t.starts_with(title));
        assert!(at("Movie ticket prices through") < at("South Carolina 2004 tax"));
    }

    #[test]
    fn rank_counts_bing_once() {
        let weights = json!({ "bing": 0.5, "duckduckgo": 1.5, "duckduckgo web": 1.5, "google cse": 2.0 });
        assert_eq!(trust(&json!(["bing", "duckduckgo", "duckduckgo web"]), &weights), 1.5);
        assert_eq!(trust(&json!(["bing", "google cse"]), &weights), 2.5);
    }

    #[test]
    fn rank_terms() {
        assert_eq!(site_name("https://www.home-depot.com/b").as_deref(), Some("homedepot"));
        assert_eq!(site_name("not a url"), None);
        assert_eq!(search_terms("the cheapest hotels in cities -hilton site:x.com"), ["cheapest", "hotel", "city"]);
        assert_eq!(search_terms("how does dns work"), ["dns", "work"]);
        assert_eq!(search_terms("who is it"), ["who", "is", "it"]);
        assert!(with_states("Charleston, S.C.").contains(&"carolina".to_string()));
        assert!(with_states("Charleston, South Carolina").contains(&"sc".to_string()));
        assert!(rank("x", &json!({}), &[], &[], &[]).is_empty());
        assert_eq!(search_terms("when did majora's mask first come out"), ["majora", "mask", "release"]);
        assert_eq!(stems("switches switch"), ["switch", "switch"]);
        assert_eq!(stems("borrowing borrowed released running created"), ["borrow", "borrow", "release", "run", "create"]);
        assert_eq!(stems("speed need red king string"), stems("speed need red king string"));
    }

    #[test]
    fn shown_text_has_the_words() {
        let found = json!({ "content": "A long text about something else that no one searched for at all, really.",
            "texts": ["Majora's Mask was released on April 27, 2000.", "A long text about something else that no one searched for at all, really."] });
        let q = "when did majora's mask first come out";
        let want = agree::wants(q);
        let shown = |found: &Value, page| preview(want.as_ref(), &search_terms(q), &["April 27, 2000".into()], found, page);
        assert_eq!(shown(&found, None), "Majora's Mask was released on April 27, 2000.");
        assert_eq!(shown(&json!({}), None), "");
        let page = "Games and more\nIt sold well.\nMajora's Mask first came out in Japan on April 27, 2000. It got good reviews.\n";
        assert_eq!(shown(&json!({ "content": "Majora's Mask is a game" }), Some(page)), "Majora's Mask first came out in Japan on April 27, 2000.");
    }

    #[test]
    fn right_meaning() {
        let page = |name: &str| format!("https://en.wikipedia.org/wiki/{name}");
        let fact = |name: &str, answer: &str, exact| facts::Fact {
            answer: answer.into(), url: page(name), proof: vec![answer.into()], sure: true, exact, quote: String::new(), settled: false,
        };
        let weights = json!({ "google cse": 2.0, "yandex": 0.8, "mwmbl": 0.7 });
        let answers = |q: &str, known: &[facts::Fact], results: Value| -> Vec<String> {
            let results = results.as_array().unwrap();
            let sources: Vec<agree::Source> = results
                .iter()
                .map(|r| {
                    let url = r["url"].as_str().unwrap();
                    let (title, texts) = (r["title"].as_str().unwrap(), vec![r["content"].as_str().unwrap()]);
                    agree::Source { host: Url::parse(url).unwrap().host_str().unwrap().into(), url, title, texts, low: false, high: false, place: 0 }
                })
                .collect();
            let found = answer(known, &agree::wants(q).unwrap(), &search_terms(q), &weights, results, &sources);
            found.into_iter().map(|f| f.answer).collect()
        };
        let monads = [fact("Monad_(Gnosticism)", "The supreme being.", false), fact("Monad_(functional_programming)", "A way to structure computations.", false)];
        let results = json!([
            { "title": "Monad", "content": "The supreme being.", "url": page("Monad_(Gnosticism)"), "engines": ["wikipedia articles"], "positions": [1] },
            { "title": "Monad", "content": "A monad m", "url": page("Monad_(functional_programming)"), "engines": ["yandex", "wikipedia articles", "mwmbl", "google cse"], "positions": [2, 2, 3, 8] },
        ]);
        assert_eq!(answers("what is a monad", &monads, results), ["A way to structure computations."]);

        let rusts = [fact("Rust_(programming_language)", "June 16, 2010", true), fact("Rust_(video_game)", "December 11, 2013", true)];
        let game = json!([
            { "title": "a", "content": "Rust came out in dec 11 2013", "url": "https://a.com/", "engines": ["yandex"], "positions": [1] },
            { "title": "b", "content": "released on December 11th, 2013", "url": "https://b.com/", "engines": ["yandex"], "positions": [2] },
        ]);
        let game_fact = facts::Fact { proof: vec!["December 11, 2013".into(), "Dec 11, 2013".into()], ..rusts[1].clone() };
        assert_eq!(answers("when did rust come out", &[rusts[0].clone(), game_fact], game), ["December 11, 2013"]);
        assert_eq!(answers("when did rust come out", &rusts, json!([])), ["June 16, 2010", "December 11, 2013"]);
        let zelda = [
            facts::Fact { proof: vec!["April 27, 2000".into()], ..fact("Majora", "April 27, 2000", true) },
            facts::Fact { proof: vec!["February 13, 2015".into()], ..fact("Majora_3D", "February 13, 2015", false) },
        ];
        let pages = json!([
            { "title": "The Legend of Zelda: Majora's Mask", "url": page("Majora"), "engines": ["mwmbl"], "positions": [1],
                "content": "Majora's Mask was released in Japan on April 27, 2000. The remake Majora's Mask 3D was released on February 13, 2015." },
            { "title": "The Legend of Zelda: Majora's Mask 3D", "url": page("Majora_3D"), "engines": ["mwmbl"], "positions": [2],
                "content": "Majora's Mask 3D was first released on February 13, 2015." },
        ]);
        assert_eq!(answers("when did majora's mask first come out", &zelda, pages), ["April 27, 2000"]);
    }

    #[test]
    fn offers_link_to_the_store() {
        let item = |id: u32| format!(r#"<li class="br-item x" data-offerId="{id}" data-m=""><a class="br-titlelink" href="https://www.bing.com/ck/a?!&amp;&amp;p=1"><span title="Card {id}"></span></a></li>"#);
        let data = r#"{\u0022PageUrl\u0022:\u0022https://shop.test/a?x=1\u0026y=2\u0022,\u0022GlobalOfferId\u0022:\u00221\u0022}
            {\u0022PageUrl\u0022:\u0022https://shop.test/lost\u0022} {\u0022PageUrl\u0022:\u0022javascript:alert(1)\u0022,\u0022GlobalOfferId\u0022:\u00222\u0022}"#;
        let offers = bing_offers("gpu & fan", &format!("{}{}{data}", item(1), item(2)));
        let urls: Vec<&str> = offers.iter().map(|o| o["url"].as_str().unwrap()).collect();
        assert_eq!(urls, ["https://shop.test/a?x=1&y=2", &format!("https://www.bing.com/shop/productdetails?goid=2&q={}", encode("gpu & fan"))]);
        assert!(bing_offers("x", "").is_empty());
    }

    #[test]
    fn answer_comes_first() {
        let page = |host: &str, title: &str, content: &str, place: u32| json!({ "title": title, "content": content, "url": format!("https://{host}/"),
            "engines": ["google cse"], "positions": [place] });
        let body = json!({ "q": "when was the fax machine invented", "weights": {}, "results": [
            page("hp.test", "When was the Fax Machine Invented?", "The first recognizable version of the telephone fax was invented in 1964 by Xerox.", 1),
            page("a.test", "Fax history", "The fax machine was invented in 1843 by Alexander Bain.", 2),
            page("b.test", "Old machines", "Alexander Bain invented the fax machine in 1843, before the telephone.", 3),
            page("c.test", "Fax", "In 1843 the first fax machine was invented.", 4),
        ] });
        let ranked = rank_body(body.to_string().as_bytes()).ok().unwrap();
        assert!(ranked["answers"][0]["answer"].as_str().unwrap().starts_with("1843: "), "{ranked}");
        let scores: Vec<f64> = ranked["scores"].as_array().unwrap().iter().map(|s| s.as_f64().unwrap()).collect();
        assert!(scores[1..].iter().any(|s| *s > scores[0]));
        assert!(ranked["bold"].as_array().unwrap().contains(&json!("1843")));
    }

    #[test]
    fn date_beats_chatter() {
        let both = json!(["google cse", "bing"]);
        let titles = order(
            "when did majora's mask first come out",
            json!([
                { "title": "I beat Majoras Mask before it was even released", "content": "Yes, Majora's Mask did first come out in Japan.", "url": "https://a.com/", "engines": both, "positions": [1, 1] },
                { "title": "When Did VMS First Come Out?", "content": "I first saw it come out", "url": "https://b.com/", "engines": both, "positions": [1, 1] },
                { "title": "Majora's Mask", "content": "Majora's Mask was released on April 27, 2000.", "url": "https://c.com/", "engines": both, "positions": [2, 2] },
            ]),
        );
        assert_eq!(titles[0], "Majora's Mask");
        assert_eq!(titles[2], "When Did VMS First Come Out?");
    }

    #[test]
    fn rank_rejects_bad_input() {
        let long = json!({ "q": "a".repeat(MAX_QUERY + 1), "results": [] }).to_string();
        let many = json!({ "q": "a", "results": vec![json!({}); 1001] }).to_string();
        for raw in ["", "[]", "{\"q\":1,\"results\":[]}", "{\"q\":\"a\"}", "{\"q\":\"a\",\"results\":{}}", &long, &many] {
            assert!(matches!(rank_body(raw.as_bytes()), Err(Fail::Input)));
        }
        let odd = rank_body(br#"{"q":"a","weights":[],"results":[{"title":5,"positions":"x","engines":null},7]}"#);
        assert!(odd.is_ok_and(|v| v["scores"].as_array().unwrap().iter().all(|s| s.as_f64().is_some_and(f64::is_finite))));
    }
}
