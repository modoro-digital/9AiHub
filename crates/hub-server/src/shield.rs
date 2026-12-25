//! Secret Shield (ADR-015): mask secrets in the request before it leaves the
//! machine, and (in `mask_restore` mode) put them back in the answer.
//!
//! Detection rules are adapted from gitleaks' default config
//! (github.com/gitleaks/gitleaks, `config/gitleaks.toml`) and trufflehog's
//! detectors, plus an exact match of every provider key in the hub's secret
//! store. Values never leave this module except as the original text being
//! restored to the local client; logs, the route reason and the dashboard see
//! counts and types only.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use hmac::{Hmac, Mac};
use hub_ir::{ChatRequest, ChatResponse, ContentPart, StreamEvent};
use hub_store::{ShieldConfig, ShieldMode};
use parking_lot::{Mutex, RwLock};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Request header a client sends to skip the shield for one request.
pub const OPT_OUT_HEADER: &str = "x-9aihub-shield";
/// Longest placeholder (`[REDACTED:` + kind + `:` + 16 hex + `]`); bounds the
/// streaming hold-back.
pub const MAX_PLACEHOLDER: usize = 64;
/// Stored secrets shorter than this are not matched exactly (too many false hits).
const MIN_EXACT_LEN: usize = 8;

/// One detection rule.
struct Rule {
    kind: &'static str,
    re: Regex,
    /// Capture group holding the secret (0 = whole match).
    group: usize,
    /// The match must not be followed by a key character.
    boundary: bool,
    check: fn(&str) -> bool,
}

fn always(_: &str) -> bool {
    true
}

fn digits(s: &str) -> usize {
    s.chars().filter(char::is_ascii_digit).count()
}

fn letters(s: &str) -> usize {
    s.chars().filter(char::is_ascii_alphabetic).count()
}

/// Shannon entropy in bits per character.
pub(crate) fn entropy(s: &str) -> f64 {
    let mut counts: HashMap<char, usize> = HashMap::new();
    let mut n = 0usize;
    for c in s.chars() {
        *counts.entry(c).or_default() += 1;
        n += 1;
    }
    if n == 0 {
        return 0.0;
    }
    counts
        .values()
        .map(|&c| {
            let p = c as f64 / n as f64;
            -p * p.log2()
        })
        .sum()
}

fn classes(s: &str) -> usize {
    let lower = s.chars().any(|c| c.is_ascii_lowercase());
    let upper = s.chars().any(|c| c.is_ascii_uppercase());
    let digit = s.chars().any(|c| c.is_ascii_digit());
    let other = s.chars().any(|c| !c.is_ascii_alphanumeric());
    [lower, upper, digit, other].iter().filter(|b| **b).count()
}

fn mixed_key(s: &str) -> bool {
    digits(s) >= 2 && letters(s) >= 4 && entropy(s) >= 3.0
}

fn not_example(s: &str) -> bool {
    !s.contains("EXAMPLE")
}

fn aws_secret_ok(s: &str) -> bool {
    not_example(s) && digits(s) >= 1 && letters(s) >= 10 && entropy(s) >= 3.5
}

fn slack_ok(s: &str) -> bool {
    digits(s) >= 6
}

fn stripe_ok(s: &str) -> bool {
    digits(s) >= 2
}

fn pem_ok(s: &str) -> bool {
    let body = s
        .lines()
        .filter(|l| !l.contains("-----"))
        .collect::<String>();
    body.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/')
        .count()
        >= 64
}

/// Name of a `.env` variable that usually holds a secret.
fn secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "access_key",
        "private_key",
        "credential",
        "auth_key",
    ]
    .iter()
    .any(|w| n.contains(w))
        || n.ends_with("_key")
}

fn attribute_path() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)+$").expect("valid regex")
    })
}

