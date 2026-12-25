//! Model radar (ADR-020, docs/model-radar.md): compare `providers/*.toml` with the public
//! models.dev catalog (`https://models.dev/api.json`) and propose conservative edits.
//!
//! Pure functions over in-memory data: the `model-radar` bin reads the files, the workflow
//! downloads the JSON. Nothing here touches the network.
//!
//! * Prices (input, output, cache read/write) and limits (context, max output) of models we
//!   already list are updated in place, keeping comments and layout.
//! * New models (mapping policy `add`) are appended, marked `# from models.dev DATE, unverified`.
//! * Models missing upstream are reported, never deleted.
//! * Guard rails: a price that moves more than [`Options::max_ratio`]× or to/from 0 is listed
//!   under "needs check" and not applied; at most [`Options::max_changes`] edits per run;
//!   `# model-radar: pinned` opts a file or a model out.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Deserialize;

use crate::{ModelInfo, Provider, Registry};

/// The comment that opts a file (before the first `[[models]]`) or one model (inside or
/// directly above its `[[models]]` table) out of radar edits.
pub const PIN_MARKER: &str = "model-radar: pinned";

/// The mapping shipped with the repository (`crates/hub-registry/model-radar.toml`).
pub const DEFAULT_MAPPING: &str = include_str!("../model-radar.toml");

/// Largest source file the radar reads.
pub const MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

const SOURCE_REPO: &str = "https://github.com/sst/models.dev";

/// What to do with models upstream lists and we do not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewModels {
    /// Append them to our file (marked unverified).
    Add,
    /// Mention them in the summary only.
    #[default]
    Report,
    /// Do not look.
    Ignore,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapEntry {
    /// models.dev provider id.
    pub upstream: String,
    #[serde(default)]
    pub new_models: NewModels,
    /// Upstream model ids never proposed as new (exact, or a prefix ending in `*`).
    #[serde(default)]
    pub ignore_models: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// Our provider id → upstream entry.
    pub providers: BTreeMap<String, MapEntry>,
}

impl Mapping {
    pub fn parse(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| format!("mapping: {e}"))
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Today, `YYYY-MM-DD` (used in comments and for the recency window).
    pub date: String,
    /// Applied edits per run (price, limit and new-model changes together).
    pub max_changes: usize,
    /// New models appended per provider per run.
    pub max_new_per_provider: usize,
    /// A price change larger than this factor (either way) needs a person.
    pub max_ratio: f64,
    /// Only upstream models released within this many days count as new.
    pub new_within_days: i64,
    /// Price differences below this fraction are rounding (e.g. currency conversion): ignored.
    pub min_price_change: f64,
    /// Context / max-output differences below this fraction are ignored (1M vs 1,048,576).
    pub min_limit_change: f64,
}

impl Options {
    pub fn new(date: &str) -> Self {
        Self {
            date: date.to_string(),
            max_changes: 40,
            max_new_per_provider: 5,
            max_ratio: 5.0,
            new_within_days: 60,
            min_price_change: 0.01,
            min_limit_change: 0.05,
        }
    }
}

