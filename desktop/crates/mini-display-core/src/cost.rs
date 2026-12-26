// Derived from CodexBar (MIT, (c) 2026 Peter Steinberger), Vendored/CostUsage/CostUsageScanner{,+Claude}.swift
//! Local, account-scoped API-list estimates. Only metering fields enter the cache.
use crate::pricing::{self, PRICE_TABLE_VERSION};
use chrono::{DateTime, Days, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

const PARSER_REVISION: u32 = 1;
const MAX_LINE: u64 = 16 * 1024 * 1024;
type Tokens = [u64; 5];
#[derive(Default, Serialize, Deserialize)]
struct Log {
    stamp: (u64, u64, u64, u64),
    offset: u64,
    rows: Vec<Row>,
    total: Tokens,
    seen: HashSet<Tokens>,
    session: String,
    turn: String,
    model: String,
    index: u64,
    fork: bool,
}
#[derive(Serialize, Deserialize, PartialEq)]
struct Row {
    ts: i64,
    // Local accounting date at first observation. Keep it through travel
    // and DST changes, including when an in-flight stream is corrected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    billed_on: Option<NaiveDate>,
    model: String,
    counts: Tokens,
    key: Option<String>,
    incomplete: bool,
    side: bool,
}
fn number(v: &Value, keys: &[&str]) -> u64 {
    keys.iter().find_map(|k| v.get(k)).and_then(Value::as_u64).unwrap_or(0).min(i64::MAX as u64 / 8)
}
fn text<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(k)?.as_str().filter(|s| !s.trim().is_empty()))
}
fn instant(v: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(v["timestamp"].as_str()?).ok().map(|t| t.timestamp_millis())
}
fn claude(v: &Value) -> Option<Row> {
    if v["type"] != "assistant" {
        return None;
    }
    let m = &v["message"];
    let u = m.get("usage")?;
    let counts = [
        number(u, &["input_tokens"]),
        number(u, &["cache_read_input_tokens"]),
        number(u, &["output_tokens"]),
        number(u, &["cache_creation_input_tokens"]),
        number(&u["cache_creation"], &["ephemeral_1h_input_tokens"]),
    ];
    if counts[..4] == [0; 4] {
        return None;
    }
    let incomplete = m.get("stop_reason") == Some(&Value::Null)
        && counts[0] > 0
        && counts[2] == 0
        && u.get("cache_read_input_tokens").is_none()
        && u.get("cache_creation_input_tokens").is_none();
    let key = text(m, &["id"]).and_then(|id| {
        if let Some(r) = text(v, &["requestId", "request_id"]) {
            Some(format!("r:{id}:{r}"))
        } else {
            let s = text(v, &["sessionId", "session_id"])
                .or_else(|| text(&v["metadata"], &["sessionId"]))
                .or_else(|| text(&m["metadata"], &["sessionId"]))?;
            Some(format!("s:{id}:{s}"))
        }
    });
    Some(Row {
        ts: instant(v)?,
        billed_on: None,
        model: pricing::normalize(m["model"].as_str()?),
        counts,
        key,
        incomplete,
        side: v["isSidechain"] == true,
    })
}
fn counts(u: &Value) -> Tokens {
    [
        number(u, &["input_tokens", "prompt_tokens", "input"]),
        number(u, &["cached_input_tokens", "cache_read_input_tokens"]),
        number(u, &["output_tokens", "completion_tokens", "output"]),
        0,
        0,
    ]
}
impl Log {
    fn delta(&mut self, total: Option<Tokens>, last: Option<Tokens>) -> Option<Tokens> {
        let Some(t) = total else { return last };
        if !self.seen.insert(t) {
            return None;
        }
        let a = self.total;
        if (0..3).any(|k| t[k] < a[k]) {
            let sum = |x: Tokens| x.iter().map(|&n| n as u128).sum::<u128>();
            if sum(t) * 100 >= sum(a) * 98 || sum(t) + 2 * sum(last?) >= sum(a) {
                return None;
            }
            return last;
        }
        self.total = t;
        let delta = std::array::from_fn(|i| t[i] - a[i]);
        Some(last.filter(|l| (0..3).any(|k| delta[k] > l[k])).unwrap_or(delta))
    }
    fn codex(&mut self, v: &Value) -> Option<Row> {
        let p = &v["payload"];
        let info = &p["info"];
        let model = || [info, p, v].into_iter().find_map(|o| text(o, &["model", "model_name"]));
        let ts = instant(v)?;
        let values = match v.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                self.session = text(p, &["id"]).unwrap_or_default().to_owned();
                self.fork = p["forked_from_id"].is_string();
                return None;
            }
            Some("turn_context") => {
                self.model = model().unwrap_or_default().to_owned();
                self.turn = text(p, &["turn_id"]).unwrap_or_default().to_owned();
                return None;
            }
            Some("event_msg") if p["type"] == "token_count" => {
                let get = |k: &str| info.get(k).filter(|x| x.is_object()).map(counts);
                self.delta(get("total_token_usage"), get("last_token_usage"))?
            }
            None => counts([v, &v["result"], &v["response"], &v["data"]].iter().find_map(|o| o.get("usage"))?),
            _ => return None,
        };
        if values == [0; 5] {
            return None;
        }
        let model = pricing::normalize(if self.model.is_empty() { model().unwrap_or("unknown") } else { &self.model });
        self.index += 1;
        let key = (!self.session.is_empty())
            .then(|| format!("{}:{}:{}:{ts}:{model}:{values:?}", self.session, self.turn, self.index));
        Some(Row { ts, billed_on: None, model, key, counts: values, incomplete: false, side: false })
    }
}
fn hash(path: &Path) -> String {
    hex(&Sha256::digest(path.as_os_str().as_encoded_bytes()).into())
}
/// A request's hashed identity. Its hex form, the key in the receipts file,
/// sorts in the same order.
type Id = [u8; 32];
fn id(key: &str) -> Id {
    Sha256::digest(key.as_bytes()).into()
}
fn hex(id: &Id) -> String {
    use std::fmt::Write;
    id.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
/// A [`Row`] without its text. Hundreds of thousands are held at once, and
/// they share a handful of model names.
struct Request {
    ts: i64,
    model: Arc<str>,
    counts: Tokens,
    incomplete: bool,
    side: bool,
    subagent: bool,
}
impl Request {
    fn row(&self) -> Row {
        Row {
            ts: self.ts,
            billed_on: None,
            model: self.model.to_string(),
            counts: self.counts,
            key: None,
            incomplete: self.incomplete,
            side: self.side,
        }
    }
}
fn compressed(p: &Path) -> bool {
    p.file_name().is_some_and(|s| s.to_string_lossy().ends_with(".jsonl.zst"))
}
fn discover(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if path.is_file() {
        files.push(path.to_owned());
        return Ok(());
    }
    for e in fs::read_dir(path)? {
        let e = e?;
        let ty = e.file_type()?;
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') || ty.is_symlink() {
            continue;
        }
        if ty.is_dir() && !matches!(p.extension().and_then(|s| s.to_str()), Some("app" | "bundle" | "framework")) {
            discover(&p, files)?;
        } else if ty.is_file()
            && (p.extension().is_some_and(|s| s.eq_ignore_ascii_case("jsonl")) || compressed(&p))
            && e.metadata()?.len() > 0
        {
            files.push(p);
        }
    }
    Ok(())
}
/// Streamed: a long session's rows take tens of megabytes.
fn saved_log(path: &Path) -> Option<Log> {
    serde_json::from_reader(BufReader::with_capacity(128 * 1024, File::open(path).ok()?)).ok()
}
fn read_log(file: &Path, cache: &Path, codex: bool, cut: i64) -> io::Result<Log> {
    let mut reader = BufReader::with_capacity(128 * 1024, File::open(file)?);
    let m = reader.get_ref().metadata()?;

    let id = {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    };

    let stamp = (id.0, id.1, m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64, m.len());
    let path = cache.join(hash(file));
    let mut log: Log = saved_log(&path).unwrap_or_default();
    if log.stamp == stamp {
        return Ok(log);
    }
    if compressed(file) || (log.stamp.0, log.stamp.1) != id || log.stamp.3 >= m.len() || log.offset == 0 {
        log = Log::default()
    }
    reader.seek(SeekFrom::Start(log.offset))?;
    // Stream compressed Codex archives without ever writing an expanded transcript.
    let mut reader: Box<dyn BufRead> = if compressed(file) {
        let mut decoder = zstd::stream::read::Decoder::with_buffer(reader)?;
        decoder.window_log_max(27)?;
        Box::new(BufReader::new(decoder))
    } else {
        Box::new(reader)
    };
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = reader.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n as u64 > MAX_LINE {
            let rest = if buf.ends_with(b"\n") { 0 } else { reader.skip_until(b'\n')? };
            log.offset += (n + rest) as u64;
            continue;
        }
        if !buf.ends_with(b"\n") {
            break;
        }
        log.offset += n as u64;
        let Ok(line) = std::str::from_utf8(&buf) else { continue };
        if !(line.contains("\"usage\"")
            || codex && ["\"token_count\"", "\"turn_context\"", "\"session_meta\""].iter().any(|s| line.contains(s)))
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let row = if codex { log.codex(&v) } else { claude(&v) };
        if let Some(row) = row.filter(|r| r.ts >= cut) {
            log.rows.push(row);
        }
    }
    log.rows.retain(|r| r.ts >= cut);
    log.stamp = stamp;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        use io::Write;
        let mut out = io::BufWriter::new(File::create(&tmp)?);
        serde_json::to_writer(&mut out, &log)?;
        out.flush()
    };
    match write() {
        Ok(()) => drop(fs::rename(tmp, path)),
        Err(_) => drop(fs::remove_file(tmp)),
    }
    Ok(log)
}
/// Costs are absent if none of the measured requests could be priced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    /// Billed tokens, including caches exactly once.
    pub tokens: u64,
    /// Estimated USD at API list prices.
    pub usd: Option<f64>,
    /// Finished requests without bundled pricing.
    pub unpriced: u64,
    /// Unfinished streams.
    pub incomplete: u64,
    /// Completed requests.
    pub requests: u64,
}
impl Totals {
    fn count(&mut self, r: &Row, codex: bool) {
        if r.incomplete {
            self.incomplete += 1;
            return;
        }
        let [input, read, out, write, _] = r.counts;
        self.tokens += input + out + if codex { 0 } else { read + write };
        self.requests += 1;
        if let Some(cost) = pricing::price(&r.model, r.ts / 1000, codex, r.counts) {
            *self.usd.get_or_insert(0.) += cost;
        } else {
            self.unpriced += 1;
        }
    }
}
/// Metering for one distinct history. A shared folder is counted once.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    /// Local calendar date to request totals.
    pub days: BTreeMap<NaiveDate, Totals>,
    /// Local day, model and subtotals.
    pub models: BTreeMap<NaiveDate, BTreeMap<String, Totals>>,
    /// Today and the previous 29 days.
    pub month: Totals,
    /// Current window first, by exclusive end timestamp. Nominal seven-day boundaries.
    pub windows: Vec<(i64, Totals)>,
    /// Daily spend leader over 30 days, omitted on incomplete data.
    pub top_model: Option<String>,
    /// At least one source failed. Totals cover only the files available or cached.
    #[serde(default)]
    pub partial: bool,
    /// Forks can carry part of the parent history.
    pub estimated_forks: bool,
    // Daily corrections may legitimately reduce totals (stream revisions).
    #[serde(skip)]
    revised: HashSet<NaiveDate>,
}
/// The roots are resolved before scanning so symlinked profile histories can be shared.
pub fn root(dir: &Path, codex: bool) -> PathBuf {
    let path = if codex { dir.to_owned() } else { dir.join("projects") };
    path.canonicalize().unwrap_or(path)
}
fn local_day(ts: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ts).map(|t| t.with_timezone(&Local).date_naive())
}
/// Running totals over the merged requests, one row at a time.
#[derive(Clone)]
struct Tally {
    report: Report,
    models: BTreeMap<String, Totals>,
    rows: usize,
    codex: bool,
}
impl Tally {
    fn add(&mut self, row: &Row) {
        self.rows += 1;
        let Some(day) = row.billed_on.or_else(|| local_day(row.ts)) else { return };
        let Some(total) = self.report.days.get_mut(&day) else { return };
        let codex = self.codex;
        total.count(row, codex);
        self.report.month.count(row, codex);
        for models in [&mut self.models, self.report.models.entry(day).or_default()] {
            if !models.contains_key(&row.model) {
                models.insert(row.model.clone(), Totals::default());
            }
            models.get_mut(&row.model).expect("just added").count(row, codex);
        }
        for (end, w) in &mut self.report.windows {
            if (*end - crate::runs_out::WEEK_SECS..*end).contains(&row.ts.div_euclid(1000)) {
                w.count(row, codex);
            }
        }
    }
}