/// A `.env` value that looks like a real secret, not a reference or placeholder.
pub(crate) fn env_value_ok(v: &str) -> bool {
    let n = v.chars().count();
    if !(8..=512).contains(&n) {
        return false;
    }
    if v.contains([
        '$', '<', '>', '(', ')', '[', ']', '{', '}', ',', ';', '`', '%',
    ]) {
        return false;
    }
    let lower = v.to_ascii_lowercase();
    const PLACEHOLDERS: &[&str] = &[
        "example",
        "changeme",
        "change_me",
        "change-me",
        "your",
        "xxxx",
        "****",
        "placeholder",
        "dummy",
        "redacted",
        "replace",
        "insert",
        "todo",
        "sample",
        "fixme",
        "secret_here",
        "notasecret",
    ];
    if PLACEHOLDERS.iter().any(|p| lower.contains(p)) {
        return false;
    }
    if attribute_path().is_match(v) {
        return false;
    }
    if v.starts_with("http://") || v.starts_with("https://") {
        // URLs are matched by the token rules if they embed a key.
        return false;
    }
    let e = entropy(v);
    let c = classes(v);
    (e >= 3.0 && c >= 2) || (n >= 12 && e >= 2.5 && c >= 3)
}

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let r = |kind, re: &str, group, boundary, check| Rule {
            kind,
            re: Regex::new(re).expect("valid shield regex"),
            group,
            boundary,
            check,
        };
        vec![
            r(
                "private_key",
                r"-----BEGIN[ A-Z0-9_-]{0,100}PRIVATE KEY(?: BLOCK)?-----[\s\S]+?-----END[ A-Z0-9_-]{0,100}PRIVATE KEY(?: BLOCK)?-----",
                0,
                false,
                pem_ok,
            ),
            r(
                "anthropic_key",
                r"\bsk-ant-[a-z]+[0-9]{2}-[A-Za-z0-9_\-]{40,}",
                0,
                true,
                always,
            ),
            r(
                "openai_key",
                r"\bsk-(?:proj|svcacct|admin|None)-[A-Za-z0-9_\-]{40,}",
                0,
                true,
                always,
            ),
            r(
                "openai_key",
                r"\bsk-[A-Za-z0-9]{20}T3BlbkFJ[A-Za-z0-9]{20}",
                0,
                true,
                always,
            ),
            r(
                "hub_key",
                r"\bsk-hub-[A-Za-z0-9_\-]{16,}",
                0,
                true,
                mixed_key,
            ),
            r("api_key", r"\bsk-[A-Za-z0-9]{32,}", 0, true, mixed_key),
            r(
                "google_api_key",
                r"\bAIza[0-9A-Za-z_\-]{35}",
                0,
                true,
                always,
            ),
            r(
                "aws_access_key_id",
                r"\b(?:A3T[A-Z0-9]|AKIA|ASIA|ABIA|ACCA)[A-Z2-7]{16}",
                0,
                true,
                not_example,
            ),
            r(
                "aws_secret_key",
                r#"(?i)(?:aws[_\-.]?secret[_\-.]?(?:access[_\-.]?)?key|secret[_\-.]?access[_\-.]?key)["']?\s*(?:=>|[:=])\s*["']?([A-Za-z0-9/+]{40})"#,
                1,
                true,
                aws_secret_ok,
            ),
            r(
                "github_token",
                r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{60,255})",
                0,
                true,
                always,
            ),
            r(
                "slack_token",
                r"\bxox[abposr]-[A-Za-z0-9\-]{10,250}",
                0,
                true,
                slack_ok,
            ),
            r(
                "stripe_key",
                r"\b[rs]k_(?:live|test)_[A-Za-z0-9]{10,99}",
                0,
                true,
                stripe_ok,
            ),
            r(
                "jwt",
                r"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}",
                0,
                true,
                always,
            ),
        ]
    })
}

fn env_rule() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?m)^[ \t]*(?:export[ \t]+)?([A-Za-z_][A-Za-z0-9_.\-]*)[ \t]*=[ \t]*["']?([^\s"'#]{8,512})["']?[ \t]*\r?$"#,
        )
        .expect("valid regex")
    })
}

fn placeholder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[REDACTED:[a-z_]{1,32}:[0-9a-f]{4,16}\]").expect("valid regex"))
}

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '/' || c == '+'
}

/// A detected secret: byte span and type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
}

/// Request-independent inputs: stored secrets, HMAC key, allowlist.
pub(crate) struct ShieldInputs {
    /// Exact values from the secret store (and the hub's own tokens).
    pub exact: Vec<String>,
    pub key: [u8; 32],
    pub allow: Arc<Vec<Regex>>,
}

/// Find secrets in `text` (non-overlapping, sorted).
#[cfg(test)]
pub(crate) fn find(text: &str, inputs: &ShieldInputs) -> Vec<Found> {
    find_with(text, inputs, &[])
}

/// [`find`], plus exact matches of `learned`: values already detected earlier in the
/// same request (see [`Masker::mask_str`]).
fn find_with(text: &str, inputs: &ShieldInputs, learned: &[&str]) -> Vec<Found> {
    let mut all: Vec<(Found, usize)> = Vec::new();
    for (order, rule) in rules().iter().enumerate() {
        for caps in rule.re.captures_iter(text) {
            let Some(m) = caps.get(rule.group) else {
                continue;
            };
            if rule.boundary && text[m.end()..].chars().next().is_some_and(key_char) {
                continue;
            }
            if !(rule.check)(m.as_str()) {
                continue;
            }
            all.push((
                Found {
                    start: m.start(),
                    end: m.end(),
                    kind: rule.kind,
                },
                order,
            ));
        }
    }
    let env_order = rules().len();
    for caps in env_rule().captures_iter(text) {
        let (Some(name), Some(v)) = (caps.get(1), caps.get(2)) else {
            continue;
        };
        if secret_name(name.as_str()) && env_value_ok(v.as_str()) {
            all.push((
                Found {
                    start: v.start(),
                    end: v.end(),
                    kind: "env_secret",
                },
                env_order,
            ));
        }
    }
    for s in &inputs.exact {
        for (i, _) in text.match_indices(s.as_str()) {
            all.push((
                Found {
                    start: i,
                    end: i + s.len(),
                    kind: "stored_secret",
                },
                // Exact matches win over a pattern match of the same span.
                0,
            ));
        }
    }
    for s in learned {
        for (i, _) in text.match_indices(s) {
            all.push((
                Found {
                    start: i,
                    end: i + s.len(),
                    kind: "known_secret",
                },
                0,
            ));
        }
    }
    all.retain(|(f, _)| {
        let v = &text[f.start..f.end];
        !inputs.allow.iter().any(|re| re.is_match(v))
    });
    all.sort_by(|(a, ao), (b, bo)| {
        a.start
            .cmp(&b.start)
            .then((b.end - b.start).cmp(&(a.end - a.start)))
            .then(ao.cmp(bo))
    });
    let mut out: Vec<Found> = Vec::new();
    for (f, _) in all {
        if out.last().is_some_and(|l| f.start < l.end) {
            continue;
        }
        out.push(f);
    }
    out
}