// ---- source (models.dev api.json) ----------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
struct SrcCost {
    input: Option<f64>,
    output: Option<f64>,
    cache_read: Option<f64>,
    cache_write: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SrcLimit {
    context: Option<f64>,
    output: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SrcModalities {
    #[serde(default)]
    input: Vec<String>,
    #[serde(default)]
    output: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SrcModel {
    name: Option<String>,
    release_date: Option<String>,
    tool_call: Option<bool>,
    reasoning: Option<bool>,
    attachment: Option<bool>,
    status: Option<String>,
    modalities: Option<SrcModalities>,
    cost: Option<SrcCost>,
    limit: Option<SrcLimit>,
}

struct SrcProvider {
    /// Model id → model. Ids are the keys of the `models` object.
    models: BTreeMap<String, SrcModel>,
}

/// Parse `api.json`, tolerating entries we cannot read (counted, not fatal).
fn parse_source(json: &str) -> Result<(BTreeMap<String, SrcProvider>, usize), String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("source is not JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or("source: expected a JSON object keyed by provider id")?;
    let mut out = BTreeMap::new();
    let mut bad = 0usize;
    for (pid, p) in obj {
        let Some(models) = p.get("models").and_then(|m| m.as_object()) else {
            bad += 1;
            continue;
        };
        let mut ms = BTreeMap::new();
        for (mid, m) in models {
            match serde_json::from_value::<SrcModel>(m.clone()) {
                Ok(sm) => {
                    ms.insert(mid.clone(), sm);
                }
                Err(_) => bad += 1,
            }
        }
        out.insert(pid.clone(), SrcProvider { models: ms });
    }
    if out.is_empty() {
        return Err("source has no providers".into());
    }
    Ok((out, bad))
}

// ---- report --------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum ChangeKind {
    /// `field` is the TOML key, e.g. `input_per_mtok`.
    Price {
        field: &'static str,
        old: f64,
        new: f64,
    },
    /// `context` or `max_output`.
    Limit {
        field: &'static str,
        old: u64,
        new: u64,
    },
    NewModel(NewModel),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewModel {
    pub id: String,
    pub name: Option<String>,
    pub release_date: Option<String>,
    pub context: u64,
    pub max_output: Option<u64>,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    pub caps: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Our provider id.
    pub provider: String,
    /// Our model id (for a new model: the upstream id).
    pub model: String,
    pub upstream_provider: String,
    pub upstream_model: String,
    pub kind: ChangeKind,
    /// Why it was not applied (guard rail), if it was not.
    pub reason: Option<String>,
    /// The provider's own page to check the number against.
    pub verify_url: Option<String>,
}

impl Change {
    pub fn source_url(&self) -> String {
        format!(
            "{SOURCE_REPO}/blob/HEAD/providers/{}/models/{}.toml",
            self.upstream_provider, self.upstream_model
        )
    }
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    /// Applied to the files.
    pub applied: Vec<Change>,
    /// Guard rail hit: listed, not applied.
    pub needs_check: Vec<Change>,
    /// Over the per-run or per-provider cap: listed, not applied.
    pub deferred: Vec<Change>,
    /// New upstream models for `report` providers: our provider → upstream ids.
    pub new_reported: BTreeMap<String, Vec<String>>,
    /// Models we list that upstream does not: our provider → our model ids.
    pub missing_upstream: BTreeMap<String, Vec<String>>,
    /// Pinned files (provider ids) and models (`provider/model`).
    pub pinned: Vec<String>,
    /// Mapping entries whose upstream id is not in the source: (ours, upstream).
    pub unknown_upstream: Vec<(String, String)>,
    /// Mapping entries without a provider file of ours.
    pub unknown_ours: Vec<String>,
    /// Providers compared.
    pub compared: usize,
    /// Source entries that could not be read.
    pub unreadable: usize,
    /// Differences below [`Options::min_price_change`] / [`Options::min_limit_change`].
    pub minor: usize,
}

impl Report {
    pub fn has_edits(&self) -> bool {
        !self.applied.is_empty()
    }
}

pub struct Outcome {
    pub report: Report,
    /// Files whose content changed: (file name, new content).
    pub edited: Vec<(String, String)>,
}

// ---- helpers -------------------------------------------------------------------------------

/// Days since 1970-01-01 for `YYYY-MM-DD` (also accepts `YYYY-MM`, as day 1).
fn days(date: &str) -> Option<i64> {
    let mut it = date.trim().split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next().map_or(Some(1), |d| d.parse().ok())?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn differs(a: f64, b: f64) -> bool {
    let diff = (a - b).abs();
    diff > 1e-9 && diff > 1e-6 * a.abs().max(b.abs())
}

/// Relative change, against the larger value (0 when both are 0).
fn rel_change(a: f64, b: f64) -> f64 {
    let m = a.abs().max(b.abs());
    if m == 0.0 {
        0.0
    } else {
        (a - b).abs() / m
    }
}

fn price_guard(old: f64, new: f64, max_ratio: f64) -> Option<String> {
    if !new.is_finite() || new < 0.0 {
        return Some("invalid upstream price".into());
    }
    if old > 0.0 && new == 0.0 {
        return Some("drops to 0".into());
    }
    if old == 0.0 && new > 0.0 {
        return Some("rises from 0 (we record no price)".into());
    }
    let ratio = old.max(new) / old.min(new);
    if ratio > max_ratio {
        return Some(format!("changes {ratio:.1}x (limit {max_ratio}x)"));
    }
    None
}

fn limit(v: Option<f64>) -> Option<u64> {
    v.filter(|v| v.is_finite() && *v >= 1.0).map(|v| v as u64)
}

fn ignored(id: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => id.starts_with(prefix),
        None => id == p,
    })
}

/// The first URL of the first `# verified:` line, else the provider's docs.
fn verify_url(src: &str, p: &Provider) -> Option<String> {
    src.lines()
        .filter(|l| l.starts_with("# verified:"))
        .flat_map(|l| l.split_whitespace())
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(str::to_string)
        .or_else(|| p.docs.clone())
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

fn is_header(line: &str) -> bool {
    line.trim_start().starts_with('[')
}

fn line_id(line: &str) -> Option<String> {
    let rest = line
        .trim()
        .strip_prefix("id")?
        .trim_start()
        .strip_prefix('=')?;
    let v: toml::Value = toml::from_str(&format!("v = {}", rest.trim())).ok()?;
    v.get("v")?.as_str().map(str::to_string)
}

/// (file pinned, ids of pinned models). Text based so comments anywhere count.
fn pins(src: &str) -> (bool, BTreeSet<String>) {
    let lines: Vec<&str> = src.lines().collect();
    let first_models = lines
        .iter()
        .position(|l| l.trim() == "[[models]]")
        .unwrap_or(lines.len());
    let file = lines[..first_models].iter().any(|l| l.contains(PIN_MARKER));
    let mut models = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        if l.trim() != "[[models]]" {
            continue;
        }
        // Comments directly above the header belong to this model.
        let mut pinned = lines[..i]
            .iter()
            .rev()
            .take_while(|l| is_comment(l))
            .any(|l| l.contains(PIN_MARKER));
        let mut id = None;
        let body: Vec<&str> = lines[i + 1..]
            .iter()
            .take_while(|l| !is_header(l))
            .copied()
            .collect();
        // Trailing comments right before the next header belong to the next model.
        let tail = body
            .iter()
            .rev()
            .take_while(|l| is_comment(l) || l.trim().is_empty())
            .count();
        for l in &body[..body.len() - tail] {
            pinned |= l.contains(PIN_MARKER);
            if id.is_none() {
                id = line_id(l);
            }
        }
        if let (true, Some(id)) = (pinned, id) {
            models.insert(id);
        }
    }
    (file, models)
}

fn caps_of(m: &SrcModel) -> Vec<&'static str> {
    let mut caps = Vec::new();
    if m.tool_call == Some(true) {
        caps.push("tools");
    }
    let image_in = m
        .modalities
        .as_ref()
        .is_some_and(|x| x.input.iter().any(|i| i == "image"));
    if image_in || m.attachment == Some(true) && m.modalities.is_none() {
        caps.push("vision");
    }
    caps.push("streaming");
    if m.reasoning == Some(true) {
        caps.push("thinking");
    }
    if m.cost.as_ref().is_some_and(|c| c.cache_read.is_some()) {
        caps.push("prompt_cache");
    }
    caps
}

// ---- comparison ----------------------------------------------------------------------------

struct Ctx<'a> {
    ours: &'a str,
    up_id: &'a str,
    verify: Option<String>,
}

