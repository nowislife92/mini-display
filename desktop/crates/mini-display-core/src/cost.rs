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
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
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
fn read_log(file: &Path, cache: &Path, codex: bool, cut: i64) -> io::Result<Log> {
    let mut reader = BufReader::with_capacity(128 * 1024, File::open(file)?);
    let m = reader.get_ref().metadata()?;

    let id = {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    };

    let stamp = (id.0, id.1, m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64, m.len());
    let path = cache.join(hash(file));
    let mut log: Log = fs::read(&path).ok().and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default();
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
    if let Ok(bytes) = serde_json::to_vec(&log) {
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(tmp, path);
        }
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
// Keep a rolling index separately from the append-only daily history.
// Only one metering row per hashed request survives. No conversation content.
fn reconcile(
    path: &Path,
    incoming: BTreeMap<String, Row>,
    cut: i64,
    report: &mut Report,
) -> io::Result<BTreeMap<String, Row>> {
    use std::io::Write;
    let mut rows: BTreeMap<String, Row> = match File::open(path) {
        Ok(f) => serde_json::from_reader(BufReader::new(f))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(e),
    };
    let before = rows.len();
    rows.retain(|_, r| r.ts >= cut);
    let mut changed = before != rows.len();
    let day = |ts| DateTime::from_timestamp_millis(ts).map(|t| t.with_timezone(&Local).date_naive());
    for r in rows.values_mut().filter(|r| r.billed_on.is_none()) {
        r.billed_on = day(r.ts);
        changed = true;
    }
    for (k, mut r) in incoming {
        r.billed_on = rows.get(&k).and_then(|old| old.billed_on).or_else(|| day(r.ts));
        if let Some(old) = rows.get(&k) {
            if *old == r || (!old.incomplete && r.incomplete) {
                continue;
            }
            if let Some(date) = old.billed_on {
                report.revised.insert(date);
            }
        }
        rows.insert(k, r);
        changed = true;
    }
    if changed {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut opts = fs::OpenOptions::new();

        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut out = io::BufWriter::new(opts.create(true).truncate(true).write(true).open(&tmp)?);
        serde_json::to_writer(&mut out, &rows)?;
        out.flush()?;
        fs::rename(tmp, path)?;
    }
    Ok(rows)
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
    let cache = cache.join(format!("meter-{PARSER_REVISION}-{PRICE_TABLE_VERSION}-{codex}")).join(hash(&base));
    fs::create_dir_all(&cache)?;
    let today = now.date_naive();
    let cut = (now.timestamp() - 32 * 86400) * 1000;
    let mut keyed = HashMap::<String, (Row, bool)>::new();
    let mut incoming = BTreeMap::new();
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
                let Some(old) =
                    fs::read(cache.join(hash(&path))).ok().and_then(|b| serde_json::from_slice::<Log>(&b).ok())
                else {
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
                incoming.insert(hash(Path::new(&key)), r);
                continue;
            };
            if !r.incomplete || streams.get(&key).is_none_or(|old| old.incomplete) {
                streams.insert(key, r);
            }
        }
        for (key, r) in streams {
            // Paths are sorted, so the first file wins exact ties.
            if keyed
                .get(&key)
                .is_none_or(|(old, old_sub)| (r.incomplete, r.side, sub) < (old.incomplete, old.side, *old_sub))
            {
                keyed.insert(key, (r, sub));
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
    let mut models = BTreeMap::<String, Totals>::new();
    for (id, (row, _)) in keyed {
        incoming.insert(hash(Path::new(&id)), row);
    }
    if let Some(path) = receipts {
        incoming = reconcile(&path, incoming, cut, &mut report)?;
    }
    if report.partial && incoming.is_empty() {
        return Ok(None);
    }
    for row in incoming.into_values() {
        let Some(t) = DateTime::from_timestamp_millis(row.ts) else { continue };
        let day = row.billed_on.unwrap_or_else(|| t.with_timezone(&Local).date_naive());
        let Some(total) = report.days.get_mut(&day) else {
            continue;
        };
        total.count(&row, codex);
        report.month.count(&row, codex);
        models.entry(row.model.clone()).or_default().count(&row, codex);
        report.models.entry(day).or_default().entry(row.model.clone()).or_default().count(&row, codex);
        for (end, w) in &mut report.windows {
            if (*end - week..*end).contains(&t.timestamp()) {
                w.count(&row, codex);
            }
        }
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
                    old.windows.retain(|(e, _)| *e != end);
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
        let row = |billed_on| Row {
            ts: Local::now().timestamp_millis(),
            billed_on,
            model: "m".into(),
            counts: [5; 5],
            key: None,
            incomplete: false,
            side: false,
        };
        fs::write(&path, serde_json::to_vec(&BTreeMap::from([("r", row(Some(old)))])).unwrap()).unwrap();
        let map = reconcile(&path, BTreeMap::from([("r".into(), row(None))]), 0, &mut Report::default()).unwrap();
        assert_eq!(map["r"].billed_on, Some(old));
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
        let read = || scan(&dir, false, &dir.join("cache"), now, Some(now.timestamp() + 86400)).unwrap().unwrap();
        assert_eq!(read().month.tokens, 101);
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
        fs::remove_dir_all(dir).unwrap();
    }
}