/// Per-request masking state. The placeholder map lives only as long as the
/// request (ADR-015); it is never logged, serialised or written to disk.
pub(crate) struct Masker<'a> {
    inputs: &'a ShieldInputs,
    /// placeholder → original value.
    map: HashMap<String, String>,
    /// original value → placeholder.
    by_value: HashMap<String, String>,
    /// Detections by type in this request (counted once per distinct value).
    pub counts: BTreeMap<&'static str, u32>,
    pub occurrences: u32,
}

impl<'a> Masker<'a> {
    pub fn new(inputs: &'a ShieldInputs) -> Self {
        Self {
            inputs,
            map: HashMap::new(),
            by_value: HashMap::new(),
            counts: BTreeMap::new(),
            occurrences: 0,
        }
    }

    /// Distinct secrets masked in this request.
    pub fn distinct(&self) -> usize {
        self.map.len()
    }

    fn placeholder(&mut self, kind: &'static str, value: &str) -> String {
        if let Some(p) = self.by_value.get(value) {
            return p.clone();
        }
        let mut mac =
            <Hmac<Sha256> as Mac>::new_from_slice(&self.inputs.key).expect("any key length");
        mac.update(kind.as_bytes());
        mac.update(&[0]);
        mac.update(value.as_bytes());
        let hex: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let mut chosen = None;
        for n in [4usize, 8, 16] {
            let p = format!("[REDACTED:{kind}:{}]", &hex[..n]);
            match self.map.get(&p) {
                None => {
                    chosen = Some(p);
                    break;
                }
                Some(v) if v == value => return p,
                Some(_) => {}
            }
        }
        let p = chosen.unwrap_or_else(|| format!("[REDACTED:{kind}:{}]", &hex[..16]));
        self.map.insert(p.clone(), value.to_string());
        self.by_value.insert(value.to_string(), p.clone());
        *self.counts.entry(kind).or_default() += 1;
        p
    }

    /// Masked copy of `text`, or `None` when it holds no secret.
    ///
    /// A value already detected earlier in this request is masked wherever it shows up
    /// again, even without the context its pattern needs (e.g. a password the model
    /// wrote as a placeholder, that the client got back restored and now resends
    /// bare in the assistant turn). This keeps masking prefix-stable (ADR-018): text
    /// at a position only depends on what comes before it, so earlier turns are sent
    /// byte for byte the same on every later turn.
    pub fn mask_str(&mut self, text: &str) -> Option<String> {
        let found = {
            let mut learned: Vec<&str> = self
                .by_value
                .keys()
                .map(String::as_str)
                .filter(|v| v.len() >= MIN_EXACT_LEN)
                .collect();
            learned.sort_unstable();
            find_with(text, self.inputs, &learned)
        };
        if found.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for f in found {
            out.push_str(&text[at..f.start]);
            let p = self.placeholder(f.kind, &text[f.start..f.end]);
            out.push_str(&p);
            self.occurrences += 1;
            at = f.end;
        }
        out.push_str(&text[at..]);
        Some(out)
    }