impl Ctx<'_> {
    fn change(&self, model: &str, up_model: &str, kind: ChangeKind) -> Change {
        Change {
            provider: self.ours.to_string(),
            model: model.to_string(),
            upstream_provider: self.up_id.to_string(),
            upstream_model: up_model.to_string(),
            kind,
            reason: None,
            verify_url: self.verify.clone(),
        }
    }
}

fn compare_model(
    ctx: &Ctx,
    ours: &ModelInfo,
    up_key: &str,
    up: &SrcModel,
    opts: &Options,
    minor: &mut usize,
) -> Vec<Change> {
    let mut out = Vec::new();
    let cost = up.cost.clone().unwrap_or_default();
    let prices: [(&'static str, Option<f64>, Option<f64>); 4] = [
        ("input_per_mtok", Some(ours.input_per_mtok), cost.input),
        ("output_per_mtok", Some(ours.output_per_mtok), cost.output),
        (
            "cache_read_per_mtok",
            ours.cache_read_per_mtok,
            cost.cache_read,
        ),
        (
            "cache_write_per_mtok",
            ours.cache_write_per_mtok,
            cost.cache_write,
        ),
    ];
    for (field, old, new) in prices {
        let (Some(old), Some(new)) = (old, new) else {
            continue;
        };
        if !differs(old, new) {
            continue;
        }
        if rel_change(old, new) < opts.min_price_change {
            *minor += 1;
            continue;
        }
        let mut c = ctx.change(&ours.id, up_key, ChangeKind::Price { field, old, new });
        c.reason = price_guard(old, new, opts.max_ratio);
        out.push(c);
    }
    let lim = up.limit.clone().unwrap_or_default();
    let mut small = |old: u64, new: u64| {
        let tiny = rel_change(old as f64, new as f64) < opts.min_limit_change;
        if tiny {
            *minor += 1;
        }
        tiny
    };
    if let Some(new) = limit(lim.context) {
        if new != ours.context && !small(ours.context, new) {
            out.push(ctx.change(
                &ours.id,
                up_key,
                ChangeKind::Limit {
                    field: "context",
                    old: ours.context,
                    new,
                },
            ));
        }
    }
    if let (Some(old), Some(new)) = (ours.max_output, limit(lim.output)) {
        if new != old && !small(old, new) {
            out.push(ctx.change(
                &ours.id,
                up_key,
                ChangeKind::Limit {
                    field: "max_output",
                    old,
                    new,
                },
            ));
        }
    }
    out
}

/// A candidate new model, or `None` when it is not eligible (skipped silently).
fn new_model(id: &str, m: &SrcModel, today: Option<i64>, opts: &Options) -> Option<NewModel> {
    if m.status.as_deref() == Some("deprecated") {
        return None;
    }
    if let Some(mods) = &m.modalities {
        if !mods.output.iter().any(|o| o == "text") {
            return None;
        }
    }
    let released = m.release_date.as_deref().and_then(days)?;
    if let Some(today) = today {
        if today - released > opts.new_within_days {
            return None;
        }
    }
    let lim = m.limit.clone().unwrap_or_default();
    let context = limit(lim.context)?;
    let cost = m.cost.clone()?;
    let ok = |v: Option<f64>| v.filter(|v| v.is_finite() && *v >= 0.0);
    Some(NewModel {
        id: id.to_string(),
        name: m.name.clone().filter(|n| !n.trim().is_empty()),
        release_date: m.release_date.clone(),
        context,
        max_output: limit(lim.output),
        input: ok(cost.input)?,
        output: ok(cost.output)?,
        cache_read: ok(cost.cache_read),
        cache_write: ok(cost.cache_write),
        caps: caps_of(m),
    })
}

/// Compare every mapped provider and produce the edits.
pub fn run(
    source_json: &str,
    files: &[(String, String)],
    mapping: &Mapping,
    opts: &Options,
) -> Result<Outcome, String> {
    let (source, unreadable) = parse_source(source_json)?;
    let today = days(&opts.date);
    if today.is_none() {
        return Err(format!("--date '{}' is not YYYY-MM-DD", opts.date));
    }
    let mut report = Report {
        unreadable,
        ..Report::default()
    };
    let by_name: BTreeMap<&str, &str> = files
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();

    // Candidates, in application order: prices, then limits, then new models.
    let mut prices = Vec::new();
    let mut limits = Vec::new();
    let mut news = Vec::new();

    for (ours, entry) in &mapping.providers {
        let file = format!("{ours}.toml");
        let Some(src) = by_name.get(file.as_str()) else {
            report.unknown_ours.push(ours.clone());
            continue;
        };
        let Some(up) = source.get(&entry.upstream) else {
            report
                .unknown_upstream
                .push((ours.clone(), entry.upstream.clone()));
            continue;
        };
        let p = Registry::parse_provider(&file, src).map_err(|e| e.to_string())?;
        report.compared += 1;
        let (file_pinned, pinned_models) = pins(src);
        if file_pinned {
            report.pinned.push(ours.clone());
            continue;
        }
        let ctx = Ctx {
            ours,
            up_id: &entry.upstream,
            verify: verify_url(src, &p),
        };
        let up_lower: BTreeMap<String, &str> = up
            .models
            .keys()
            .map(|k| (k.to_ascii_lowercase(), k.as_str()))
            .collect();
        let mut known: BTreeSet<String> = BTreeSet::new();
        for m in &p.models {
            let names: Vec<String> = std::iter::once(&m.id)
                .chain(m.aliases.iter())
                .map(|n| n.to_ascii_lowercase())
                .collect();
            known.extend(names.iter().cloned());
            if pinned_models.contains(&m.id) {
                report.pinned.push(format!("{ours}/{}", m.id));
                continue;
            }
            let Some(up_key) = names.iter().find_map(|n| up_lower.get(n).copied()) else {
                report
                    .missing_upstream
                    .entry(ours.clone())
                    .or_default()
                    .push(m.id.clone());
                continue;
            };
            for c in compare_model(&ctx, m, up_key, &up.models[up_key], opts, &mut report.minor) {
                match (&c.kind, &c.reason) {
                    (_, Some(_)) => report.needs_check.push(c),
                    (ChangeKind::Price { .. }, None) => prices.push(c),
                    _ => limits.push(c),
                }
            }
        }
        if entry.new_models == NewModels::Ignore {
            continue;
        }
        let mut fresh: Vec<NewModel> = up
            .models
            .iter()
            .filter(|(id, _)| !known.contains(&id.to_ascii_lowercase()))
            .filter(|(id, _)| !ignored(id, &entry.ignore_models))
            .filter_map(|(id, m)| new_model(id, m, today, opts))
            .collect();
        fresh.sort_by(|a, b| {
            b.release_date
                .cmp(&a.release_date)
                .then_with(|| a.id.cmp(&b.id))
        });
        if entry.new_models == NewModels::Report {
            if !fresh.is_empty() {
                report
                    .new_reported
                    .insert(ours.clone(), fresh.into_iter().map(|m| m.id).collect());
            }
            continue;
        }
        let mut added = 0usize;
        for nm in fresh {
            let id = nm.id.clone();
            let free = nm.input == 0.0 && nm.output == 0.0;
            let mut c = ctx.change(&id, &id, ChangeKind::NewModel(nm));
            if free {
                c.reason = Some("upstream price is 0".into());
                report.needs_check.push(c);
            } else if added >= opts.max_new_per_provider {
                c.reason = Some(format!(
                    "more than {} new models for this provider",
                    opts.max_new_per_provider
                ));
                report.deferred.push(c);
            } else {
                added += 1;
                news.push(c);
            }
        }
    }

    // Apply up to the cap.
    let mut docs: BTreeMap<String, toml_edit::DocumentMut> = BTreeMap::new();
    for mut c in prices.into_iter().chain(limits).chain(news) {
        if report.applied.len() >= opts.max_changes {
            c.reason = Some(format!("more than {} changes in one run", opts.max_changes));
            report.deferred.push(c);
            continue;
        }
        let file = format!("{}.toml", c.provider);
        if !docs.contains_key(&file) {
            let doc = by_name[file.as_str()]
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| format!("{file}: {e}"))?;
            docs.insert(file.clone(), doc);
        }
        let doc = docs.get_mut(&file).expect("inserted above");
        apply(doc, &c, &opts.date).map_err(|e| format!("{file}: {e}"))?;
        report.applied.push(c);
    }

    let mut edited = Vec::new();
    for (file, doc) in docs {
        let out = doc.to_string();
        // A bad edit fails the run instead of reaching a PR.
        Registry::parse_provider(&file, &out)
            .map_err(|e| format!("edited file does not validate: {e}"))?;
        if out != by_name[file.as_str()] {
            edited.push((file, out));
        }
    }
    Ok(Outcome { report, edited })
}

