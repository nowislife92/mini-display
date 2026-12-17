# CodexBar usage logic: Rust porting brief

Status: research brief, no code written. Date: 2026-12-15.
Upstream: https://github.com/steipete/CodexBar (branch `main`, read at commit
`1a9a8cba8b445d351b10a263bbe7317e8b0cd486`, 2026-12-14). Swift, MIT.
Target: `desktop/crates/clawdmeter-core` (pure logic crate; deps today: serde,
serde_json, chrono, chrono-tz, dirs, log, ureq, sha2; no regex, walkdir or sqlite).

Paths below are relative to the CodexBar repo unless they start with `clawdmeter-core/`.
`Core` = `Sources/CodexBarCore`, `App` = `Sources/CodexBar`, `CU` = `Sources/CodexBarCore/Vendored/CostUsage`.

## 0. Licence and attribution (do this first)

CodexBar is MIT, `Copyright (c) 2026 Peter Steinberger`. Our workspace is also MIT
(`desktop/Cargo.toml`). A port is a derivative work: the MIT terms require the copyright
notice and permission notice to travel with "copies or substantial portions".

- Add a third-party notice (a `THIRD_PARTY_NOTICES.md` at the repo root, plus the same text in the
  app's About/licences screen if it has one) quoting the full CodexBar MIT text and naming the
  files each Rust module is derived from.
- Put a one-line header comment on each ported module: `// Derived from CodexBar (MIT,
  (c) 2026 Peter Steinberger), <upstream path>`.
- The price tables are facts (public list prices) but CodexBar's table layout, constants and
  comments are its own work; the attribution covers that.
- CodexBar also pulls prices at runtime from models.dev (`https://models.dev/api.json`); we should
  not ship that catalog without checking its licence. The bundled-table-only approach below avoids it.

## 1. What we already have vs what is new

| Area | clawdmeter-core today | Verdict |
|---|---|---|
| Weekly pace "runs out" / expected % | `runs_out.rs`: `expected_pct`, `runs_out`, `label`, `RunsOut`, `WEEK_SECS` | Reuse and extend (section 4) |
| Window, UsageReading, Fable overlay | `usage.rs`: `Window{pct:u32,resets_at}`, `UsageReading.models`, `FABLE_MODEL`, `FABLE_WEEKLY_SHARE_PCT=50`, `fable_reaches_week` | Reuse. `pct` is an integer, CodexBar uses f64 (see 4.6) |
| Claude live quota | `oauth.rs` (`/api/oauth/usage`, token from Keychain/.credentials.json), `usage.rs` `/usage` CLI parse, `probe.rs` | Reuse |
| Codex live quota | `codex.rs` (`chatgpt.com/backend-api/wham/usage`, `~/.codex/auth.json`, reset credits, session-log fallback reading `sessions/**/rollout-*.jsonl`) | Reuse. Its log reader only takes rate-limit records, not token counts |
| Per-account state, polling | `engine.rs` `AccountState`, `record_polled`, `usage_marks` | Hook point for warning/reset detectors |
| Reset chime | `engine.rs` sends `p.c = 1` when `reset_chime` is on; the device decides | There is no host-side reset detector. New (section 5) |
| JSONL token/cost scanning (Claude or Codex) | none | New: `cost/` module tree |
| Pricing table | none | New |
| Quota warnings, predictive warnings | none (only `attention.rs` for hook alerts) | New |
| Plan name | `oauth::parse_credentials` keeps only `accessToken`/`expiresAt`; `codex.rs` documents `plan_type` but does not surface it | Small extension (section 6) |
| Plan renewal date | none | New and needs credentials we do not hold (section 6) |

Suggested new module layout in `clawdmeter-core/src/`:

```
cost/mod.rs        // CostReport, DayEntry, ModelBreakdown, snapshot() (today / 30d / windows)
cost/claude.rs     // projects-root discovery, JSONL parse, dedupe, ClaudeRow
cost/codex.rs      // session discovery, token_count delta, CodexRow
cost/pricing.rs    // ClaudePricing, CodexPricing, tables, normalize_*, cost_*
cost/cache.rs      // per-file stamp cache, JSON on disk under paths.cache_dir
pace.rs            // UsagePace, Stage, labels (extends runs_out.rs, or replaces it)
warnings.rs        // quota threshold + predictive pace + session depleted state machines
reset.rs           // limit-reset detector
plan.rs            // plan label from credentials/endpoint fields
```

## 2. Claude local cost and token scanning

Upstream: `CU/CostUsageScanner+Claude.swift` (parse, dedupe, report build),
`Core/Providers/Claude/ClaudeConfigPaths.swift` (roots),
`CU/CostUsageScanner+ClaudeProjects.swift`, `CU/CostUsageScanner+Timestamp.swift` (day keys),
`CU/CostUsageScanner.swift` (`CostUsageDayRange`, ~line 2256),
`Core/CostUsageFetcher.swift` (`tokenSnapshot(from:...)`, ~line 1795),
`Core/CostReportingPeriod.swift`, `CU/CostUsageScanner+TemporalBuckets.swift`,
`Core/CostUsageModels+QuotaWindows.swift`, `App/Menu/InlineUsageDashboardContent.swift` (top model).

### 2.1 Directories (per account config dir)

For an account with an explicit config dir `D` (our `Settings.config_dirs`): scan only
`D/projects/` (`ClaudeConfigPaths.costProjectsRoots(accountConfigDirectory:)`). This matches
CodexBar's "each account scans only its own history" rule and our per-account model.

For the ambient/default view (no explicit dir):
1. `$CLAUDE_CONFIG_DIR/projects` if the variable is non-empty, taken as ONE literal directory
   (no comma list, no `~` expansion; a relative path resolves against the process CWD). Empty means
   `~/.claude`.
2. When `CLAUDE_CONFIG_DIR` is empty: also `~/.config/claude/projects` (inserted first) and the
   Claude desktop app roots under `~/Library/Application Support/Claude/{local-agent-mode-sessions,claude-code-sessions}`
   (BFS, max depth 4, skip `.build .git build DerivedData node_modules outputs target`, skip symlinked
   dirs; each dir that has a `projects` child contributes it, plus an `audit.jsonl` file as an input).
3. `~/.claude-swap-backup/sessions/<N>-<name>/projects` (N a positive integer) for the claude-swap
   tool. Optional; skip unless we want to support that tool.
4. De-duplicate roots by resolved symlink path.

Within a root: recurse, accept files with extension `jsonl` (case-insensitive), skip hidden entries
and package descendants, skip zero-byte files. A root that is itself a `.jsonl` file is allowed.
Subagent transcripts live in `.../subagents/...jsonl` and are included (path role `Subagent` when the
path contains `/subagents/`). A missing root is skipped silently; an unreadable root should fail the
scan (so totals are never silently low).

### 2.2 Which lines count and the fields read

A line is read only if the raw bytes contain both `"type":"assistant"` and `"usage"` (cheap prefilter,
then full JSON decode). Lines longer than 16 MiB are skipped (CodexBar `maxLineBytes`). Fields:

| Field | Source |
|---|---|
| type | root `type == "assistant"` |
| timestamp | root `timestamp`, RFC 3339 / ISO 8601 (fractional seconds optional, `Z` or `+hh:mm`). Required; line dropped if unparsable |
| day key | the timestamp converted to the LOCAL calendar day (`yyyy-MM-dd`); the user's pinned cost time zone if set, else system zone |
| model | `message.model` (string, required) |
| usage object | `message.usage` (required) |
| input | `usage.input_tokens` (clamp >= 0, missing = 0) |
| output | `usage.output_tokens` |
| cache read | `usage.cache_read_input_tokens` |
| cache creation | `usage.cache_creation_input_tokens` |
| cache creation by TTL | `usage.cache_creation.ephemeral_1h_input_tokens` / `ephemeral_5m_input_tokens` (see 2.2.1) |
| message id | `message.id` |
| request id | root `requestId`, else `request_id` |
| session id | root `sessionId`, else `session_id`, else `metadata.sessionId`, else `message.metadata.sessionId` |
| sidechain | root `isSidechain` bool |
| cwd | root `cwd` (only used for per-project breakdowns, not needed for totals) |

Skip the line when input, output, cache read and cache creation are all zero. Skip lines outside the
scan day range (scan range = requested range widened by one day each side, to survive time-zone
edges; the report is then trimmed to the exact range).

Vertex AI flag: a line is "Vertex" if provider metadata or model markers say so
(`isVertexAIUsageEntry`, `CostUsageScanner+Claude.swift` ~line 532-660). Default CodexBar filter is
"all". Skip this in v1; keep a `vertex: bool` field if cheap.

#### 2.2.1 Cache write TTL

- `cache_creation` object missing: the whole `cache_creation_input_tokens` is "unknown duration".
- Present and consistent (each part in 0..=total, sum <= total): 1h = `ephemeral_1h`, the rest is
  5-minute (or "unknown" remainder).
- Inconsistent: 1h = min(total, max(0, ephemeral_1h)), remainder unknown.
- Cost uses 1h tokens at 2x the INPUT rate and every other cache-write token at the cache-creation
  rate (5-minute). (CodexBar's separate "cache savings" counterfactual prices unknown-duration tokens
  at the 1h rate; we do not need that feature.)

#### 2.2.2 Incomplete streaming rows

`isIncomplete = message.stop_reason is JSON null && input > 0 && output == 0 && usage has neither
cache_read_input_tokens nor cache_creation_input_tokens keys`. Missing `stop_reason` alone does NOT
make a row incomplete. Incomplete rows are excluded from tokens and cost (they only raise an
"incomplete request" count) until a complete row for the same key arrives.

### 2.3 De-duplication

Claude Code writes the same API response many times (streaming chunks, resumed/forked sessions,
subagent copies). Canonical key (`claudeCanonicalRowKey`):

1. `message.id` missing: row is unkeyed and always counted (no dedupe possible).
2. `requestId` present: key = `(message.id, requestId, providerScope)`. Provider scope is 0 when both
   ids have non-whitespace content, otherwise 1 (Claude) or 2 (Vertex), so blank ids never join
   across providers.
3. `requestId` absent: key = `(sessionId, message.id, isVertex)`, only if message id and session id
   both have content; otherwise unkeyed.

Within one file: for the same key, a later row replaces an earlier one unless the later row is
incomplete and the existing one is not (`shouldReplaceClaudeRow`). Result: the final cumulative chunk
of a streamed response wins.

Across files (after all files are parsed): group by key, pick the winner by `claudeRowWins`
(`CostUsageScanner+Claude.swift` ~line 387), in order:
1. a complete row beats an incomplete one;
2. a non-sidechain row beats a sidechain row;
3. a parent-file row beats a subagent-file row;
4. otherwise the lexicographically smaller file path wins.
Unkeyed rows are all kept.

### 2.4 Incremental scanning and caching

Per file, store a stamp `{fileID (dev+inode), mtime_ms, size, parsed_bytes, rows[]}`:
- identical fileID+mtime+size: reuse cached rows, no read;
- same fileID, size grew, `0 < parsed_bytes <= size`: parse from `parsed_bytes` only and merge the
  new rows into the cached ones with the same key rule (append-only logs). `parsed_bytes` must
  point at a line boundary (CodexBar records the end offset of the last complete line);
- anything else (shrunk, replaced, different inode): full reparse.
Rows (not just daily totals) are cached, because dedupe is cross-file and repricing must be possible
when the price table changes. After any change, re-run cross-file reconciliation over all cached rows,
then rebuild the day buckets. Files whose cached day bounds lie wholly outside the scan range are
dropped to empty rows. CodexBar keeps this cache as JSON in `~/Library/Caches/CodexBar/...`; ours
goes in `Paths::cache_dir` (`~/Library/Caches` via `dirs::cache_dir()`), keyed by account dir, with a
`version` field and a price-table fingerprint so a parser or price change forces a rebuild.

Refresh cadence: CodexBar floors the token-scan TTL at 15 minutes (`UsageStore.minimumTokenFetchTTL`)
with a 10-minute timeout, reusing the cached report in between. Quota polling is independent and
faster. Run the scan on its own thread, off the poll loop.

### 2.5 Daily buckets and the numbers shown

Per (day, model): sum input, cache_read, cache_create, output, request count (one per kept row), and
cost. `totalTokens = input + cache_read + cache_create + output` for Claude (cache tokens ARE added,
unlike Codex). Per day: sum over models; the day cost is the sum of the models that priced; it is
`None` only when no model priced. A day with some unpriced rows carries `unpriced_requests > 0`
so the UI can show "partial / at least". Model names in rows are normalized (section 3.3).

Definitions (all in the local calendar):
- Today ("session" in CodexBar's snapshot): the daily entry for the local day containing `now`
  (`CostUsageTokenSnapshot.entry(in:forLocalDayContaining:)`). No entry and a fully scanned history =
  0; an unscanned history = unknown (`None`), never a fake zero.
- Last 30 days: `CostReportingPeriod.rolling(days: 30)` bounds = from start-of-day(now) minus
  (days-1) days to start-of-day(now), inclusive, so "today + 29 previous days". Summary totals are
  the sum of those daily entries. Period options: rolling N days (1...365), month-to-date, all.
- 7-day / 30-day comparison rows (`docs/cost-window-comparisons.md`): derived from the same daily
  list; calendar days with no entry count as zero days.
- Hourly buckets (`TemporalBuckets`): hour start (in the cost time zone) and exact per-row
  timestamps ("quota slices", unix ms) are retained so cost can be cut at an arbitrary instant.

### 2.6 "Current window" and "recent windows" (cost per quota week)

`CostUsageTokenSnapshot.quotaWeekSummaries` (`Core/CostUsageModels+QuotaWindows.swift`) buckets the
exact per-row slices into consecutive quota windows ending at the live weekly `resets_at`:

- Window length: the weekly window's minutes if within 7d +/- 24h, else exactly 10080 min.
- Current window end = live `resets_at` (if it is already past, roll it forward by whole periods).
  Window k (k = 0 is current) is `[end - (k+1)*len, end - k*len)`, half-open, so a row is never in
  two windows. Default 4 windows, hard cap 8.
- Boundaries are refined by previously observed `resets_at` values (they can shift: banked/early
  resets) with a 2-minute dedupe tolerance (`quotaWeekBoundaryTolerance`); gaps larger than one
  period are filled with nominal weekly ticks. V1 can skip observed-reset refinement and use nominal
  7-day steps from the live reset; the cost is slightly wrong boundaries after an early reset.
- Older windows that begin before the scanned history are dropped (a truncated slice must not read as
  a full week). Each window carries `tokens_complete` / `cost_complete` / `boundaries_estimated` flags.
- Rows exactly on a boundary use `[start, end)`. Coarse (hourly or daily) data that straddles a
  boundary is omitted rather than guessed; with per-row timestamps this does not arise for us.

Rust shape: `fn quota_windows(rows: &[ClaudeRow], resets_at: DateTime<Utc>, window_secs: i64,
now: DateTime<Utc>, count: usize) -> Vec<QuotaWeekCost>`.

### 2.7 Top model

`topCostModel` (`App/Menu/InlineUsageDashboardContent.swift` ~line 590): over the displayed period's
daily entries, sum `cost` and `tokens` per model name; the top model is the one with the highest
cost, ties broken by higher tokens. It returns `None` (shows nothing) if ANY day in the period has
incomplete requests, unpriced requests or unmetered requests, so it never names a wrong top model
from partial pricing. Display name truncated to 25 chars plus an ellipsis when longer than 26.
(A token-ranked fallback is used elsewhere when prices are missing; skip.)

### 2.8 Suggested Rust shape

```rust
pub struct ClaudeRow { day: NaiveDate, ts_ms: i64, model: String, session: Option<String>,
    message_id: Option<String>, request_id: Option<String>, sidechain: bool, subagent: bool,
    input: u64, cache_read: u64, cache_create: u64, cache_create_1h: Option<u64>, output: u64,
    cost_nanos: Option<u64>, incomplete: bool }
pub enum ClaudeKey { Request{msg:String,req:String,scope:u8}, Session{sess:String,msg:String,vertex:bool} }
pub fn claude_projects_roots(account_dir: Option<&Path>, home:&Path, env:&Env) -> Vec<PathBuf>
pub fn parse_claude_line(line:&[u8], tz:Tz) -> Option<ClaudeRow>
pub fn scan_claude(roots:&[PathBuf], cache:&mut ScanCache, range:DayRange, tz:Tz) -> io::Result<Vec<ClaudeRow>>
pub fn reconcile(rows: impl Iterator<Item=(PathBuf,ClaudeRow)>) -> Vec<ClaudeRow>   // 2.3
pub fn daily_report(rows:&[ClaudeRow], pricing:&ClaudePricingTable, range:DayRange) -> DailyReport
pub struct CostSnapshot { today:Option<DayTotals>, last30:Option<DayTotals>, top_model:Option<String>, windows:Vec<QuotaWeekCost>, partial:bool }
```

Use integer nano-dollars per row as CodexBar does (`costScale = 1e9`) to avoid float drift in sums,
or accumulate f64 per (day, model) and round at the end; either is fine. Use `serde_json::from_slice`
per line after the byte prefilter (memchr-style `windows` search); no new deps are required.

Edge cases to test: duplicated `message.id` across a main file and a `subagents/` file; a streamed
response with partial then final chunk; a row with `stop_reason: null`, input>0, output=0; a
timestamp at 23:59:59 local near midnight and a DST change day (23 or 25 hours; use chrono-tz, never
fixed 24h arithmetic); truncated last line while Claude is writing (do not advance `parsed_bytes`
past the last newline); a file that shrinks.

## 3. Pricing

Upstream: `CU/CostUsagePricing.swift` (tables lines ~85-415, normalization ~502-580, cost math
~729-870), `CU/CostUsagePricing+Provider.swift`, `docs/model-pricing.md`.

### 3.1 Structure

```
ClaudePricing { input, output, cache_create (5m write), cache_read: f64 per token,
                threshold_tokens: Option<u32>,
                input_above, output_above, cache_create_above, cache_read_above: Option<f64> }
CodexPricing  { input, output, cache_read: Option<f64>, cache_write: Option<f64>,
                display_label: Option<&str>,
                threshold_tokens: Option<u32>, input_above, output_above,
                cache_read_above, cache_write_above: Option<f64> }
```

Values are USD per single token (`1e-5`). Below they are shown in USD per million tokens (MTok).

### 3.2 Claude formula (`claudeCostUSD(pricing:tokens:)`)

```
input, cache_read, cache_create_total, output   (all clamped >= 0)
cache_1h = min(cache_create_1h, cache_create_total); cache_5m = total - cache_1h
long_ctx = threshold.is_some() && (input + cache_read + cache_create_total) > threshold
rate_x = long_ctx ? x_above.unwrap_or(x) : x          // for input, output, cache_read, cache_create
cost = input*in + cache_read*cr + cache_5m*cw + cache_1h * in * 2 + output*out
```

Notes: the long-context test sums input + cache read + cache creation (NOT output); when exceeded,
the whole request is billed at the higher rates. The 1h write rate is always 2x the (possibly
long-context) input rate. Cache read and 5m write are explicit per model, not derived.

### 3.3 Claude table (current values, USD per MTok)

| Model key | input | output | cache write 5m | cache read | long context |
|---|---|---|---|---|---|
| claude-fable-5 | 10 | 50 | 12.50 | 1.00 | none |
| claude-mythos-5 | 10 | 50 | 12.50 | 1.00 | none |
| claude-mythos-5-1 | 10 | 50 | 12.50 | 0.25 | none |
| claude-mythos-5-2 | 8 | 40 | 10 | 0.20 | none |
| claude-opus-4-5, -4-5-20251101, -4-6, -4-6-20260205, -4-7, -4-8 | 5 | 25 | 6.25 | 0.50 | none |
| claude-opus-4-1, claude-opus-4-20250514 | 15 | 75 | 18.75 | 1.50 | none |
| claude-sonnet-4-6 | 3 | 15 | 3.75 | 0.30 | none |
| claude-sonnet-4-5, -4-5-20250929, claude-sonnet-4-20250514 | 3 | 15 | 3.75 | 0.30 | > 200,000 tokens: in 6, out 22.50, write 7.50, read 0.60 |
| claude-haiku-4-5, claude-haiku-4-5-20251001 | 1 | 5 | 1.25 | 0.10 | none |

Historical override (dated by the row timestamp; cutoff `1_773_360_000` = 2026-03-13 00:00 UTC):
rows BEFORE the cutoff for `claude-opus-4-6` use a 200k tier (in 5, out 25, write 6.25, read 0.50
below; in 10, out 37.50, write 12.50, read 1.00 above) and for `claude-sonnet-4-6` the sonnet 200k
tier above (6 / 22.50 / 7.50 / 0.60). On or after the cutoff both are flat.

### 3.4 Model name normalization (Claude, `normalizeClaudeModel`)

1. trim whitespace; strip a leading `anthropic.`;
2. if the string contains `claude-` and a `.`, and the text after the last `.` starts with
   `claude-`, keep only that tail (handles `us.anthropic.claude-...`, `bedrock` prefixes);
3. strip a Bedrock suffix `-v<digits>:<digits>`;
4. if it ends in `-<8 digits>` and the base (suffix removed) is in the table, use the base,
   otherwise keep the dated name (which may itself be a table key).
Normalized name is what is stored per row and shown in model breakdowns.

### 3.5 Unknown models and fallbacks

- Claude: no table entry (and, in CodexBar, no models.dev entry) = cost `None`. The row's tokens
  still count, `costPriced = false`, the day gets `unpriced_requests`, and the UI shows a partial
  marker. An unpriced day is never shown as $0.
- Codex: normalized model `unknown` (no model evidence in the log) or a model not in the table = unpriced.
- Precedence in CodexBar is: dated historical override, then the models.dev catalog (if cached),
  then the bundled table. We recommend bundled table only, plus an optional user override file later
  (CodexBar has `CostUsageCustomPricing`, `CU/CostUsageCustomPricing.swift`, `custom-pricing.json`).
- Provider-qualified or non-Anthropic model IDs seen in Claude logs (proxies routing to
  Kimi/Gemini/etc.) are priced by CodexBar through models.dev only when unambiguous; treat as
  unpriced in v1.
- Keep a `PRICE_TABLE_VERSION` const mixed into the cache key; bump it with every table edit.

### 3.6 Codex formula (`codexCostUSD(pricing:...)`)

OpenAI semantics: `input_tokens` is the full prompt and cached tokens are a SUBSET of it.

```
total_in = max(0,input); cached = min(max(0,cached), total_in)
rest = total_in - cached; write = min(cache_write_tokens, rest); fresh = rest - write
long_ctx = threshold.is_some() && total_in > threshold          // threshold = 272_000 where defined
in_r  = long ? input_above.unwrap_or(input) : input
cr_r  = long ? cache_read_above.or(cache_read).unwrap_or(in_r) : cache_read.unwrap_or(input)
cw_r  = (long ? cache_write_above : None).or(cache_write).unwrap_or(in_r)   // falls back to input rate
out_r = long ? output_above.unwrap_or(output) : output
cost = fresh*in_r + cached*cr_r + write*cw_r + max(0,output)*out_r
```

Plain Codex session logs carry no separate cache-write count, so `write = 0` there.
The long-context tier (`longContextPricing` helper) is input x2, cached x2, write x2 and an explicit
long output rate, above 272,000 input tokens, applied to the whole request.

### 3.7 Codex / OpenAI table (current values, USD per MTok, cached = cache read)

| Model key | input | cached | output | cache write | long context (>272k input) |
|---|---|---|---|---|---|
| gpt-5, gpt-5-codex, gpt-5.1, gpt-5.1-codex, gpt-5.1-codex-max | 1.25 | 0.125 | 10 | (input) | none |
| gpt-5-mini, gpt-5.1-codex-mini | 0.25 | 0.025 | 2 | (input) | none |
| gpt-5-nano | 0.05 | 0.005 | 0.40 | (input) | none |
| gpt-5-pro | 15 | (input) | 120 | (input) | none |
| gpt-5.2, gpt-5.2-codex, gpt-5.3-codex | 1.75 | 0.175 | 14 | (input) | none |
| gpt-5.2-pro | 21 | (input) | 168 | (input) | none |
| gpt-5.3-codex-spark | 0 | 0 | 0 | (n/a) | none; label "Research Preview" |
| gpt-5.4 | 2.50 | 0.25 | 15 | (input) | in 5, cached 0.50, out 22.50 |
| gpt-5.4-mini | 0.75 | 0.075 | 4.50 | (input) | none |
| gpt-5.4-nano | 0.20 | 0.02 | 1.25 | (input) | none |
| gpt-5.4-pro | 30 | (input) | 180 | (input) | in 60, out 270 |
| gpt-5.5 | 5 | 0.50 | 30 | (input) | in 10, cached 1, out 45 |
| gpt-5.5-pro | 30 | (input) | 180 | (input) | in 60, out 270 |
| gpt-5.6-sol | 4 | 0.40 | 20 | 5 | in 8, cached 0.80, write 10, out 30 |
| gpt-5.6-terra | 2 | 0.20 | 12 | 2.50 | in 4, cached 0.40, write 5, out 18 |
| gpt-5.6-luna | 0.20 | 0.02 | 1.20 | 0.25 | in 0.40, cached 0.04, write 0.50, out 1.80 |
| gpt-5.6-cyber | 12.50 | 1.25 | 75 | 15.625 | none |
| gpt-5.5-cyber | 12.50 | 1.25 | 75 | (input) | none |
| gpt-6-astra | 10 | 1 | 50 | 12.50 | in 20, cached 2, write 25, out 75 |
| gpt-6.1-sol, gpt-6.2-sol | 2 | 0.10 | 10 | 2.50 | in 4, cached 0.20, write 5, out 15 |
| gpt-6.1-terra | 1 | 0.05 | 5 | 1.25 | in 2, cached 0.10, write 2.50, out 7.50 |
| gpt-6-sol | 2 | 0.20 | 10 | 2.50 | in 4, cached 0.40, write 5, out 15 |
| gpt-6-luna | 0.10 | 0.01 | 0.50 | 0.125 | in 0.20, cached 0.02, write 0.25, out 0.75 |
| gpt-6.2-astra, gpt-6.3-astra | 8 | 0.40 | 40 | 10 | in 16, cached 0.80, write 20, out 60 |

Dated overrides (rows before the cutoff use the OLD rates; cutoffs are UTC midnight):
- gpt-5.6-sol before 2026-08-21: in 5, cached 0.50, write 6.25, out 30 (long: in 10, out 45).
- gpt-5.6-terra before 2026-07-30: in 2.50, cached 0.25, write 3.125, out 15 (long: out 22.50).
- gpt-5.6-luna before 2026-07-30: in 1, cached 0.10, write 1.25, out 6 (long: out 9).
(Long-context columns for the old rates follow the same x2 input/cached/write rule.)

Codex normalization (`normalizeCodexModel`): trim; strip `openai/`; aliases `gpt-5.6` ->
`gpt-5.6-sol`, `gpt-reserve` -> `gpt-5.6-luna`, `gpt-daybreak-blue-latest` -> `gpt-5.6-sol`,
`gpt-daybreak-red-latest` -> `gpt-5.6-cyber`; if the name is a key use it; else strip a trailing
`-YYYY-MM-DD` and use the base if it is a key; else keep as is (unpriced).

Optional Codex "Fast / Ultrafast" service tiers (`codexAPIFastMultiplier`, only when the log has a
`thread_settings_applied` event with `service_tier`): x2 for gpt-5.4, gpt-5.4-mini, gpt-5.6-*,
gpt-6.x; x2.5 for gpt-5.5; ultrafast x6 for gpt-6-astra/gpt-6.1-sol, and for gpt-6.2-* x3 before
2027-03-01 08:00 UTC (`1_803_888_000`) then x6. Fast pricing is skipped above 272k input unless the
model is in the gpt-6 family. Skip in v1; it affects API-list estimates only.

Caveat: these tables contain models dated through late 2026 and prices change; re-copy from
`CU/CostUsagePricing.swift` when implementing, and keep a test that asserts a handful of costs.

## 4. Pace

Upstream: `Core/UsagePace.swift` (math), `App/UsagePaceText.swift` (labels),
`App/UsageStore/UsageStore+HistoricalPace.swift` (`weeklyPace` gating),
`Core/Providers/ProviderDescriptor.swift` (`ProviderPaceCapability`),
`Core/Providers/Claude/ClaudeScopedWeeklyLimitMapper.swift` (scoped windows),
`Core/UsageFormatter.swift` (`resetCountdownDuration`, ~line 114).

### 4.1 Core math (`UsagePace.weekly`)

Inputs: `used%` (0...100, clamp), `resets_at`, `window_minutes` (default 10080 for weekly, 300 for
session), `now`.
```
duration = window_minutes*60;  until = resets_at - now
return None if resets_at missing, window_minutes <= 0, until <= 0, or until > duration
elapsed = clamp(duration - until, 0, duration)
expected = clamp(elapsed/duration*100, 0, 100)           // "expected used %"
actual   = clamp(used, 0, 100)
return None if elapsed == 0 && actual > 0
delta = actual - expected                                 // + = deficit (ahead of pace), - = reserve
```
Run-out projection:
```
if actual >= 100                  -> eta = 0 (runs out now)
else if elapsed > 0 && actual > 0 -> rate = actual/elapsed; candidate = (100-actual)/rate
        if candidate >= until     -> will_last_to_reset = true
        else                      -> eta = candidate seconds
else if elapsed > 0 && actual == 0 -> will_last_to_reset = true
speed_multiplier_to_reset = (100-actual) / (actual*until/elapsed)    // None unless both > 0
```
Our existing `runs_out.rs` is the same formula in integer seconds (`secs = (100-pct)*elapsed/pct`,
`OnPace` when `secs >= left`). Differences to close:
1. We return `LimitReached` at pct >= 100 (CodexBar: eta 0, label "Runs out now"). Equivalent.
2. We return `None` for `elapsed < 60`; CodexBar has no such floor but applies a floor on
   expected% instead (4.3). Keep ours or switch; do not stack both.
3. We hard-code `WEEK_SECS`; add a `window_secs` parameter so the 5-hour session works.
4. We round expected% to an integer; CodexBar keeps `f64` and rounds only for display.

### 4.2 Stages and labels

`stage(delta)`: |delta| <= 2 -> OnTrack; <= 6 -> Slightly Ahead/Behind; <= 12 -> Ahead/Behind;
else Far Ahead/Far Behind. Ahead = deficit (delta >= 0), Behind = reserve.

Left label (`detailLeftLabel`): `n = round(|delta|)`; `n == 0` or OnTrack -> "On pace"; any Ahead
stage -> "`n`% in deficit"; any Behind stage -> "`n`% in reserve".

Right label (`detailRightLabel`):
- `will_last_to_reset` -> "Lasts until reset"; for providers with the headroom hint (Codex) append
  " · 1.5x headroom" when `delta < -15` and `speed_multiplier >= 1.5` (Claude does not show the hint);
- else if `eta` -> weekly: "Runs out in <duration>" (or "Runs out now" when the countdown is 0);
  session: "Projected empty in <duration>" / "Projected empty now";
- optional " (N% risk)" suffix only for CodexBar's Codex historical pace (`runOutProbability`,
  rounded to nearest 5). Linear pace has no risk. Skip in v1.
Full summary string: "Pace: <left> · <right>" (or "Pace: <left>").

Duration (`resetCountdownDuration`): minutes = ceil(seconds/60), minimum 1 when seconds >= 1, "now"
when seconds < 1. Format: `Xd Yh` (if days and hours), `Xd Ym` (days, zero hours, minutes), `Xd`,
`Xh Ym`, `Xh`, `Ym`. Note this keeps minutes alongside hours ("2h 5m"), unlike our `label()` which
drops minutes once hours appear. Decide which style the Mini Display wants; the CodexBar one is the
reference for the "Runs out in" copy.

### 4.3 Gating (when pace is shown at all)

- `weeklyPace` (`UsageStore+HistoricalPace`): window exists, `remainingPercent > 0`, then the linear
  result; it is dropped (`None`) while `expected < 3%` (the first ~5 hours of a 7-day window) because
  the projection is noise. A caller can override with a `minimumElapsedPercent` floor.
- `sessionPace` (`UsagePaceText.sessionPace`): same call with default window 300 minutes, requires
  remaining > 0 and `expected >= 3` (about 9 minutes into the 5-hour window); not for synthetic
  placeholder windows. Claude's session rule accepts any window (`{ _, _ in true }`); Codex excludes
  windows whose length is exactly 7d or 30d.
- Claude lanes: primary = session (window <= 300 min), secondary = weekly, tertiary = weekly.
- Optional work-days mode (`workDays` 2...6, weekly windows only): expected% counts only
  Mon..workDays (ISO weekday <= workDays) local-day slices of the window, and the ETA is walked
  through work-day slices only. Skip in v1; flag as a possible setting.
- Codex "historical pace" (`HistoricalUsagePace.swift`, learned daily curve from the OpenAI web
  dashboard) needs dashboard data we do not have; skip.
- Monthly sentinel windows (30 days, Copilot etc.) are irrelevant here.

### 4.4 Fable / model-scoped weekly windows

CodexBar models these as extra named windows (`ClaudeScopedWeeklyLimitMapper`,
`Core/Providers/Claude/`): from the usage payload `limits[]` entries where `group == "weekly"` and
`kind == "weekly_scoped"`, with a finite `percent`, a non-empty `model_name`, not an "all models"
scope. Id `claude-weekly-scoped-<slug(model_id or model_name)>`, title "<name> only", window length
7 days, `resets_at` from the limit; duplicates by id dropped. When several are active,
`UsageSnapshot.claudeScopedWeeklyWindow` picks the one with the highest used %.
Where it matters for us:
- We already parse these into `UsageReading.models` and show Fable via `fable_reaches_week`
  (50% share rule, which is OUR product rule, not CodexBar's). Nothing to port for display.
- CodexBar computes weekly pace only for the main weekly window (`input.weeklyPace`); I did not find
  a pace call for scoped windows. They participate in quota warnings (4.5 and section 5) and
  the menu bar fallback. Recommendation: compute pace for the main weekly window only, and
  optionally the scoped window with the same function if we want a Fable pace tick.
- Claude notifiable scoped windows are those whose id starts `claude-weekly-scoped-` plus
  `claude-routines`.

### 4.5 Rust shape

```rust
pub enum Stage { OnTrack, SlightlyAhead, Ahead, FarAhead, SlightlyBehind, Behind, FarBehind }
pub struct UsagePace { stage: Stage, delta_pct: f64, expected_pct: f64, actual_pct: f64,
                       eta_secs: Option<i64>, will_last_to_reset: bool, speed_multiplier: Option<f64> }
pub fn pace(used_pct: f64, resets_at: DateTime<Utc>, window_secs: i64, now: DateTime<Utc>) -> Option<UsagePace>
pub fn weekly_pace(w:&Window, now) -> Option<UsagePace>      // 604_800 s, applies the expected >= 3 gate
pub fn session_pace(w:&Window, now) -> Option<UsagePace>     // 18_000 s, same gate
pub fn left_label(p:&UsagePace)->String; pub fn right_label(p:&UsagePace, ctx:PaceCtx)->Option<String>
pub fn countdown(secs:i64)->String                           // "2d 3h", "now"
```
Keep `runs_out.rs` as a thin wrapper (`runs_out()`/`expected_pct()` call `pace()`) so the existing
board-v2 call sites and tests keep compiling.

### 4.6 Integer vs float

`Window.pct` is `u32` (rounded). CodexBar's 2% on-track band and the 3% floor are tight enough that
rounded inputs shift stages by a point. Add `pct_f: Option<f64>` (the raw `utilization`) to `Window`
when parsing `oauth.rs` / `codex.rs` (`used_percent` is already numeric) rather than changing `pct`.

## 5. Quota warnings, predictive warnings, reset detection

Upstream: `App/UsageStore/UsageStore+QuotaWarnings.swift`, `App/SessionQuotaNotifications.swift`
(`QuotaWarningNotificationLogic`, `SessionQuotaNotificationLogic`),
`Core/Config/CodexBarConfig.swift` (`QuotaWarningThresholds`, ~line 518),
`App/PredictivePaceWarnings.swift`, `App/UsageStore/UsageStore+LimitResetCelebration.swift`,
`App/UsageStore/UsageStore+LimitResetBoundary.swift`, `App/LimitResetNotifications.swift`,
`App/ScreenConfettiOverlayController.swift` (pure UI), `App/UsageStore/UsageStore+PlanUtilization.swift`
(`areEquivalentPlanUtilizationResetBoundaries`, tolerance 2 min, line 39).
Everything here is pure local logic on readings we already poll. No network, no keychain.

### 5.1 Quota threshold warnings ("X% left")

- Work in REMAINING percent: `remaining = 100 - used`, clamped 0...100.
- Defaults `[50, 20]` (`QuotaWarningThresholds.defaults`); allowed range 0...99; sanitize =
  clamp, de-duplicate, sort descending, empty -> defaults; a threshold of 0 is "off"
  (`active()` drops 0). `resolved(upper, lower)`: the lower default is 20, or 0 when the chosen upper
  is below 20. Configurable per provider and per window lane (session, weekly).
- Lanes: session (primary) and weekly (secondary), plus each Claude scoped weekly window as its own
  lane keyed by window id. Claude's session lane only accepts a window of <= 360 minutes (or one
  with no stated length); a weekly window sitting in the primary slot is ignored for session
  warnings. Synthetic placeholder windows are ignored.
- State per key `(provider, lane, account, window_id)`: `{last_remaining, fired: set<int>, resets_at,
  observed_at}`.
- Algorithm per observation:
  1. `fired -= { t in fired : remaining > t }` (re-arm once usage recovers above a threshold; this is
     also what a window reset does, since remaining jumps to ~100);
  2. `eligible = { t in thresholds : remaining <= t and t not in fired }`;
  3. if `last_remaining` exists: `crossed = { t in eligible : last_remaining > t }`, post the
     SMALLEST crossed threshold (one notification even when two thresholds were crossed in one jump);
     with no previous value (first sample after launch): post `min(eligible)`;
  4. on posting: `fired |= { t in thresholds : t >= posted }` (the higher thresholds are consumed
     too, so a first sample at 15% left fires only the 20% alert, once);
  5. store `last_remaining = remaining`, `observed_at`, `resets_at`.
- Switching data source (`source` changes) or account resets the baseline to the new value without
  posting. Missing window: Claude session lane keeps its state; other lanes drop theirs.
- Copy: title "<Provider> <window> low", body "<N>% left (below <T>% ...)" (strings in
  `Resources/en.lproj/Localizable.strings`, keys `quota_warning_notification_*`).
- Notification id prefix `quota-warning-<provider>-<window>[-<id>]-<threshold>` (useful for
  replacing instead of stacking).

Depleted / restored (`SessionQuotaNotificationLogic`): `depleted` when `remaining <= 0.0001`;
transition `none -> depleted` fires once, `depleted -> not depleted` fires "restored". Codex ignores
observations older than the last one (`observedAt <= previous.observedAt`).

### 5.2 Predictive pace warnings ("on track to run out in ...")

Only for Claude and Codex, session and weekly lanes, using the pace of section 4.
`shouldNotify(pace)`: `!will_last_to_reset && eta > 0 && (run_out_probability ?? 1) >= 0.5`
(the linear pace has no probability, so it defaults to 1).
Dedupe key `(provider, account, lane, {window_minutes, resets_at})`, kept in a "notified" set:
- `will_last_to_reset` -> remove the key (re-arm; a slower pace should warn again if it worsens later);
- if the key is already notified -> no repeat; else insert and post once;
- "same cycle" reconciliation (`reconcileSiblingWindowKeys`): before testing, find notified keys with
  the same `(provider, account, lane)`. If any has equal `window_minutes` and `|resets_at - active
  resets_at| < max(window_minutes*60/2, 300) seconds` it is the same window (servers jitter or
  correct `resets_at`): replace it with the active key and do NOT re-alert. If none matches, a new
  cycle began: drop all sibling keys so the new window can warn again.
- Account discriminator: normalized email (`email:<lowercased>`), or a stable workspace key for
  Codex; with no account identity the check is skipped.
- Body: "...at this pace you will run out in <duration>" (`countdown(eta)`).
- Disabling the setting clears the provider's keys.

### 5.3 Limit reset detection ("confetti on reset")

CodexBar posts `codexbarSessionLimitReset` / `codexbarWeeklyLimitReset` when a window resets; the
UI (`ScreenConfettiOverlayController`) draws confetti and `LimitResetNotifications` posts a system
notification ("<Provider> <window> reset" with account name). Detector state per (provider, account,
series): `{was_above: bool, last_observed_at, reset_boundary, pending_low, ...}`.

Core rule (applies to sessions and to Claude weekly):
- `LIMIT_RESET_THRESHOLD = 1.0` (percent used). `above = used > 1.0`.
- Ignore any observation whose `observed_at <= last_observed_at` (stale/out-of-order).
- A reset fires when the previous sample was above 1% and the current is at or below 1%
  (`crossedBelowThreshold`) AND the reset boundary advanced: `boundary_advanced(prev, cur)` = prev
  missing (allowed), else cur present and `cur > prev` and not within 2 minutes of prev
  (equivalence tolerance 120 s). For sessions the advanced boundary is mandatory; this stops a
  transient low reading, or a drop with an unchanged `resets_at`, from celebrating.
- The stored boundary is NOT updated on a guarded sample that failed the boundary check (so a
  later genuine advance still triggers once).
- Claude-specific guards: (a) identity-less Claude samples (CLI probe, no account id) need a SECOND
  consecutive low sample before posting (`pending_low_confirmation`); (b) after a Claude weekly
  reset posts, the detector enters "recovery pending" and needs 2 consecutive observations above
  1% before it re-arms (`claudeWeeklyRecoveryObservationCount = 2`), so a flapping API cannot fire
  twice.
- Codex weekly is stricter (`codexWeeklyResetDecision`): fires when the previous sample was above 1%,
  current <= 5% used (`codexWeeklyAdvancedBoundaryResetThreshold`) AND the boundary advanced and a
  previous boundary exists; OR a delayed-confirmation path: baseline above 25% used, then a sample
  <= 5% with the SAME boundary and same plan, confirmed only when 60 s <= age <= 30 min later
  (`...CandidateMinimumAge/MaximumAge`); never after a plan change; each boundary posts once
  (`last_posted_reset_boundary`, 1 s match tolerance).
- Session "restored" notice: separate path (`prepareLimitResetNotification`) for depletion recovery;
  receipt keyed by boundary so it is not repeated for the same cycle.

Our current gap: `engine.rs` only sets `p.c = 1` and lets the firmware chime; there is no host
detector, so a desktop confetti/notification needs one. A minimal port is ~100 lines: state map,
`observe(provider, account, lane, used_f64, resets_at, observed_at) -> Option<ResetEvent>` with the
core rule plus the Claude guards; skip Codex delayed confirmation and plan tracking in v1 (accept
that Codex may miss a reset that lands as a near-zero sample with an unchanged boundary).

Rust shape:
```rust
pub struct QuotaWarnState { last_remaining: Option<f64>, fired: BTreeSet<u8>, observed_at: Option<DateTime<Utc>> }
pub fn crossed_threshold(prev: Option<f64>, cur: f64, thresholds:&[u8], fired:&BTreeSet<u8>) -> Option<u8>
pub struct PaceWarnKey { provider: Provider, account: String, lane: Lane, window_secs: i64, resets_at: DateTime<Utc> }
pub fn record_pace_observation(key, pace:&UsagePace, notified:&mut HashSet<PaceWarnKey>) -> bool
pub struct ResetDetector { /* per (account, lane) */ }
pub fn observe(&mut self, now_obs: Obs) -> Option<ResetEvent>
```
Drive all three from `Engine::on_poll_results`/`record_results` after `record_polled` (the engine already
tracks per-account `last` and a `usage_marks` rise detector), and expose events through a
`take_events()` drain like `take_desktop_chime()`.

## 6. Plan name and renewal date

### 6.1 Plan name ("Max 20x") - local, credentials we already read

Upstream: `Core/Providers/Claude/ClaudePlan.swift`, `docs/claude.md` ("Plan inference").

Source: the same OAuth credential blob we already read in `oauth.rs`
(`{"claudeAiOauth": {"accessToken", "expiresAt", "subscriptionType", "rateLimitTier", ...}}` in
`<config dir>/.credentials.json` or the macOS Keychain item `Claude Code-credentials[-<hash>]`).
`parse_credentials` currently drops `subscriptionType` and `rateLimitTier`; extend `Token` (or add a
`Plan` return) to keep them. No extra network call, no new keychain access.

Algorithm:
1. `plan = word-match(subscriptionType)`: lowercase, split on non-alphanumerics, first of
   `max, pro, team, enterprise, ultra` that appears as a word (`fromCompatibilityLoginMethod`);
2. else from `rateLimitTier`: lowercase substring match, first of `max, pro, team, enterprise`
   (`fromRateLimitTier`; "ultra" is NOT matched from the tier);
3. label = `"Claude " + Capitalized(plan)`; for `max`, if the tier words contain `max` followed by
   a word `<digits>x` (e.g. `default_claude_max_5x`, `default_claude_max_20x`), append it:
   "Claude Max 20x". Our UI can drop the "Claude " prefix.
4. `countsAsSubscription = plan != enterprise`.
Web-only extras (not available to us): `team_standard` -> "Team Standard", `team_tier_1` ->
"Team Premium" come from claude.ai `/api/account` seat tier.
Note our own `usage.rs` already records `SessionLimit::Absent` for verified Ultra accounts (the
`five_hour: null` signal), which is a different, endpoint-based way to know the plan family.

Codex plan: `plan_type` in the `wham/usage` response we already fetch (`codex.rs`), also JWT claims in
`~/.codex/auth.json`. Display map (`CodexProviderDescriptor.swift` ~line 45-55): `pro` -> Pro,
`prolite`/`pro_lite`/`pro-lite`/`pro lite` -> Pro Lite, `free_workspace` -> Free Workspace, `team` ->
Team, `business` -> Business, `education` -> Education, `enterprise` -> Enterprise, `edu` -> Edu, plus
`quorum`, `k12`. Do not infer multipliers from these ids. Already-readable labels ("Pro 10x") pass
through. `codex.rs` documents `plan_type` but does not expose it: small change.

### 6.2 Renewal date ("Plan renews: Jan 13, 2027") - needs credentials we do NOT have

Upstream: `Core/Providers/Claude/ClaudeWeb/ClaudeSubscriptionMetadata.swift`, `docs/claude.md`
("Optional subscription dates"), Localizable key `"Plan renews: %@"`.

Claude: `GET https://claude.ai/api/organizations/{org_id}/subscription_details`, authenticated with the
claude.ai WEB session cookie `sessionKey=...` (browser cookie or a manually pasted `Cookie:` header).
The OAuth token cannot call it ("OAuth credentials alone cannot fetch these dates"). The org id comes
from `GET https://claude.ai/api/account` (`memberships[].organization.uuid`, matched against the OAuth
profile `GET https://api.anthropic.com/api/oauth/profile` owner so a wrong account is never labelled).
Response schema that must all be present: `status` in {active, trialing, canceled}, and the keys
`next_charge_at`, `next_charge_date`, `plan_ending_at`, `plan_ending_before`. Renewal =
`next_charge_at ?? next_charge_date` only when no ending date exists and status is active/trialing;
`expires = plan_ending_at ?? plan_ending_before` wins over renewal. A 10-character value is a
date-only `yyyy-MM-dd` (UTC, strict) and must be shown as a calendar date (no time zone shift);
longer values are ISO 8601 instants. CodexBar budgets 2 s total, never fails usage on error, and
does not cache dates across refreshes.

Codex: the renewal date comes from the OpenAI WEB dashboard path (hidden WKWebView on chatgpt.com
with cookies; the page's subscription response has `active_until` and `will_renew`;
`OpenAISubscriptionMetadata.swift`, `OpenAIDashboardFetcher.fetchSubscriptionMetadata`, 8 s budget,
fallback `https://chatgpt.com/settings/billing`). We read only the CLI bearer token, which the
`wham/usage` endpoint accepts; whether the same token can fetch a subscription endpoint is untested
(CodexBar's bearer retry exists only as a 401 fallback on a cookie request). Treat Codex renewal
as unavailable unless the user opts in to a cookie flow.

Verdict: plan NAME is free (local credentials). Plan RENEWAL DATE needs claude.ai session cookies
(browser cookie import = Keychain "Chrome Safe Storage" style access and prompts, or a pasted
header) plus two extra HTTPS calls; do not ship it silently. Recommended: v1 shows the plan name
only; a later opt-in setting accepts a pasted `Cookie:` header per account, stored in our own
config (never in logs), with the CodexBar owner-verification checks.

## 7. Network and keychain matrix

| Feature | Local files only | Network | Keychain / secrets |
|---|---|---|---|
| Claude cost/tokens (2) | yes, `<dir>/projects/**/*.jsonl` | no | no |
| Codex cost/tokens | yes, `~/.codex/sessions` (+ `archived_sessions`) | no | no |
| Pricing, bundled tables (3) | yes | no | no |
| Pricing refresh from models.dev (not recommended) | no | `https://models.dev/api.json`, 24 h TTL | no |
| Pace, thresholds, predictive warnings, reset detection (4, 5) | yes, on readings we poll | no extra | no |
| Plan name, Claude | yes, from credentials | no extra | reads the credential item we already read |
| Plan name, Codex | yes, `plan_type` from existing `wham/usage` poll / auth.json | none extra | no |
| Plan renewal, Claude | no | claude.ai `/api/account`, `/api/organizations/{id}/subscription_details`, oauth profile | needs claude.ai sessionKey cookie |
| Plan renewal, Codex | no | chatgpt.com web dashboard / billing | needs chatgpt.com cookies |

## 8. Codex local cost scanning

Upstream: `CU/CostUsageScanner.swift` (very large, ~7,000 lines: discovery ~2296-3200, line parsing
~3723-4020, token_count handling `handleTokenCount` ~4709, delta helpers ~590-880),
`CU/CostUsageScanner+CodexFastJSON.swift`, `CU/CostUsageScanner+ForkCoverage.swift`,
`CU/CodexSubagentRolloutShape.swift`, `CU/CostUsageStore+CodexCache.swift`,
`Core/CostUsageFetcher.swift`, `docs/codex.md` ("Cost usage (local log scan)").
The Codex parser is the hardest part of CodexBar (parser revision 16): it handles forked sessions,
copied history prefixes, interleaved counters from several lineages, a SQLite request ledger,
priority tiers and sub-agent rollouts. A faithful port is not worth it. Port the core below and
accept small drift; document the dropped cases.

### 8.1 Where to read

Home = `$CODEX_HOME` (trimmed, if non-empty) else `~/.codex` (we already resolve this in `codex::default_dir`).
Roots: `<home>/sessions` and its sibling `<home>/archived_sessions`. Files:
- date partitions `sessions/YYYY/MM/DD/*.jsonl` for each day in [since-1 day, until+1 day];
- plus flat `*.jsonl` directly under the root, plus a legacy recursive walk;
- file names are `rollout-<timestamp>-<uuid>.jsonl`;
- a rollout that Codex has compressed (`X.jsonl.zst`) is never decompressed; if a cached plain
  copy once existed, keep its cached contribution, otherwise it is not counted;
- active-session lookback: also include files whose directory day is older when the file was
  modified in the last 30 days (`codexActiveSessionLookbackDays = 30`), since one long session
  keeps appending to a rollout started weeks ago;
- extension compare is case-insensitive.
Also skip `.zst`. Subagent threads (`isSubagentThread`) are separate rollout files and are counted.

### 8.2 Lines and fields

Line is `{"timestamp": "...", "type": ..., "payload": {...}}`. Relevant `type`s:
- `session_meta`: `payload.id` (session id), `forked_from_id`, `cwd`/project path;
- `turn_context`: `payload.model` (also `model_name`, or inside `payload.info`), `cwd`, `effort`,
  turn id. The latest `turn_context` model becomes the current model;
- `event_msg` with `payload.type == "token_count"` and `payload.info`:
  `info.last_token_usage` and `info.total_token_usage`, each
  `{input_tokens, cached_input_tokens (or cache_read_input_tokens), output_tokens, reasoning_output_tokens}`;
  model evidence in `info.model` / `info.model_name` / `payload.model` / root `model`;
- one-shot `codex exec` output without a `type`: a root `usage` (or under `data`/`result`/`response`)
  with `input_tokens|prompt_tokens|input` and `output_tokens|completion_tokens|output` (bare usage).
Counts are clamped >= 0; `reasoning` is clamped to <= output and is informational (it is part of
output, not additional).
Semantics (`docs/codex.md`): `input_tokens` INCLUDES cached tokens; example 120 input + 20 cached + 30
output = 150 tokens (`input + output`; cached and reasoning are subsets), and 100 input billed
uncached. So Codex `total_tokens = input + output`, unlike Claude.
Model for a row: current `turn_context` model, else the record's own model, else `"unknown"`
(unpriced). Day key from the event timestamp in the local calendar, as for Claude.

### 8.3 Delta algorithm (`handleTokenCount`, simplified)

`total_token_usage` is cumulative for the session; `last_token_usage` is the last request. Per file
keep `prev_total` (watermark/raw baseline) and a set of seen totals:
1. If `total` is present and has been seen before (exact triple input/cached/output): skip (replayed
   line).
2. Stale regression guard (`codexLooksLikeStaleRegression`): if any of input/cached/output fell below
   the watermark, and `cur_sum * 100 >= prev_sum * 98` or `cur_sum + 2*last_sum >= prev_sum`
   (sums include reasoning when both have it; skip when any sum is 0) then it is an out-of-order or
   stale snapshot: skip it, do not move the baseline.
3. Otherwise a drop below the watermark ("latch"): totals from interleaved lineages; fall back to
   `last` deltas guarded by containment (`codexContainedTotalDelta`). Simplification: use `last` and
   do not move the watermark down.
4. delta: if `last` present, use it, unless `total` is present, the total is >= the raw baseline in
   all three fields, and `total - baseline` is <= `last` in all three fields (then the total delta is
   authoritative: `codexShouldPreferTotalDelta`); if only `total`, `delta = max(0, total - baseline)`
   per field; with neither, ignore the line.
5. Skip rows whose delta input, cached and output are all 0.
6. Emit a row `(day, model, input, cached, output, timestamp)`; update baseline to `total`.
Forked sessions: a fork starts with its parent's counters; CodexBar subtracts the parent's totals
up to the fork timestamp (`CodexForkBaseline`). If `session_meta.forked_from_id` exists and the
parent file is scanned, subtract the parent total at `forked_from_timestamp`; if the parent is missing
the fork is a lower bound (CodexBar flags `hasSettledMissingParentGap`). Port only if forks are
common for our users; otherwise accept a possible overcount on forked sessions and flag it.

### 8.4 Dedupe, caching, aggregation

- Cross-file duplicate protection: a row key = `session_id | turn_id | event index | day | model |
  input | cached | output | timestamp_ms` (or a response id from the request ledger when present);
  archived copies of the same session share the key and are counted once.
- Cache per file `(fileID, mtime, size, parsed_bytes)` and resume appends from `parsed_bytes` exactly
  as for Claude (2.4); the per-file state must also store the baseline totals and seen set so a resume
  keeps correct deltas. Bump a `PARSER_REVISION` const to invalidate.
- Aggregation, "today", "30 days", per-day buckets, windows and top model are identical to 2.5-2.7
  with `total = input + output`, cost via 3.6 per ROW (delta), so the long-context test applies per
  request. Unknown/`unknown` model rows add tokens but no cost.
- Rust shape: `CodexRow { day, ts_ms, model, input, cached, output }`, `scan_codex(home, cache, range, tz)`,
  `codex_cost(row, table) -> Option<f64>`.

Coverage warning to show in the UI (from `docs/codex.md`): local logs miss work done elsewhere
(cloud tasks, other machines), so the dollar figure is an API-list-price ESTIMATE, not a bill, and
cannot be converted from the quota percentage.

## 9. Suggested porting order and risks

1. `pricing.rs` + tests (pure, quick). 2. `pace.rs` (extends what exists). 3. `warnings.rs` and
   `reset.rs` (pure state machines; port CodexBar's own test cases from `Tests/CodexBarTests/`
   `QuotaWarningNotificationLogicTests.swift` etc. as fixtures). 4. `cost/claude.rs` with the file
   cache. 5. `plan.rs` (name only). 6. `cost/codex.rs` (core delta algorithm only). 7. Renewal date
   only behind an opt-in cookie setting.

Risks and uncertainties:
- CodexBar is moving fast (Codex parser revision 16, tables edited weekly); pin the commit and diff
  `CostUsagePricing.swift` before each release. I read tables as of the pinned commit; I did not
  verify them against vendor pages.
- Pricing tables in CodexBar include models and dates in late 2026; some entries (e.g. gpt-6.x,
  Mythos) may be provisional. Treat unknown or recently added models as unpriced rather than guessing.
- Codex delta logic here is a deliberate simplification of ~1,500 lines of hardening; expect small
  differences in forked or interleaved sessions. Validate against CodexBar's own output on a real
  `~/.codex` directory before trusting totals.
- Claude "top model" and unpriced handling intentionally hide partial data; match that behaviour or
  the dashboard will show confident but wrong numbers.
- Local-day semantics need a time-zone setting; CodexBar can pin a cost-bucketing zone, defaults
  to the system zone. DST days are 23/25 hours.
- Windows-of-cost (2.6) assumes `resets_at` is accurate; early/banked resets shift boundaries.
- Plan renewal is not obtainable with the credentials we hold (6.2).
- I did not read the Linux/Qt integration (`Integrations/Linux/Shared/*.js`), the CLI renderer, or
  the widget code; they may restate the same rules but are not needed for the port.