    fn mask_value(&mut self, v: &mut Value) {
        match v {
            Value::String(s) => {
                if let Some(m) = self.mask_str(s) {
                    *s = m;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.mask_value(x)),
            Value::Object(o) => o.values_mut().for_each(|x| self.mask_value(x)),
            _ => {}
        }
    }

    fn mask_parts(&mut self, parts: &mut [ContentPart]) {
        for p in parts {
            match p {
                ContentPart::Text { text, .. } => {
                    if let Some(m) = self.mask_str(text) {
                        *text = m;
                    }
                }
                ContentPart::ToolUse { input, .. } => self.mask_value(input),
                ContentPart::ToolResult { content, .. } => self.mask_parts(content),
                // Thinking must be echoed unchanged (signatures); images are not text.
                ContentPart::Thinking { .. }
                | ContentPart::RedactedThinking { .. }
                | ContentPart::Image { .. } => {}
            }
        }
    }

    /// Mask the whole request in place.
    pub fn mask_request(&mut self, req: &mut ChatRequest) {
        self.mask_parts(&mut req.system);
        for m in &mut req.messages {
            self.mask_parts(&mut m.content);
        }
    }

    pub fn into_restorer(self) -> Restorer {
        Restorer {
            map: Arc::new(self.map),
        }
    }
}

/// Puts masked values back into the answer for the local client.
#[derive(Clone)]
pub(crate) struct Restorer {
    map: Arc<HashMap<String, String>>,
}

impl Restorer {
    /// `text` with known placeholders replaced (`json` = escape for a JSON string body).
    fn restore(&self, text: &str, json: bool, count: &mut usize) -> Option<String> {
        if !text.contains("[REDACTED:") {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        let mut changed = false;
        for m in placeholder_re().find_iter(text) {
            let Some(orig) = self.map.get(m.as_str()) else {
                continue;
            };
            out.push_str(&text[at..m.start()]);
            if json {
                let quoted = serde_json::to_string(orig).unwrap_or_default();
                out.push_str(&quoted[1..quoted.len().saturating_sub(1)]);
            } else {
                out.push_str(orig);
            }
            at = m.end();
            changed = true;
            *count += 1;
        }
        if !changed {
            return None;
        }
        out.push_str(&text[at..]);
        Some(out)
    }

    fn restore_value(&self, v: &mut Value, count: &mut usize) {
        match v {
            Value::String(s) => {
                if let Some(r) = self.restore(s, false, count) {
                    *s = r;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.restore_value(x, count)),
            Value::Object(o) => o.values_mut().for_each(|x| self.restore_value(x, count)),
            _ => {}
        }
    }

    /// Restore placeholders in a complete answer; returns how many.
    pub fn restore_response(&self, resp: &mut ChatResponse) -> usize {
        let mut n = 0;
        for p in &mut resp.content {
            match p {
                ContentPart::Text { text, .. } => {
                    if let Some(r) = self.restore(text, false, &mut n) {
                        *text = r;
                    }
                }
                ContentPart::ToolUse { input, .. } => self.restore_value(input, &mut n),
                _ => {}
            }
        }
        n
    }

    pub fn stream(&self) -> StreamRestore {
        StreamRestore {
            r: self.clone(),
            held: BTreeMap::new(),
            restored: 0,
        }
    }
}

/// Longest suffix of `s` that could still grow into a placeholder.
fn held_suffix(s: &str) -> usize {
    let Some(i) = s.rfind('[') else {
        return 0;
    };
    let tail = &s[i..];
    if tail.len() <= MAX_PLACEHOLDER && could_be_placeholder(tail) {
        tail.len()
    } else {
        0
    }
}

/// `s` (starting with `[`) is a proper prefix of some `[REDACTED:kind:hex]`.
fn could_be_placeholder(s: &str) -> bool {
    const HEAD: &str = "[REDACTED:";
    if s.len() <= HEAD.len() {
        return HEAD.starts_with(s);
    }
    if !s.starts_with(HEAD) {
        return false;
    }
    let rest = &s[HEAD.len()..];
    let (kind, hex) = match rest.split_once(':') {
        Some((k, h)) => (k, Some(h)),
        None => (rest, None),
    };
    if kind.len() > 32 || !kind.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return false;
    }
    match hex {
        None => true,
        Some(h) => {
            !kind.is_empty()
                && h.len() <= 16
                && h.chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Text,
    Json,
}

/// Streaming restore filter on IR events (after tool-call recovery). Holds at
/// most [`MAX_PLACEHOLDER`] bytes per block.
pub(crate) struct StreamRestore {
    r: Restorer,
    held: BTreeMap<usize, (Held, String)>,
    restored: usize,
}

impl StreamRestore {
    pub fn restored(&self) -> usize {
        self.restored
    }

    fn delta(index: usize, kind: Held, s: String) -> StreamEvent {
        match kind {
            Held::Text => StreamEvent::TextDelta { index, text: s },
            Held::Json => StreamEvent::ToolInputDelta {
                index,
                partial_json: s,
            },
        }
    }

    fn feed(&mut self, index: usize, kind: Held, chunk: &str) -> Option<StreamEvent> {
        let mut buf = match self.held.remove(&index) {
            Some((_, h)) => h,
            None => String::new(),
        };
        buf.push_str(chunk);
        let keep = held_suffix(&buf);
        let tail = buf.split_off(buf.len() - keep);
        if !tail.is_empty() {
            self.held.insert(index, (kind, tail));
        }
        if buf.is_empty() {
            return None;
        }
        let out = self
            .r
            .restore(&buf, kind == Held::Json, &mut self.restored)
            .unwrap_or(buf);
        Some(Self::delta(index, kind, out))
    }

    fn flush(&mut self, index: usize) -> Option<StreamEvent> {
        let (kind, s) = self.held.remove(&index)?;
        Some(Self::delta(index, kind, s))
    }

    /// Flush everything still held (stream end).
    pub fn finish(&mut self) -> Vec<StreamEvent> {
        let idx: Vec<usize> = self.held.keys().copied().collect();
        idx.into_iter().filter_map(|i| self.flush(i)).collect()
    }

    pub fn push(&mut self, ev: StreamEvent) -> Vec<StreamEvent> {
        match ev {
            StreamEvent::TextDelta { index, text } => {
                self.feed(index, Held::Text, &text).into_iter().collect()
            }
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } => self
                .feed(index, Held::Json, &partial_json)
                .into_iter()
                .collect(),
            StreamEvent::BlockStop { index } => {
                let mut out: Vec<StreamEvent> = self.flush(index).into_iter().collect();
                out.push(StreamEvent::BlockStop { index });
                out
            }
            ev @ (StreamEvent::Stop { .. } | StreamEvent::Error { .. }) => {
                let mut out = self.finish();
                out.push(ev);
                out
            }
            ev => vec![ev],
        }
    }
}

/// Counts since start, by type (never values).
#[derive(Debug, Clone, Default, Serialize)]
pub struct ShieldStats {
    pub requests_scanned: u64,
    pub requests_masked: u64,
    pub secrets_masked: u64,
    pub by_type: BTreeMap<String, u64>,
    pub restored: u64,
}

/// Shared shield state: compiled allowlist cache and stats.
#[derive(Default)]
pub(crate) struct Shield {
    allow: RwLock<(Vec<String>, Arc<Vec<Regex>>)>,
    stats: Mutex<ShieldStats>,
}

impl Shield {
    fn allowlist(&self, patterns: &[String]) -> Arc<Vec<Regex>> {
        {
            let a = self.allow.read();
            if a.0 == patterns {
                return a.1.clone();
            }
        }
        let compiled: Vec<Regex> = patterns
            .iter()
            .filter_map(|p| match Regex::new(p) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::warn!(error = %e, "shield: invalid allowlist pattern ignored");
                    None
                }
            })
            .collect();
        let compiled = Arc::new(compiled);
        *self.allow.write() = (patterns.to_vec(), compiled.clone());
        compiled
    }