fn set_keep_decor(item: &mut toml_edit::Item, new: toml_edit::Value) -> Result<(), String> {
    let v = item.as_value_mut().ok_or("expected a value")?;
    let decor = v.decor().clone();
    *v = new;
    *v.decor_mut() = decor;
    Ok(())
}

fn apply(doc: &mut toml_edit::DocumentMut, c: &Change, date: &str) -> Result<(), String> {
    let models = doc
        .get_mut("models")
        .and_then(|m| m.as_array_of_tables_mut())
        .ok_or("no [[models]] tables")?;
    match &c.kind {
        ChangeKind::Price { field, new, .. } => {
            let t = models
                .iter_mut()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(c.model.as_str()))
                .ok_or_else(|| format!("model {} not found", c.model))?;
            let item = t
                .get_mut(field)
                .ok_or_else(|| format!("{}: no {field} key", c.model))?;
            set_keep_decor(item, toml_edit::Value::from(*new))
        }
        ChangeKind::Limit { field, new, .. } => {
            let t = models
                .iter_mut()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(c.model.as_str()))
                .ok_or_else(|| format!("model {} not found", c.model))?;
            let item = t
                .get_mut(field)
                .ok_or_else(|| format!("{}: no {field} key", c.model))?;
            let n = i64::try_from(*new).map_err(|_| "limit too large")?;
            set_keep_decor(item, toml_edit::Value::from(n))
        }
        ChangeKind::NewModel(m) => {
            let mut t = toml_edit::Table::new();
            t.insert("id", toml_edit::value(m.id.as_str()));
            if let Some(name) = &m.name {
                t.insert("name", toml_edit::value(name.as_str()));
            }
            let ctx = i64::try_from(m.context).map_err(|_| "context too large")?;
            t.insert("context", toml_edit::value(ctx));
            if let Some(mo) = m.max_output.and_then(|v| i64::try_from(v).ok()) {
                t.insert("max_output", toml_edit::value(mo));
            }
            t.insert("input_per_mtok", toml_edit::value(m.input));
            t.insert("output_per_mtok", toml_edit::value(m.output));
            if let Some(v) = m.cache_read {
                t.insert("cache_read_per_mtok", toml_edit::value(v));
            }
            if let Some(v) = m.cache_write {
                t.insert("cache_write_per_mtok", toml_edit::value(v));
            }
            let caps: toml_edit::Array = m.caps.iter().copied().collect();
            t.insert("caps", toml_edit::value(caps));
            t.decor_mut()
                .set_prefix(format!("\n# from models.dev {date}, unverified\n"));
            models.push(t);
            Ok(())
        }
    }
}

