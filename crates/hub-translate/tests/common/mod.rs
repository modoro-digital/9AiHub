//! Golden-fixture helpers. Set `BLESS=1` to (re)write golden files.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;

use hub_ir::{StreamEvent, WireFormat};
use hub_translate::{SseParser, StreamDecoder, StreamEncoder};
use pretty_assertions::assert_eq;
use serde_json::Value;

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub fn load_text(name: &str) -> String {
    std::fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"))
}

pub fn load_json(name: &str) -> Value {
    serde_json::from_str(&load_text(name)).unwrap_or_else(|e| panic!("bad JSON in {name}: {e}"))
}

fn bless() -> bool {
    std::env::var_os("BLESS").is_some()
}

/// Compare `actual` (after normalization) with a golden JSON file.
pub fn assert_json_golden(name: &str, actual: &Value) {
    let mut actual = actual.clone();
    Normalizer::default().normalize(&mut actual);
    let path = fixture_path(name);
    if bless() {
        let text = serde_json::to_string_pretty(&actual).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
        return;
    }
    let expected = load_json(name);
    assert_eq!(expected, actual, "golden mismatch: {name}");
}

/// Parse SSE text into (event, data-as-JSON-or-string) pairs, checking framing.
pub fn parse_frames(text: &str) -> Vec<(Option<String>, Value)> {
    assert!(
        text.is_empty() || text.ends_with("\n\n"),
        "SSE text must end with a blank line"
    );
    let mut out = Vec::new();
    for frame in text.split("\n\n").filter(|f| !f.is_empty()) {
        let mut event = None;
        let mut data = None;
        for line in frame.lines() {
            if let Some(e) = line.strip_prefix("event: ") {
                event = Some(e.to_string());
            } else if let Some(d) = line.strip_prefix("data: ") {
                assert!(data.is_none(), "multiple data lines in frame: {frame}");
                data = Some(
                    serde_json::from_str::<Value>(d).unwrap_or_else(|_| Value::String(d.into())),
                );
            } else {
                panic!("unexpected SSE line {line:?}");
            }
        }
        out.push((event, data.expect("frame without data")));
    }
    out
}

fn frames_to_value(text: &str) -> Value {
    Value::Array(
        parse_frames(text)
            .into_iter()
            .map(|(e, d)| serde_json::json!({"event": e, "data": d}))
            .collect(),
    )
}

/// Compare SSE output with a golden `.sse` file (semantically, per frame).
pub fn assert_sse_golden(name: &str, actual: &str) {
    let mut norm = Normalizer::default();
    let mut actual_frames = frames_to_value(actual);
    norm.normalize(&mut actual_frames);
    let path = fixture_path(name);
    if bless() {
        // Re-render normalized frames as SSE text.
        let mut text = String::new();
        for f in actual_frames.as_array().unwrap() {
            if let Some(e) = f["event"].as_str() {
                text.push_str(&format!("event: {e}\n"));
            }
            match &f["data"] {
                Value::String(s) => text.push_str(&format!("data: {s}\n\n")),
                d => text.push_str(&format!("data: {d}\n\n")),
            }
        }
        std::fs::write(&path, text).unwrap();
        return;
    }
    let mut expected = frames_to_value(&load_text(name));
    Normalizer::default().normalize(&mut expected);
    assert_eq!(expected, actual_frames, "SSE golden mismatch: {name}");
}

/// Replaces non-deterministic values (timestamps, synthesized ids).
#[derive(Default)]
pub struct Normalizer {
    ids: HashMap<String, String>,
}

fn is_synth(s: &str) -> Option<&'static str> {
    for prefix in [
        "call_",
        "msg_",
        "chatcmpl-",
        "gen-",
        "resp_",
        "rs_",
        "fc_",
        "ctc_",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if rest.len() == 24 && rest.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(prefix);
            }
        }
    }
    None
}

impl Normalizer {
    pub fn normalize(&mut self, v: &mut Value) {
        match v {
            Value::Object(m) => {
                for key in ["created", "created_at"] {
                    if let Some(c) = m.get_mut(key) {
                        if c.is_u64() {
                            *c = Value::from(0);
                        }
                    }
                }
                for (_, val) in m.iter_mut() {
                    self.normalize(val);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.normalize(x)),
            Value::String(s) => {
                if let Some(prefix) = is_synth(s) {
                    let n = self.ids.len();
                    let rep = self
                        .ids
                        .entry(s.clone())
                        .or_insert_with(|| format!("{prefix}SYNTH{n}"))
                        .clone();
                    *s = rep;
                }
            }
            _ => {}
        }
    }
}

/// Feed `text` through an SseParser in chunks of `chunk` bytes, then decode.
pub fn decode_stream(format: WireFormat, text: &[u8], chunk: usize) -> Vec<StreamEvent> {
    let mut parser = SseParser::new();
    let mut dec = StreamDecoder::new(format);
    let mut out = Vec::new();
    for piece in text.chunks(chunk.max(1)) {
        for ev in parser.push(piece) {
            out.extend(dec.feed(&ev).expect("decode"));
        }
    }
    for ev in parser.finish() {
        out.extend(dec.feed(&ev).expect("decode"));
    }
    out.extend(dec.finish());
    out
}

pub fn encode_stream(format: WireFormat, events: &[StreamEvent]) -> String {
    let mut enc = StreamEncoder::new(format);
    let mut s = String::new();
    for ev in events {
        for f in enc.encode(ev) {
            s.push_str(&f);
        }
    }
    for f in enc.finish() {
        s.push_str(&f);
    }
    s
}

/// IR events as JSON (for goldens).
pub fn events_json(events: &[StreamEvent]) -> Value {
    serde_json::to_value(events).unwrap()
}

/// Concatenate consecutive text/thinking/tool-input deltas so that streams
/// decoded with different chunkings can be compared.
pub fn coalesce(events: &[StreamEvent]) -> Vec<StreamEvent> {
    let mut out: Vec<StreamEvent> = Vec::new();
    for ev in events {
        match (out.last_mut(), ev) {
            (
                Some(StreamEvent::TextDelta { index: a, text: t }),
                StreamEvent::TextDelta { index: b, text },
            ) if a == b => t.push_str(text),
            (
                Some(StreamEvent::ThinkingDelta { index: a, text: t }),
                StreamEvent::ThinkingDelta { index: b, text },
            ) if a == b => t.push_str(text),
            (
                Some(StreamEvent::ToolInputDelta {
                    index: a,
                    partial_json: t,
                }),
                StreamEvent::ToolInputDelta {
                    index: b,
                    partial_json,
                },
            ) if a == b => t.push_str(partial_json),
            _ => out.push(ev.clone()),
        }
    }
    out
}