    /// Inputs for one request: stored provider keys and hub tokens, HMAC key, allowlist.
    pub fn inputs(&self, st: &crate::state::AppState, cfg: &ShieldConfig) -> ShieldInputs {
        let (admin, api, viewer) = {
            let c = st.config.read();
            (
                c.admin_token.clone(),
                c.api_key.clone(),
                c.viewer_token.clone(),
            )
        };
        let mut exact: Vec<String> = st
            .accounts()
            .iter()
            .filter_map(|a| st.secret(&a.id))
            .chain(st.secret(hub_store::DECISION_KEY_ID))
            .chain([admin.clone(), api])
            .chain(viewer)
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= MIN_EXACT_LEN)
            .collect();
        exact.sort();
        exact.dedup();
        let key: [u8; 32] = Sha256::digest(format!("9aihub-shield-v1\0{admin}")).into();
        ShieldInputs {
            exact,
            key,
            allow: self.allowlist(&cfg.allowlist),
        }
    }

    pub fn record(&self, m: &Masker<'_>) {
        let mut s = self.stats.lock();
        s.requests_scanned += 1;
        if m.distinct() > 0 {
            s.requests_masked += 1;
            for (k, n) in &m.counts {
                s.secrets_masked += u64::from(*n);
                *s.by_type.entry((*k).to_string()).or_default() += u64::from(*n);
            }
        }
    }

    pub fn record_restored(&self, n: usize) {
        if n > 0 {
            self.stats.lock().restored += n as u64;
        }
    }

    pub fn stats(&self) -> ShieldStats {
        self.stats.lock().clone()
    }
}

/// Whether the shield runs for this request.
pub(crate) fn applies(cfg: &ShieldConfig, opt_out: bool, hub_key: bool) -> bool {
    if cfg.mode == ShieldMode::Off {
        return false;
    }
    !(opt_out && !(hub_key && cfg.mandatory_for_hub_keys))
}