// ---- summary -------------------------------------------------------------------------------

fn fmt_price(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0');
    let s = s.strip_suffix('.').unwrap_or(s);
    format!("${s}")
}

fn describe(c: &Change) -> String {
    match &c.kind {
        ChangeKind::Price { field, old, new } => {
            format!("`{field}` {} → {}", fmt_price(*old), fmt_price(*new))
        }
        ChangeKind::Limit { field, old, new } => format!("`{field}` {old} → {new}"),
        ChangeKind::NewModel(m) => {
            let mut s = format!(
                "new model, {} in / {} out, context {}",
                fmt_price(m.input),
                fmt_price(m.output),
                m.context
            );
            if let Some(d) = &m.release_date {
                let _ = write!(s, ", released {d}");
            }
            s
        }
    }
}

fn links(c: &Change) -> String {
    let mut s = format!("[models.dev]({})", c.source_url());
    if let Some(u) = &c.verify_url {
        let _ = write!(s, " · [provider]({u})");
    }
    s
}

fn table(out: &mut String, rows: &[Change], with_reason: bool) {
    if with_reason {
        out.push_str(
            "| Provider | Model | Change | Why not applied | Sources |\n|---|---|---|---|---|\n",
        );
    } else {
        out.push_str("| Provider | Model | Change | Sources |\n|---|---|---|---|\n");
    }
    for c in rows {
        let _ = write!(
            out,
            "| `{}` | `{}` | {} |",
            c.provider,
            c.model,
            describe(c)
        );
        if with_reason {
            let _ = write!(out, " {} |", c.reason.as_deref().unwrap_or(""));
        }
        let _ = writeln!(out, " {} |", links(c));
    }
    out.push('\n');
}