/// One pass over the saved receipts and the requests just read, both in key
/// order, holding a single saved row at a time.
struct Merge<'a, W> {
    incoming: std::iter::Peekable<std::collections::btree_map::Iter<'a, Id, Request>>,
    /// Hex form of the next incoming key.
    next: Option<String>,
    last: Option<String>,
    cut: i64,
    changed: bool,
    /// None: only find out whether anything changed, and stop once it has.
    out: Option<W>,
    first: bool,
    tally: Tally,
}
impl<'a, W: io::Write> Merge<'a, W> {
    fn new(incoming: &'a BTreeMap<Id, Request>, cut: i64, out: Option<W>, tally: Tally) -> Self {
        let mut incoming = incoming.iter().peekable();
        let next = incoming.peek().map(|(k, _)| hex(k));
        Self { incoming, next, last: None, cut, changed: false, out, first: true, tally }
    }
    fn stop(&self) -> bool {
        self.changed && self.out.is_none()
    }
    fn take(&mut self) -> Option<(String, Row)> {
        let key = self.next.take()?;
        let (_, request) = self.incoming.next()?;
        self.next = self.incoming.peek().map(|(k, _)| hex(k));
        let mut row = request.row();
        row.billed_on = local_day(row.ts);
        Some((key, row))
    }
    fn emit(&mut self, key: &str, row: &Row) -> io::Result<()> {
        if let Some(out) = &mut self.out {
            out.write_all(if self.first { b"{" } else { b"," })?;
            serde_json::to_writer(&mut *out, key)?;
            out.write_all(b":")?;
            serde_json::to_writer(&mut *out, row)?;
        }
        self.first = false;
        self.tally.add(row);
        Ok(())
    }
    /// The requests that sort before `key`, or all that are left.
    fn before(&mut self, key: Option<&str>) -> io::Result<()> {
        while self.next.as_deref().is_some_and(|n| key.is_none_or(|k| n < k)) {
            self.changed = true;
            if self.stop() {
                return Ok(());
            }
            if let Some((key, row)) = self.take() {
                self.emit(&key, &row)?;
            }
        }
        Ok(())
    }
    fn saved(&mut self, key: String, mut old: Row) -> io::Result<()> {
        if self.last.as_ref().is_some_and(|last| *last >= key) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "saved requests are out of order"));
        }
        if old.ts < self.cut {
            self.changed = true;
        } else {
            self.before(Some(&key))?;
            if old.billed_on.is_none() {
                old.billed_on = local_day(old.ts);
                self.changed = true;
            }
            // Saved before the price table knew the model, so under its dated name.
            let model = pricing::normalize(&old.model);
            if model != old.model {
                old.model = model;
                self.tally.report.revised.extend(old.billed_on);
                self.changed = true;
            }
            if self.next.as_ref() == Some(&key) {
                if let Some((_, mut row)) = self.take() {
                    row.billed_on = old.billed_on.or(row.billed_on);
                    if old != row && (old.incomplete || !row.incomplete) {
                        self.tally.report.revised.extend(old.billed_on);
                        self.changed = true;
                        old = row;
                    }
                }
            }
            if !self.stop() {
                self.emit(&key, &old)?;
            }
        }
        self.last = Some(key);
        Ok(())
    }
    /// Run over the saved file. False: stopped at the first change.
    fn run(&mut self, path: &Path) -> io::Result<bool> {
        match File::open(path) {
            Ok(f) => {
                let mut de = serde_json::Deserializer::from_reader(BufReader::with_capacity(128 * 1024, f));
                let read = serde::Deserializer::deserialize_map(&mut de, &mut *self);
                if self.stop() {
                    return Ok(false);
                }
                read?;
                de.end()?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.changed = true,
            Err(e) => return Err(e),
        }
        self.before(None)?;
        if self.stop() {
            return Ok(false);
        }
        if let Some(out) = &mut self.out {
            out.write_all(if self.first { b"{}" } else { b"}" })?;
            out.flush()?;
        }
        Ok(true)
    }
}
impl<'de, W: io::Write> serde::de::Visitor<'de> for &mut Merge<'_, W> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("saved requests by key")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some((key, row)) = map.next_entry()? {
            self.saved(key, row).map_err(serde::de::Error::custom)?;
            if self.stop() {
                return Err(serde::de::Error::custom("changed"));
            }
        }
        Ok(())
    }
}
// Keep a rolling index separately from the append-only daily history.
// Only one metering row per hashed request survives. No conversation content.
// The file reaches tens of megabytes: never load it whole.
fn reconcile(path: &Path, incoming: &BTreeMap<Id, Request>, cut: i64, blank: Tally) -> io::Result<Tally> {
    let mut look = Merge::<io::Sink>::new(incoming, cut, None, blank.clone());
    if look.run(path)? {
        return Ok(look.tally);
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let write = || {
        let mut opts = fs::OpenOptions::new();

        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let out = io::BufWriter::new(opts.create(true).truncate(true).write(true).open(&tmp)?);
        let mut merge = Merge::new(incoming, cut, Some(out), blank);
        merge.run(path)?;
        fs::rename(&tmp, path)?;
        Ok(merge.tally)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
/// Run on a worker thread. Missing histories are unknown, unreadable histories fail.
pub fn scan(
    dir: &Path,
    codex: bool,
    cache: &Path,
    now: DateTime<Local>,
    reset: Option<i64>,
) -> io::Result<Option<Report>> {
    scan_inner(dir, codex, cache, now, reset, None)
}
fn scan_inner(
    dir: &Path,
    codex: bool,
    cache: &Path,
    now: DateTime<Local>,
    reset: Option<i64>,
    history: Option<&Path>,
) -> io::Result<Option<Report>> {
    let base = root(dir, codex);
    let roots = if codex { vec![base.join("sessions"), base.join("archived_sessions")] } else { vec![base.clone()] };
    let mut files = vec![];
    let mut found = false;
    for r in roots {
        if r.try_exists()? {
            discover(&r, &mut files)?;
            found = true;
        }
    }
    let receipts = history.map(|p| p.with_extension(format!("{}-{}.receipts", codex, hash(&base))));
    if !found && !receipts.as_ref().is_some_and(|p| p.is_file()) {
        return Ok(None);
    }
    files.sort();
    let current = format!("meter-{PARSER_REVISION}-{PRICE_TABLE_VERSION}-{codex}");
    remove_old_caches(cache, &current, codex);
    let cache = cache.join(current).join(hash(&base));
    fs::create_dir_all(&cache)?;
    let today = now.date_naive();
    let cut = (now.timestamp() - 32 * 86400) * 1000;
    let mut incoming = BTreeMap::<Id, Request>::new();
    let mut names = HashSet::<Arc<str>>::new();
    let mut compact = |r: Row, subagent| {
        let model = names.get(r.model.as_str()).cloned().unwrap_or_else(|| {
            let name: Arc<str> = r.model.into();
            names.insert(name.clone());
            name
        });
        Request { ts: r.ts, model, counts: r.counts, incomplete: r.incomplete, side: r.side, subagent }
    };
    let mut report = Report { partial: !found, ..Default::default() };
    for path in files {
        if !codex && compressed(&path) {
            continue;
        }
        let current = || -> io::Result<Option<Log>> {
            if path.metadata()?.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
                < (cut / 1000) as u64
            {
                return Ok(None);
            }
            read_log(&path, &cache, codex, cut).map(Some)
        };
        let log = match current() {
            Ok(Some(log)) => log,
            Ok(None) => continue,
            Err(err) => {
                report.partial = true;
                log::warn!("Could not read one usage file, retaining cached readings: {err}");
                let Some(old) = saved_log(&cache.join(hash(&path))) else {
                    continue;
                };
                old
            }
        };
        report.estimated_forks |= log.fork;
        let sub = path.components().any(|c| c.as_os_str() == "subagents");
        let source = hash(&path);
        let mut occurrences = HashMap::new();
        // Complete each file's cumulative streams before comparing copies.
        let mut streams = HashMap::<String, Row>::new();
        for mut r in log.rows {
            let Some(key) = r.key.take() else {
                // Anonymous events must not collapse identical rows in one file.
                let count = occurrences.entry((r.ts, r.counts)).or_insert(0usize);
                let key = format!("{source}:{}:{:?}:{}", r.ts, r.counts, count);
                *count += 1;
                incoming.insert(id(&key), compact(r, sub));
                continue;
            };
            if !r.incomplete || streams.get(&key).is_none_or(|old| old.incomplete) {
                streams.insert(key, r);
            }
        }
        for (key, r) in streams {
            // Paths are sorted, so the first file wins exact ties.
            let key = id(&key);
            if incoming
                .get(&key)
                .is_none_or(|old| (r.incomplete, r.side, sub) < (old.incomplete, old.side, old.subagent))
            {
                incoming.insert(key, compact(r, sub));
            }
        }
    }
    for i in 0..30 {
        report.days.insert(today - Days::new(i), Totals::default());
    }
    let week = crate::runs_out::WEEK_SECS;
    if let Some(end) = reset {
        let end = end + ((now.timestamp() - end).div_euclid(week) + 1).max(0) * week;
        report.windows = (0..4).map(|i| (end - i * week, Totals::default())).collect();
    }
    incoming.retain(|_, r| r.ts >= cut);
    let mut tally = Tally { report, models: BTreeMap::new(), rows: 0, codex };
    if let Some(path) = receipts {
        tally = reconcile(&path, &incoming, cut, tally)?;
    } else {
        for request in incoming.values() {
            tally.add(&request.row());
        }
    }
    let Tally { mut report, models, rows, .. } = tally;
    if report.partial && rows == 0 {
        return Ok(None);
    }
    if !report.partial && report.month.unpriced + report.month.incomplete == 0 {
        report.top_model = models
            .into_iter()
            .max_by(|(_, a), (_, b)| {
                a.usd.unwrap_or_default().total_cmp(&b.usd.unwrap_or_default()).then(a.tokens.cmp(&b.tokens))
            })
            .map(|(m, _)| m);
    }
    Ok(Some(report))
}

/// Drop what an earlier parser or price table left. It is never read again
/// and grows to hundreds of megabytes.
fn remove_old_caches(cache: &Path, current: &str, codex: bool) {
    for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let old =
            name.to_str().is_some_and(|n| n != current && n.starts_with("meter-") && n.ends_with(&format!("-{codex}")));
        if old && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Profile to canonical root, and one report per unique history.
pub type Histories = (BTreeMap<PathBuf, PathBuf>, BTreeMap<PathBuf, Report>);
/// Each profile can have a separate folder or share a symlinked log root.
pub fn scan_accounts(accounts: Vec<crate::engine::AccountRow>, cache: &Path, history: &Path) -> Histories {
    let mut index = BTreeMap::new();
    let mut reports = BTreeMap::new();
    let now = Local::now();
    for a in &accounts {
        index.insert(a.folder.clone(), root(&a.folder, a.provider == crate::usage::Provider::Codex));
    }
    // Provider totals use the next known weekly reset for that provider.
    // The anchor is independent of display order and applies to each root
    // exactly once, even when multiple profiles share a transcript folder.
    let anchors = [false, true].map(|codex| {
        accounts
            .iter()
            .filter(|a| (a.provider == crate::usage::Provider::Codex) == codex)
            .filter_map(|a| a.resets_at)
            .filter(|end| *end > now.timestamp())
            .min()
    });
    for a in accounts {
        let key = &index[&a.folder];
        if reports.contains_key(key) {
            continue;
        }
        match scan_inner(
            &a.folder,
            a.provider == crate::usage::Provider::Codex,
            cache,
            now,
            anchors[(a.provider == crate::usage::Provider::Codex) as usize],
            Some(history),
        ) {
            Ok(Some(report)) => {
                reports.insert(key.clone(), report);
            }
            Ok(None) => {}
            Err(e) => log::warn!("Local usage scan failed: {e}"),
        }
    }
    if let Err(e) = persist(history, &index, &mut reports, now.date_naive(), now.timestamp()) {
        log::warn!("Could not store usage history: {e}");
    }
    (index, reports)
}

impl Totals {
    /// Sum distinct histories, preserving unpriced and unfinished requests.
    pub fn merge(&mut self, b: &Self) {
        self.tokens += b.tokens;
        self.requests += b.requests;
        self.incomplete += b.incomplete;
        self.unpriced += b.unpriced;
        if let Some(c) = b.usd {
            *self.usd.get_or_insert(0.) += c;
        }
    }
}
/// Each scan appends only changed daily model buckets and exact week totals.
/// The last snapshot of a key wins. Removing transcripts cannot erase a bucket.
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    watermark: i64,
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    replace: HashSet<NaiveDate>,
    root: PathBuf,
    folders: Vec<PathBuf>,
    days: BTreeMap<NaiveDate, BTreeMap<String, Totals>>,
    windows: Vec<(i64, Totals)>,
}
fn persist(
    path: &Path,
    index: &BTreeMap<PathBuf, PathBuf>,
    reports: &mut BTreeMap<PathBuf, Report>,
    today: NaiveDate,
    now: i64,
) -> io::Result<()> {
    use std::io::Write;
    let mut saved = BTreeMap::<PathBuf, Report>::new();
    if path.try_exists()? {
        for line in BufReader::new(File::open(path)?).lines() {
            let line = line?;
            if line.is_empty() {
                continue;
            }
            let Ok(row) = serde_json::from_str::<Checkpoint>(&line) else {
                continue;
            };
            if !index.values().any(|r| *r == row.root) {
                continue;
            }
            let old = saved.entry(row.root).or_default();
            for date in row.replace {
                old.models.remove(&date);
            }
            for (date, m) in row.days {
                if date <= today && date > today - Days::new(30) {
                    old.models.entry(date).or_default().extend(m);
                }
            }
            for (end, t) in row.windows {
                if end > now - 28 * 86400 {
                    // The same reset, reported a second apart: the last one counts.
                    old.windows.retain(|(e, _)| e.abs_diff(end) >= 120);
                    old.windows.push((end, t));
                }
            }
        }
    }
    let mut append = Vec::new();
    for root in index.values().collect::<std::collections::BTreeSet<_>>() {
        let previous = saved.remove(root).unwrap_or_default();
        if !reports.contains_key(root) && previous.models.is_empty() {
            continue;
        }
        let r = reports.entry(root.clone()).or_insert_with(|| Report { partial: true, ..Default::default() });
        let mut record = Checkpoint {
            watermark: now,
            replace: r.revised.clone(),
            root: root.clone(),
            folders: index.iter().filter(|(_, v)| *v == root).map(|(k, _)| k.clone()).collect(),
            days: BTreeMap::new(),
            windows: vec![],
        };
        let changed = |a: &Totals, b: &Totals| {
            a.tokens > b.tokens || (a.tokens == b.tokens && (a.unpriced < b.unpriced || a.incomplete != b.incomplete))
        };
        for (date, models) in &r.models {
            for (m, t) in models {
                if r.revised.contains(date)
                    || previous.models.get(date).and_then(|row| row.get(m)).is_none_or(|old| changed(t, old))
                {
                    record.days.entry(*date).or_default().insert(m.clone(), t.clone());
                }
            }
        }
        for (date, models) in previous.models {
            if r.revised.contains(&date) {
                continue;
            }
            for (name, t) in models {
                let v = r.models.entry(date).or_default().entry(name).or_default();
                if t.tokens > v.tokens {
                    *v = t;
                }
            }
        }
        for (end, tot) in &mut r.windows {
            let old = previous.windows.iter().find(|(e, _)| e.abs_diff(*end) < 120);
            if let Some((_, t)) = old.filter(|(_, t)| r.revised.is_empty() && t.tokens > tot.tokens) {
                *tot = t.clone();
            }
            if old.is_none_or(|(_, t)| changed(tot, t) || (!r.revised.is_empty() && t != tot)) {
                record.windows.push((*end, tot.clone()));
            }
        }
        if r.windows.is_empty() {
            r.windows = previous.windows;
            r.windows.sort_by_key(|x| std::cmp::Reverse(x.0));
            r.windows.truncate(4);
        }
        if !record.replace.is_empty() || !record.days.is_empty() || !record.windows.is_empty() {
            append.push(b'\n');
            serde_json::to_writer(&mut append, &record)?;
        }
        r.days.clear();
        r.month = Totals::default();
        let mut all = BTreeMap::<String, Totals>::new();
        if !r.partial {
            for i in 0..30 {
                r.days.insert(today - Days::new(i), Totals::default());
            }
        }
        for (day, models) in &r.models {
            for (name, t) in models {
                r.days.entry(*day).or_default().merge(t);
                r.month.merge(t);
                all.entry(name.clone()).or_default().merge(t);
            }
        }
        r.top_model = if r.partial || r.month.unpriced + r.month.incomplete > 0 {
            None
        } else {
            all.into_iter()
                .max_by(|(_, a), (_, b)| {
                    a.usd.unwrap_or_default().total_cmp(&b.usd.unwrap_or_default()).then(a.tokens.cmp(&b.tokens))
                })
                .map(|(m, _)| m)
        };
    }
    if !append.is_empty() {
        let mut opts = fs::OpenOptions::new();

        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.append(true).create(true).open(path)?.write_all(&append)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_local_date_cannot_duplicate_a_saved_receipt() {
        let path = std::env::temp_dir().join(format!("mini-day-{}", std::process::id()));
        let old = NaiveDate::from_ymd_opt(2025, 2, 3).unwrap();
        let now = Local::now().timestamp_millis();
        let request = |ts, counts, incomplete| Request {
            ts,
            model: "m".into(),
            counts,
            incomplete,
            side: false,
            subagent: false,
        };
        let blank = || Tally { report: Report::default(), models: BTreeMap::new(), rows: 0, codex: false };
        let saved = |billed_on, r: &Request| Row { billed_on, ..r.row() };
        let read = || serde_json::from_slice::<BTreeMap<String, Row>>(&fs::read(&path).unwrap()).unwrap();
        let mut ids = ["a", "b", "c", "d"].map(id);
        ids.sort_unstable();
        let one = request(now, [5; 5], false);
        let expired = request(1, [9; 5], false);
        let file = BTreeMap::from([(hex(&ids[1]), saved(Some(old), &one)), (hex(&ids[2]), saved(Some(old), &expired))]);
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        // Before, over and after the saved rows; the expired one goes.
        let incoming = BTreeMap::from([
            (ids[0], request(now, [1; 5], false)),
            (ids[1], request(now, [5; 5], false)),
            (ids[3], request(now, [2; 5], true)),
        ]);
        let t = reconcile(&path, &incoming, 100, blank()).unwrap();
        assert_eq!((t.rows, t.report.revised.len()), (3, 0));
        let map = read();
        assert_eq!(map.keys().cloned().collect::<Vec<_>>(), [0, 1, 3].map(|i| hex(&ids[i])));
        assert_eq!(map[&hex(&ids[1])].billed_on, Some(old));
        // Nothing new: the file isn't written again.
        let ino = || std::os::unix::fs::MetadataExt::ino(&path.metadata().unwrap());
        let before = ino();
        assert_eq!(reconcile(&path, &incoming, 100, blank()).unwrap().rows, 3);
        assert_eq!(ino(), before);
        // A correction keeps its first date, and an unfinished copy never
        // replaces a finished request.
        let incoming = BTreeMap::from([(ids[0], request(now, [0; 5], true)), (ids[1], request(now, [6; 5], false))]);
        let t = reconcile(&path, &incoming, 100, blank()).unwrap();
        assert_eq!((t.rows, t.report.revised), (3, HashSet::from([old])));
        let map = read();
        assert_eq!((map[&hex(&ids[0])].counts, map[&hex(&ids[1])].counts), ([1; 5], [6; 5]));
        assert_eq!(map[&hex(&ids[1])].billed_on, Some(old));
        // Saved under its dated name before the price table knew the model.
        let dated = Row { model: "claude-opus-5-6-20261201".into(), ..saved(Some(old), &one) };
        fs::write(&path, serde_json::to_vec(&BTreeMap::from([(hex(&ids[1]), dated)])).unwrap()).unwrap();
        let t = reconcile(&path, &BTreeMap::new(), 100, blank()).unwrap();
        assert_eq!((t.rows, t.report.month.unpriced, t.report.revised), (1, 0, HashSet::from([old])));
        assert_eq!(read()[&hex(&ids[1])].model, "claude-opus-5-6");
        // A damaged file is an error and stays as it is.
        fs::write(&path, b"{\"a\":").unwrap();
        assert!(reconcile(&path, &incoming, 100, blank()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{\"a\":");
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn codex_deltas() {
        let mut l = Log::default();
        let a = [100, 90, 10, 0, 0];
        assert_eq!(l.delta(Some(a), None), Some(a));
        assert_eq!(l.delta(Some(a), Some(a)), None);
        assert_eq!(l.delta(Some([99, 90, 10, 0, 0]), Some(a)), None);
        assert_eq!(l.delta(Some([130, 95, 15, 0, 0]), Some(a)), Some([30, 5, 5, 0, 0]));
    }
    #[test]
    fn streaming_and_shared_copy() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("mini-cost-{}", std::process::id()));
        let root = dir.join("projects");
        fs::create_dir_all(root.join("subagents")).unwrap();
        let now = Local::now();
        let row = |n| serde_json::json!({"type":"assistant","requestId":"r","timestamp":now.to_rfc3339(),"message":{"id":"a","model":"claude-opus-5-5","usage":{"input_tokens":100,"output_tokens":n}}});
        let path = root.join("one.jsonl");
        fs::write(&path, format!("{}\n", row(1))).unwrap();
        fs::write(root.join("subagents/copy.jsonl"), format!("{}\n", row(300))).unwrap();
        for old in ["meter-0-0-false", "meter-0-0-true", "other"] {
            fs::create_dir_all(dir.join("cache").join(old)).unwrap();
        }
        let read = || scan(&dir, false, &dir.join("cache"), now, Some(now.timestamp() + 86400)).unwrap().unwrap();
        assert_eq!(read().month.tokens, 101);
        let left = |n| dir.join("cache").join(n).exists();
        assert_eq!([left("meter-0-0-false"), left("meter-0-0-true"), left("other")], [false, true, true]);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{}", row(3)).unwrap();
        let r = read();
        assert_eq!(r.month.tokens, 103);
        assert_eq!(r.windows[0].1.tokens, 103);
        let index = BTreeMap::from([(dir.clone(), root.clone())]);
        let history = dir.join("usage-history.json");
        let mut reports = BTreeMap::from([(root.clone(), r)]);
        persist(&history, &index, &mut reports, now.date_naive(), now.timestamp()).unwrap();
        let size = history.metadata().unwrap().len();
        reports.clear();
        persist(&history, &index, &mut reports, now.date_naive(), now.timestamp() + 10).unwrap();
        assert!(reports[&root].partial);
        assert_eq!(reports[&root].days.len(), 1);
        assert_eq!(reports[&root].month.tokens, 103);
        assert_eq!(reports[&root].windows[0].1.tokens, 103);
        assert_eq!(history.metadata().unwrap().len(), size);
        // The same reset a second earlier, with more use: written once, and
        // still the one read back later.
        let end = reports[&root].windows[0].0;
        let mut size = 0;
        for i in 20..23 {
            let more = Totals { tokens: 150, ..Default::default() };
            let mut again =
                BTreeMap::from([(root.clone(), Report { windows: vec![(end - 1, more)], ..Default::default() })]);
            persist(&history, &index, &mut again, now.date_naive(), now.timestamp() + i).unwrap();
            let len = history.metadata().unwrap().len();
            assert!(size == 0 || size == len);
            size = len;
        }
        reports.clear();
        persist(&history, &index, &mut reports, now.date_naive(), now.timestamp() + 30).unwrap();
        let same: Vec<_> = reports[&root].windows.iter().filter(|(e, _)| e.abs_diff(end) < 120).collect();
        assert_eq!((same.len(), same[0].1.tokens), (1, 150));
        fs::remove_dir_all(dir).unwrap();
    }
}