/// Route-reason note for the masked types.
pub(crate) fn note(m: &Masker<'_>) -> String {
    let n = m.distinct();
    let kinds: Vec<&str> = m.counts.keys().copied().collect();
    format!(
        "shield: masked {n} secret{} ({})",
        if n == 1 { "" } else { "s" },
        kinds.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_ir::{Message, Role, StopReason};
    use serde_json::json;

    fn inputs(exact: &[&str], allow: &[&str]) -> ShieldInputs {
        ShieldInputs {
            exact: exact.iter().map(|s| s.to_string()).collect(),
            key: [7; 32],
            allow: Arc::new(allow.iter().map(|p| Regex::new(p).unwrap()).collect()),
        }
    }

    fn kinds(text: &str) -> Vec<&'static str> {
        find(text, &inputs(&[], &[]))
            .into_iter()
            .map(|f| f.kind)
            .collect()
    }

    // Test fixtures are assembled at runtime so this file itself holds no
    // literal that a secret scanner would flag.
    fn fx(parts: &[&str]) -> String {
        parts.concat()
    }

    fn openai_proj() -> String {
        fx(&["sk-", "proj-", &"Ab3dE5fG7hJ9kL1mN".repeat(5)])
    }

    #[test]
    fn detects_each_pattern() {
        let cases: Vec<(String, &str)> = vec![
            (
                fx(&["sk-", "ant-api03-", &"xY9_zQ2-wR4tU6vB8nM0".repeat(5), "AA"]),
                "anthropic_key",
            ),
            (openai_proj(), "openai_key"),
            (
                fx(&[
                    "sk-",
                    "Ab3dE5fG7hJ9kL1mN2pQ",
                    "T3BlbkFJ",
                    "Zx8cV6bN4mL2kJ0hG9fD",
                ]),
                "openai_key",
            ),
            (fx(&["sk-", "0f8e7d6c5b4a39281706f5e4d3c2b1a0"]), "api_key"),
            (fx(&["sk-hub-", "u-4Rk9Qw2Ze7Ty1Ui3Op5As8Df"]), "hub_key"),
            (
                fx(&["AIza", "SyD3kF9-gH2_jK4lZ6xC8vB0nM1qW3eR5tY"]),
                "google_api_key",
            ),
            (fx(&["AKIA", "Z7QK4MXN2PLRT6WY"]), "aws_access_key_id"),
            (
                fx(&[
                    "aws_secret_access_key = ",
                    "q8Zk3Lm9Wx2Rt7Yp4Nc6Vb1Hs5Jd0Fg3Ka8Qe2Uo",
                ]),
                "aws_secret_key",
            ),
            (
                fx(&["ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"]),
                "github_token",
            ),
            (
                fx(&["gho_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"]),
                "github_token",
            ),
            (
                fx(&["ghs_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"]),
                "github_token",
            ),
            (
                fx(&[
                    "github_pat_",
                    "11ABCDEFG0123456789_",
                    &"aB3cD5eF7gH9".repeat(5),
                ]),
                "github_token",
            ),
            (
                fx(&[
                    "xoxb-",
                    "123456789012-1234567890123-AbCdEfGhIjKlMnOpQrStUvWx",
                ]),
                "slack_token",
            ),
            (
                fx(&["sk_", "live_", "51HxY2bC3dE4fG5hI6jK7lM8"]),
                "stripe_key",
            ),
            (
                fx(&["rk_", "live_", "51HxY2bC3dE4fG5hI6jK7lM8"]),
                "stripe_key",
            ),
            (
                fx(&[
                    "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
                    ".eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4ifQ",
                    ".SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
                ]),
                "jwt",
            ),
            (fx(&["DB_PASSWORD=", "Tr0ub4dor&3xK9q"]), "env_secret"),
            (
                fx(&["export API_TOKEN=\"", "q7Hk2Lp9Xz4Wm1Vr", "\""]),
                "env_secret",
            ),
        ];
        for (text, kind) in &cases {
            let wrapped = format!("before\n{text}\nafter");
            assert_eq!(kinds(&wrapped), vec![*kind], "{kind}: {text}");
        }
        let pem = fx(&[
            "-----BEGIN RSA PRIVATE KEY-----\n",
            &"MIIEowIBAAKCAQEAwJ3lK8Zq9mXvP2rT5yN7bH4dF6gJ1kL0sA8wE3cV2xB9nM\n".repeat(3),
            "-----END RSA PRIVATE KEY-----",
        ]);
        assert_eq!(kinds(&format!("key:\n{pem}\n")), vec!["private_key"]);
    }

    #[test]
    fn negatives_stay_untouched() {
        let samples = [
            "id = 550e8400-e29b-41d4-a716-446655440000",
            "commit 3f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39",
            "sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==",
            "use the sk- prefix for keys, e.g. sk-...",
            "AWS docs: AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "API_KEY=${OPENAI_API_KEY}",
            "DB_PASSWORD=changeme123",
            "SECRET_KEY=your-secret-key-here",
            "PASSWORD=postgres",
            "TOKEN=<paste token>",
            "password = os.environ['DB_PASSWORD']",
            "const token = process.env.GITHUB_TOKEN;",
            "SECRET_KEY=settings.base.secret",
            "API_KEY=12345678",
            "-----BEGIN PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----",
            "xoxb-your-token-here",
            "sk_test_placeholder",
            "let x = \"eyJhbGciOi\";",
            "The function sk_live_mode() returns true",
            "ghp_short",
            "PRIMARY_KEY_COLUMN=id",
        ];
        for s in samples {
            assert!(
                kinds(s).is_empty(),
                "false positive in: {s} -> {:?}",
                kinds(s)
            );
        }
    }

    #[test]
    fn exact_match_of_stored_provider_keys() {
        // A custom-format key no pattern knows.
        let stored = "zz-custom-provider-key-QWERTY-7788";
        let inp = inputs(&[stored], &[]);
        let text = format!("curl -H 'Authorization: Bearer {stored}' https://x");
        let f = find(&text, &inp);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].kind, "stored_secret");
        assert_eq!(&text[f[0].start..f[0].end], stored);
        // A stored key that also matches a pattern is reported once.
        let k = openai_proj();
        let inp = inputs(&[&k], &[]);
        let f = find(&format!("key {k}"), &inp);
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn placeholders_are_stable_and_distinct() {
        let inp = inputs(&[], &[]);
        let a = openai_proj();
        let b = fx(&["sk-", "proj-", &"Zz9yY8xX7wW6vV5uU".repeat(5)]);
        let mut m = Masker::new(&inp);
        let t1 = m.mask_str(&format!("A={a} B={b} again {a}")).unwrap();
        assert!(!t1.contains(&a) && !t1.contains(&b));
        let phs: Vec<&str> = placeholder_re()
            .find_iter(&t1)
            .map(|m| m.as_str())
            .collect();
        assert_eq!(phs.len(), 3);
        assert_eq!(phs[0], phs[2]);
        assert_ne!(phs[0], phs[1]);
        assert!(phs[0].starts_with("[REDACTED:openai_key:") && phs[0].len() == 26);
        assert_eq!(m.distinct(), 2);
        assert_eq!(m.occurrences, 3);
        // A new request (new masker) gives the same placeholder.
        let mut m2 = Masker::new(&inp);
        let t2 = m2.mask_str(&format!("x {a}")).unwrap();
        assert!(t2.contains(phs[0]));
        // Another HMAC key (another hub) gives another placeholder.
        let other = ShieldInputs {
            key: [9; 32],
            ..inputs(&[], &[])
        };
        let mut m3 = Masker::new(&other);
        assert!(!m3.mask_str(&format!("x {a}")).unwrap().contains(phs[0]));
    }

    #[test]
    fn allowlist_exempts_values() {
        let k = fx(&["sk_", "test_", "51HxY2bC3dE4fG5hI6jK7lM8"]);
        let inp = inputs(&[], &["^sk_test_"]);
        assert!(find(&format!("stripe {k}"), &inp).is_empty());
        let live = fx(&["sk_", "live_", "51HxY2bC3dE4fG5hI6jK7lM8"]);
        assert_eq!(find(&format!("stripe {live}"), &inp).len(), 1);
    }

    #[test]
    fn learned_values_are_masked_later_in_the_request_only() {
        // An `.env` value: only the `env_secret` rule finds it, and only after `NAME=`.
        let pw = fx(&["Qm7", "vX2", "pL9", "tR4", "zK8"]);
        let inp = inputs(&[], &[]);
        let turns = [
            format!("before: {pw}"),
            format!("DB_PASSWORD={pw}"),
            format!("restored by the hub: {pw}"),
        ];
        let mask_all = |n: usize| -> Vec<String> {
            let mut m = Masker::new(&inp);
            turns[..n]
                .iter()
                .map(|t| m.mask_str(t).unwrap_or_else(|| t.clone()))
                .collect()
        };
        let three = mask_all(3);
        // Before the value was seen it stays as it was; after, it is masked bare too.
        assert_eq!(three[0], turns[0]);
        assert!(
            !three[1].contains(&pw) && !three[2].contains(&pw),
            "{three:?}"
        );
        assert_eq!(
            placeholder_re().find(&three[1]).unwrap().as_str(),
            placeholder_re().find(&three[2]).unwrap().as_str()
        );
        // Prefix-stable (ADR-018): a shorter history masks to a prefix of a longer one.
        assert_eq!(mask_all(2)[..], three[..2]);
    }

    fn request_with(secret: &str) -> ChatRequest {
        ChatRequest {
            model: "hub/balanced".into(),
            system: vec![ContentPart::text(format!("sys {secret}"))],
            messages: vec![
                Message {
                    role: Role::User,
                    content: vec![ContentPart::text("read .env")],
                },
                Message {
                    role: Role::Assistant,
                    content: vec![
                        ContentPart::Thinking {
                            text: format!("thinking {secret}"),
                            signature: Some("sig".into()),
                        },
                        ContentPart::tool_use(
                            "t1",
                            "write",
                            json!({"path": ".env", "content": format!("OPENAI_API_KEY={secret}\n")}),
                        ),
                    ],
                },
                Message {
                    role: Role::User,
                    content: vec![ContentPart::ToolResult {
                        tool_use_id: "t1".into(),
                        content: vec![ContentPart::text(format!("wrote {secret}"))],
                        is_error: false,
                        cache_control: None,
                    }],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn masks_every_text_location_but_thinking() {
        let k = openai_proj();
        let inp = inputs(&[], &[]);
        let mut req = request_with(&k);
        let mut m = Masker::new(&inp);
        m.mask_request(&mut req);
        let s = serde_json::to_string(&req).unwrap();
        // Only the signed thinking block keeps the value.
        assert_eq!(s.matches(&k).count(), 1);
        assert!(s.contains("thinking sk-proj-"));
        assert_eq!(m.distinct(), 1);
        assert_eq!(m.occurrences, 3);
        assert_eq!(note(&m), "shield: masked 1 secret (openai_key)");
    }

    #[test]
    fn restore_non_streaming_text_and_tool_args() {
        let k = openai_proj();
        let inp = inputs(&[], &[]);
        let mut m = Masker::new(&inp);
        let masked = m.mask_str(&k).unwrap();
        let r = m.into_restorer();
        let mut resp = ChatResponse {
            id: "r".into(),
            model: "m".into(),
            content: vec![
                ContentPart::text(format!(
                    "Your key is {masked}. Unknown: [REDACTED:openai_key:0000]"
                )),
                ContentPart::tool_use(
                    "c1",
                    "write",
                    json!({"content": format!("OPENAI_API_KEY={masked}\n"), "n": 1}),
                ),
            ],
            stop_reason: StopReason::ToolUse,
            usage: Default::default(),
        };
        assert_eq!(r.restore_response(&mut resp), 2);
        let ContentPart::Text { text, .. } = &resp.content[0] else {
            panic!()
        };
        assert_eq!(
            text,
            &format!("Your key is {k}. Unknown: [REDACTED:openai_key:0000]")
        );
        let ContentPart::ToolUse { input, .. } = &resp.content[1] else {
            panic!()
        };
        assert_eq!(input["content"], format!("OPENAI_API_KEY={k}\n"));
    }

    fn run_stream(r: &Restorer, evs: Vec<StreamEvent>) -> (String, String, usize) {
        let mut s = r.stream();
        let mut out = Vec::new();
        for e in evs {
            out.extend(s.push(e));
        }
        out.extend(s.finish());
        let mut text = String::new();
        let mut json = String::new();
        for e in out {
            match e {
                StreamEvent::TextDelta { text: t, .. } => text.push_str(&t),
                StreamEvent::ToolInputDelta { partial_json, .. } => json.push_str(&partial_json),
                _ => {}
            }
        }
        (text, json, s.restored())
    }

    #[test]
    fn restore_streaming_with_split_placeholders() {
        let pem = fx(&[
            "-----BEGIN PRIVATE KEY-----\n",
            &"MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\n".repeat(2),
            "-----END PRIVATE KEY-----",
        ]);
        let k = openai_proj();
        let inp = inputs(&[], &[]);
        let mut m = Masker::new(&inp);
        let pk = m.mask_str(&k).unwrap();
        let pp = m.mask_str(&pem).unwrap();
        let r = m.into_restorer();
        // Split the text placeholder at every possible point.
        for cut in 1..pk.len() {
            let full = format!("key={pk} done [not a placeholder");
            let (a, b) = full.split_at(cut + 4);
            let evs = vec![
                StreamEvent::TextStart { index: 0 },
                StreamEvent::TextDelta {
                    index: 0,
                    text: a.into(),
                },
                StreamEvent::TextDelta {
                    index: 0,
                    text: b.into(),
                },
                StreamEvent::BlockStop { index: 0 },
                StreamEvent::Stop {
                    stop_reason: StopReason::EndTurn,
                },
            ];
            let (text, _, n) = run_stream(&r, evs);
            assert_eq!(
                text,
                format!("key={k} done [not a placeholder"),
                "cut {cut}"
            );
            assert_eq!(n, 1);
        }
        // Tool args split one char at a time; PEM newlines are JSON-escaped.
        let json_args = format!("{{\"content\":\"{pp}\"}}");
        let mut evs = vec![StreamEvent::ToolUseStart {
            index: 1,
            id: "c".into(),
            name: "write".into(),
        }];
        for ch in json_args.chars() {
            evs.push(StreamEvent::ToolInputDelta {
                index: 1,
                partial_json: ch.to_string(),
            });
        }
        evs.push(StreamEvent::BlockStop { index: 1 });
        let (_, json, n) = run_stream(&r, evs);
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["content"], pem);
        assert_eq!(n, 1);
        // An unfinished placeholder-like tail is released at the end.
        let (text, _, _) = run_stream(
            &r,
            vec![StreamEvent::TextDelta {
                index: 0,
                text: "trailing [REDACTED:open".into(),
            }],
        );
        assert_eq!(text, "trailing [REDACTED:open");
    }

    #[test]
    fn hold_back_is_bounded() {
        assert_eq!(
            held_suffix("abc [REDACTED:openai_key:3f"),
            "[REDACTED:openai_key:3f".len()
        );
        assert_eq!(held_suffix("abc [REDA"), 5);
        assert_eq!(held_suffix("abc [x"), 0);
        assert_eq!(held_suffix("abc [REDACTED:openai_key:3f2a] x"), 0);
        let long = format!("[REDACTED:{}", "a".repeat(80));
        assert_eq!(held_suffix(&long), 0);
    }

    #[test]
    fn applies_rules() {
        let mut c = ShieldConfig::default();
        assert!(applies(&c, false, false));
        assert!(!applies(&c, true, false));
        assert!(!applies(&c, true, true));
        c.mandatory_for_hub_keys = true;
        assert!(applies(&c, true, true));
        assert!(!applies(&c, true, false), "the owner can always opt out");
        c.mode = ShieldMode::Off;
        assert!(!applies(&c, false, true));
    }

    #[test]
    fn entropy_and_env_values() {
        assert!(entropy("aaaa") < 0.01);
        assert!((entropy("abcd") - 2.0).abs() < 1e-9);
        assert!(env_value_ok("Tr0ub4dor&3xK9q"));
        assert!(!env_value_ok("password"));
        assert!(!env_value_ok("a.b.c"));
    }
}