/// The PR body / job summary.
pub fn summary_markdown(r: &Report, opts: &Options) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## Model radar {}\n", opts.date);
    let _ = writeln!(
        out,
        "Compared {} providers of ours with [models.dev]({SOURCE_REPO}) (MIT). \
         **Every number below comes from a third-party catalog: check it on the provider's own \
         page before merging.** Nothing is merged automatically.\n",
        r.compared
    );
    let news = r
        .applied
        .iter()
        .filter(|c| matches!(c.kind, ChangeKind::NewModel(_)))
        .count();
    let _ = writeln!(
        out,
        "- Applied: **{}** ({} price/limit updates, {} new model(s))\n- Needs check (not applied): **{}**\n- Deferred (over the cap): {}\n- New models reported only: {}\n- Listed by us, missing upstream: {}\n- Ignored as rounding (price < {}%, limits < {}%): {}\n",
        r.applied.len(),
        r.applied.len() - news,
        news,
        r.needs_check.len(),
        r.deferred.len(),
        r.new_reported.values().map(Vec::len).sum::<usize>(),
        r.missing_upstream.values().map(Vec::len).sum::<usize>(),
        opts.min_price_change * 100.0,
        opts.min_limit_change * 100.0,
        r.minor,
    );
    if !r.needs_check.is_empty() {
        out.push_str("### Needs check (not applied)\n\n");
        table(&mut out, &r.needs_check, true);
    }
    let (updates, added): (Vec<Change>, Vec<Change>) = r
        .applied
        .iter()
        .cloned()
        .partition(|c| !matches!(c.kind, ChangeKind::NewModel(_)));
    if !updates.is_empty() {
        out.push_str("### Price and limit updates (applied)\n\n");
        table(&mut out, &updates, false);
    }
    if !added.is_empty() {
        out.push_str(
            "### New models (applied, marked `unverified`)\n\nCheck caps, aliases and prices; \
             add a `# verified:` source or delete the entry.\n\n",
        );
        table(&mut out, &added, false);
    }
    if !r.deferred.is_empty() {
        out.push_str("### Deferred (next run)\n\n");
        table(&mut out, &r.deferred, true);
    }
    if !r.new_reported.is_empty() {
        out.push_str("<details><summary>New upstream models at hosts and aggregators (not added)</summary>\n\n");
        for (p, ids) in &r.new_reported {
            let shown: Vec<String> = ids.iter().take(10).map(|i| format!("`{i}`")).collect();
            let more = ids.len().saturating_sub(10);
            let _ = write!(out, "- `{p}`: {}", shown.join(", "));
            if more > 0 {
                let _ = write!(out, " and {more} more");
            }
            out.push('\n');
        }
        out.push_str("\n</details>\n\n");
    }
    if !r.missing_upstream.is_empty() {
        out.push_str("<details><summary>Models we list that models.dev does not (report only, never deleted)</summary>\n\n");
        for (p, ids) in &r.missing_upstream {
            let ids: Vec<String> = ids.iter().map(|i| format!("`{i}`")).collect();
            let _ = writeln!(out, "- `{p}`: {}", ids.join(", "));
        }
        out.push_str("\n</details>\n\n");
    }
    if !r.pinned.is_empty() || !r.unknown_upstream.is_empty() || !r.unknown_ours.is_empty() {
        out.push_str("### Mapping and pins\n\n");
        if !r.pinned.is_empty() {
            let p: Vec<String> = r.pinned.iter().map(|i| format!("`{i}`")).collect();
            let _ = writeln!(
                out,
                "- Pinned (`# {PIN_MARKER}`), not compared: {}",
                p.join(", ")
            );
        }
        if !r.unknown_upstream.is_empty() {
            let p: Vec<String> = r
                .unknown_upstream
                .iter()
                .map(|(o, u)| format!("`{o}` → `{u}`"))
                .collect();
            let _ = writeln!(
                out,
                "- Upstream id not in models.dev (fix `crates/hub-registry/model-radar.toml`): {}",
                p.join(", ")
            );
        }
        if !r.unknown_ours.is_empty() {
            let p: Vec<String> = r.unknown_ours.iter().map(|i| format!("`{i}`")).collect();
            let _ = writeln!(
                out,
                "- Mapped but no `providers/<id>.toml`: {}",
                p.join(", ")
            );
        }
        out.push('\n');
    }
    if r.unreadable > 0 {
        let _ = writeln!(
            out,
            "{} source entries could not be read and were skipped.\n",
            r.unreadable
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_matches_known_dates() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2000-03-01"), Some(11_017));
        assert_eq!(
            days("2026-12-25").unwrap() - days("2026-10-26").unwrap(),
            60
        );
        assert_eq!(days("2026-12"), days("2026-12-01"));
        assert_eq!(days("nope"), None);
        assert_eq!(days("2026-13-01"), None);
    }

    #[test]
    fn guard_rails() {
        assert_eq!(price_guard(1.0, 1.2, 5.0), None);
        assert_eq!(price_guard(1.0, 5.0, 5.0), None);
        assert!(price_guard(1.0, 5.1, 5.0).is_some());
        assert!(price_guard(1.0, 0.1, 5.0).is_some());
        assert!(price_guard(1.0, 0.0, 5.0).is_some());
        assert!(price_guard(0.0, 1.0, 5.0).is_some());
        assert!(!differs(0.1, 0.1 + 1e-12));
        assert!(differs(0.1, 0.11));
    }

    #[test]
    fn pins_file_and_model() {
        let src = "# verified: x\nid = \"a\"\n\n[[models]]\nid = \"m1\"\n# model-radar: pinned\ncontext = 1\n\n# model-radar: pinned\n[[models]]\nid = \"m2\"\ncontext = 1\n\n[[models]]\nid = \"m3\" # model-radar: pinned\n\n[[models]]\nid = \"m4\"\n";
        let (file, models) = pins(src);
        assert!(!file);
        let v: Vec<&str> = models.iter().map(String::as_str).collect();
        assert_eq!(v, ["m1", "m2", "m3"]);
        let (file, _) = pins("# model-radar: pinned\nid = \"a\"\n[[models]]\nid = \"m\"\n");
        assert!(file);
    }

    #[test]
    fn shipped_mapping_parses_and_names_real_providers() {
        let m = Mapping::parse(DEFAULT_MAPPING).expect("mapping");
        assert!(m.providers.len() > 50);
        let reg = Registry::builtin();
        for (ours, e) in &m.providers {
            let p = reg
                .get(ours)
                .unwrap_or_else(|| panic!("model-radar.toml maps unknown provider {ours}"));
            assert!(
                !p.is_bridge(),
                "{ours}: CLI Bridge providers are not compared"
            );
            assert!(!e.upstream.trim().is_empty());
        }
    }
}
