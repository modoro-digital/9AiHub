//! Tool-call recovery (ADR-014): some models write a tool call as text instead of a
//! structured call. When the request declared tools and the *whole* text block is an
//! unambiguous call to one of them, with arguments that fit its schema, turn it into
//! real tool-use parts. On any doubt the text is left untouched.
//!
//! Recognised shapes (whole block, surrounding whitespace allowed):
//! - Hermes / Qwen: `<tool_call>{"name":…,"arguments":{…}}</tool_call>` (one or more)
//! - Mistral: `[TOOL_CALLS][{"name":…,"arguments":{…}}]` or `[TOOL_CALLS]name[ARGS]{…}`
//! - Llama 3.x: `<|python_tag|>{"name":…,"parameters":{…}}`
//! - one fenced block: ```` ```json ```` / ```` ```tool_call ```` / ```` ``` ```` + JSON
//! - bare JSON: a call object or an array of call objects
//!
//! A call object has `name` + `arguments`|`parameters` (+ optional `id`, `type`), or the
//! OpenAI shape `{"type":"function","function":{"name":…,"arguments":…}}`.

use hub_ir::{ChatResponse, ContentPart, StopReason, StreamEvent, Tool, ToolChoice};
use serde_json::{Map, Value};

use crate::util::tool_call_id;

/// Most text held back while a streamed block might still become a tool call.
pub const MAX_STREAM_HOLD_BYTES: usize = 64 * 1024;
/// Most calls recovered from one block.
const MAX_CALLS: usize = 16;

/// A call parsed out of text and validated against the declared tools.
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveredCall {
    pub name: String,
    pub input: Value,
}

/// Should recovery run for a request with these tools?
pub fn applies(tools: &[Tool], choice: Option<&ToolChoice>) -> bool {
    !tools.is_empty() && !matches!(choice, Some(ToolChoice::None))
}

/// Parse `text` as tool calls to `tools`. `None` unless every part of the text is a
/// valid call to a declared tool.
pub fn parse_tool_calls(text: &str, tools: &[Tool]) -> Option<Vec<RecoveredCall>> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let raw = if t.starts_with("<tool_call>") {
        parse_hermes(t)?
    } else if let Some(rest) = t.strip_prefix("[TOOL_CALLS]") {
        parse_mistral(rest.trim_start())?
    } else if let Some(rest) = t.strip_prefix("<|python_tag|>") {
        calls_from_json(rest.trim())?
    } else if t.starts_with("```") {
        parse_fenced(t)?
    } else if t.starts_with('{') || t.starts_with('[') {
        calls_from_json(t)?
    } else {
        return None;
    };
    if raw.is_empty() || raw.len() > MAX_CALLS {
        return None;
    }
    raw.into_iter()
        .map(|(name, args)| validate(&name, args, tools))
        .collect()
}

/// Replace a text-only answer with recovered tool calls. Returns how many were recovered.
pub fn recover_response(resp: &mut ChatResponse, tools: &[Tool]) -> usize {
    if resp
        .content
        .iter()
        .any(|p| matches!(p, ContentPart::ToolUse { .. }))
    {
        return 0;
    }
    let texts: Vec<usize> = resp
        .content
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p, ContentPart::Text { .. }))
        .map(|(i, _)| i)
        .collect();
    let [idx] = texts[..] else {
        return 0;
    };
    let ContentPart::Text { text, .. } = &resp.content[idx] else {
        return 0;
    };
    let Some(calls) = parse_tool_calls(text, tools) else {
        return 0;
    };
    let n = calls.len();
    let parts = calls
        .into_iter()
        .map(|c| ContentPart::tool_use(tool_call_id(), c.name, c.input));
    resp.content.splice(idx..=idx, parts);
    if matches!(
        resp.stop_reason,
        StopReason::EndTurn | StopReason::StopSequence
    ) {
        resp.stop_reason = StopReason::ToolUse;
    }
    n
}

// ------------------------------------------------------------------ parsers

fn parse_hermes(t: &str) -> Option<Vec<(String, Value)>> {
    let mut out = Vec::new();
    let mut rest = t;
    while !rest.is_empty() {
        let body = rest.strip_prefix("<tool_call>")?;
        let end = body.find("</tool_call>")?;
        let json = body[..end].trim();
        out.extend(calls_from_json(json)?);
        rest = body[end + "</tool_call>".len()..].trim_start();
    }
    Some(out)
}

fn parse_mistral(rest: &str) -> Option<Vec<(String, Value)>> {
    if rest.starts_with('[') || rest.starts_with('{') {
        return calls_from_json(rest);
    }
    // v11+ tokenizer: `name[ARGS]{...}` (repeated with `[TOOL_CALLS]` between calls).
    let mut out = Vec::new();
    for chunk in rest.split("[TOOL_CALLS]") {
        let (name, args) = chunk.trim().split_once("[ARGS]")?;
        let name = name.trim();
        if !valid_name(name) {
            return None;
        }
        let args: Value = serde_json::from_str(args.trim()).ok()?;
        out.push((name.to_string(), args));
    }
    Some(out)
}

fn parse_fenced(t: &str) -> Option<Vec<(String, Value)>> {
    let body = t.strip_prefix("```")?;
    let (lang, body) = body.split_once('\n')?;
    let lang = lang.trim().to_ascii_lowercase();
    if !matches!(
        lang.as_str(),
        "" | "json" | "tool_call" | "tool_code" | "tool"
    ) {
        return None;
    }
    let body = body.trim_end().strip_suffix("```")?;
    if body.contains("```") {
        return None;
    }
    calls_from_json(body.trim())
}

/// A JSON call object or an array of them (and nothing else).
fn calls_from_json(s: &str) -> Option<Vec<(String, Value)>> {
    let v: Value = serde_json::from_str(s).ok()?;
    match v {
        Value::Array(items) => items.into_iter().map(call_from_value).collect(),
        Value::Object(_) => Some(vec![call_from_value(v)?]),
        _ => None,
    }
}

fn call_from_value(v: Value) -> Option<(String, Value)> {
    let Value::Object(mut o) = v else {
        return None;
    };
    if let Some(Value::Object(f)) = o.get("function") {
        // OpenAI shape: {"type":"function","function":{...}} (+ optional id).
        if o.keys()
            .any(|k| !matches!(k.as_str(), "function" | "type" | "id"))
        {
            return None;
        }
        if o.get("type").is_some_and(|t| t != "function") {
            return None;
        }
        let f = f.clone();
        return call_from_value(Value::Object(f));
    }
    if o.keys().any(|k| {
        !matches!(
            k.as_str(),
            "name" | "arguments" | "parameters" | "id" | "type"
        )
    }) {
        return None;
    }
    if o.contains_key("arguments") && o.contains_key("parameters") {
        return None;
    }
    let name = o.remove("name")?.as_str()?.to_string();
    if !valid_name(&name) {
        return None;
    }
    let args = o
        .remove("arguments")
        .or_else(|| o.remove("parameters"))
        .unwrap_or(Value::Object(Map::new()));
    Some((name, args))
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && !n.chars().any(char::is_whitespace)
}

// --------------------------------------------------------------- validation

fn validate(name: &str, args: Value, tools: &[Tool]) -> Option<RecoveredCall> {
    let tool = tools.iter().find(|t| t.name == name)?;
    let args = match args {
        Value::String(s) => serde_json::from_str::<Value>(&s).ok()?,
        other => other,
    };
    let Value::Object(obj) = &args else {
        return None;
    };
    let schema = &tool.input_schema;
    if let Some(req) = schema.get("required").and_then(Value::as_array) {
        for k in req {
            if !obj.contains_key(k.as_str()?) {
                return None;
            }
        }
    }
    let props = schema.get("properties").and_then(Value::as_object);
    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
        let props = props?;
        if obj.keys().any(|k| !props.contains_key(k)) {
            return None;
        }
    }
    if let Some(props) = props {
        for (k, v) in obj {
            if let Some(ty) = props.get(k).and_then(|p| p.get("type")) {
                if !type_ok(ty, v) {
                    return None;
                }
            }
        }
    }
    Some(RecoveredCall {
        name: name.to_string(),
        input: args,
    })
}

fn type_ok(ty: &Value, v: &Value) -> bool {
    match ty {
        Value::String(t) => one_type_ok(t, v),
        Value::Array(ts) => ts
            .iter()
            .filter_map(Value::as_str)
            .any(|t| one_type_ok(t, v)),
        _ => true,
    }
}

fn one_type_ok(t: &str, v: &Value) -> bool {
    match t {
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => true,
    }
}

// ---------------------------------------------------------------- streaming

/// Prefixes (whitespace removed) that start a recognisable text tool call.
const MARKERS: &[&str] = &[
    "<tool_call>",
    "[TOOL_CALLS]",
    "<|python_tag|>",
    "{\"name\"",
    "{\"function\"",
    "{\"type\":\"function\"",
    "[{\"name\"",
    "[{\"function\"",
    "[{\"type\":\"function\"",
    "```json{\"name\"",
    "```json{\"function\"",
    "```json{\"type\":\"function\"",
    "```json[{",
    "```tool_call{",
    "```tool_code{",
    "```{\"name\"",
    "```{\"function\"",
    "```[{",
];

/// `Hold` while `text` may still turn into a tool call, `Release` when it cannot.
#[derive(Debug, PartialEq, Eq)]
enum Sniff {
    Hold,
    Release,
}

fn sniff(text: &str) -> Sniff {
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(40)
        .collect();
    if compact.is_empty() {
        return Sniff::Hold;
    }
    let plausible = MARKERS
        .iter()
        .any(|m| m.starts_with(compact.as_str()) || compact.starts_with(m));
    if plausible {
        Sniff::Hold
    } else {
        Sniff::Release
    }
}

#[derive(Debug)]
enum Phase {
    /// Waiting for the first text block.
    Waiting,
    /// Holding the first text block (index, held events, accumulated text).
    Holding {
        index: usize,
        held: Vec<StreamEvent>,
        text: String,
    },
    /// Nothing more to do: pass everything through (with an index shift).
    Done,
}

/// Stream filter: holds the first text block only while it looks like a tool call,
/// then either releases it unchanged or replaces it with tool-use blocks.
#[derive(Debug)]
pub struct StreamRecovery {
    tools: Vec<Tool>,
    phase: Phase,
    /// Added to every later block index after one text block became several calls.
    shift: usize,
    recovered: usize,
}

impl StreamRecovery {
    pub fn new(tools: Vec<Tool>) -> Self {
        Self {
            tools,
            phase: Phase::Waiting,
            shift: 0,
            recovered: 0,
        }
    }

    /// Number of calls recovered so far.
    pub fn recovered(&self) -> usize {
        self.recovered
    }

    /// Feed one upstream event; returns the events to forward now.
    pub fn push(&mut self, ev: StreamEvent) -> Vec<StreamEvent> {
        match std::mem::replace(&mut self.phase, Phase::Done) {
            Phase::Done => vec![self.shifted(ev)],
            Phase::Waiting => match ev {
                StreamEvent::TextStart { index } => {
                    self.phase = Phase::Holding {
                        index,
                        held: vec![ev],
                        text: String::new(),
                    };
                    Vec::new()
                }
                // A structured call or an error: nothing to recover.
                StreamEvent::ToolUseStart { .. } | StreamEvent::Error { .. } => vec![ev],
                other => {
                    self.phase = Phase::Waiting;
                    vec![other]
                }
            },
            Phase::Holding {
                index: idx,
                mut held,
                mut text,
            } => match ev {
                StreamEvent::TextDelta { index, text: ref t } if index == idx => {
                    text.push_str(t);
                    held.push(ev);
                    if text.len() > MAX_STREAM_HOLD_BYTES || sniff(&text) == Sniff::Release {
                        return held;
                    }
                    self.phase = Phase::Holding {
                        index: idx,
                        held,
                        text,
                    };
                    Vec::new()
                }
                StreamEvent::BlockStop { index } if index == idx => {
                    match parse_tool_calls(&text, &self.tools) {
                        Some(calls) => {
                            self.recovered = calls.len();
                            self.shift = calls.len() - 1;
                            let mut out = Vec::new();
                            for (i, c) in calls.into_iter().enumerate() {
                                let index = idx + i;
                                out.push(StreamEvent::ToolUseStart {
                                    index,
                                    id: tool_call_id(),
                                    name: c.name,
                                });
                                out.push(StreamEvent::ToolInputDelta {
                                    index,
                                    partial_json: c.input.to_string(),
                                });
                                out.push(StreamEvent::BlockStop { index });
                            }
                            out
                        }
                        None => {
                            held.push(ev);
                            held
                        }
                    }
                }
                // Usage does not reference blocks; forwarding it keeps counts live.
                StreamEvent::Usage { .. } => {
                    self.phase = Phase::Holding {
                        index: idx,
                        held,
                        text,
                    };
                    vec![ev]
                }
                // Anything else inside the held block (another block, a stop, an
                // error) means it is not a lone tool-call block.
                other => {
                    held.push(other);
                    held
                }
            },
        }
    }

    /// Flush at end of stream (an unfinished held block is released unchanged).
    pub fn finish(&mut self) -> Vec<StreamEvent> {
        match std::mem::replace(&mut self.phase, Phase::Done) {
            Phase::Holding { held, .. } => held,
            _ => Vec::new(),
        }
    }

    fn shifted(&self, ev: StreamEvent) -> StreamEvent {
        let s = self.shift;
        match ev {
            StreamEvent::Stop {
                stop_reason: StopReason::EndTurn | StopReason::StopSequence,
            } if self.recovered > 0 => StreamEvent::Stop {
                stop_reason: StopReason::ToolUse,
            },
            _ if s == 0 => ev,
            StreamEvent::TextStart { index } => StreamEvent::TextStart { index: index + s },
            StreamEvent::TextDelta { index, text } => StreamEvent::TextDelta {
                index: index + s,
                text,
            },
            StreamEvent::ThinkingStart { index } => StreamEvent::ThinkingStart { index: index + s },
            StreamEvent::ThinkingDelta { index, text } => StreamEvent::ThinkingDelta {
                index: index + s,
                text,
            },
            StreamEvent::ThinkingSignature { index, signature } => StreamEvent::ThinkingSignature {
                index: index + s,
                signature,
            },
            StreamEvent::RedactedThinking { index, data } => StreamEvent::RedactedThinking {
                index: index + s,
                data,
            },
            StreamEvent::ToolUseStart { index, id, name } => StreamEvent::ToolUseStart {
                index: index + s,
                id,
                name,
            },
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } => StreamEvent::ToolInputDelta {
                index: index + s,
                partial_json,
            },
            StreamEvent::BlockStop { index } => StreamEvent::BlockStop { index: index + s },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode_response, StreamEncoder};
    use hub_ir::{Usage, WireFormat};
    use serde_json::json;

    fn tools() -> Vec<Tool> {
        vec![
            Tool::new(
                "read_file",
                Some("Read a file".into()),
                json!({
                    "type": "object",
                    "properties": {"path": {"type": "string"}, "limit": {"type": "integer"}},
                    "required": ["path"],
                    "additionalProperties": false
                }),
            ),
            Tool::new(
                "get_weather",
                None,
                json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}),
            ),
        ]
    }

    fn one(text: &str) -> Option<RecoveredCall> {
        let v = parse_tool_calls(text, &tools())?;
        assert_eq!(v.len(), 1);
        v.into_iter().next()
    }

    #[test]
    fn hermes_qwen_format() {
        let c = one("<tool_call>\n{\"name\": \"read_file\", \"arguments\": {\"path\": \"a.rs\"}}\n</tool_call>")
            .unwrap();
        assert_eq!(c.name, "read_file");
        assert_eq!(c.input, json!({"path": "a.rs"}));
        let two = parse_tool_calls(
            "<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}</tool_call>\n\
             <tool_call>{\"name\":\"get_weather\",\"arguments\":{\"city\":\"Hanoi\"}}</tool_call>",
            &tools(),
        )
        .unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(two[1].name, "get_weather");
    }

    #[test]
    fn mistral_formats() {
        let c =
            one("[TOOL_CALLS] [{\"name\": \"get_weather\", \"arguments\": {\"city\": \"Paris\"}}]")
                .unwrap();
        assert_eq!(c.input, json!({"city": "Paris"}));
        let c = one("[TOOL_CALLS]get_weather[ARGS]{\"city\": \"Rome\"}").unwrap();
        assert_eq!(c.input, json!({"city": "Rome"}));
    }

    #[test]
    fn llama_formats() {
        let c =
            one("<|python_tag|>{\"name\": \"get_weather\", \"parameters\": {\"city\": \"Oslo\"}}")
                .unwrap();
        assert_eq!(c.name, "get_weather");
        let c = one("{\"name\": \"get_weather\", \"parameters\": {\"city\": \"Oslo\"}}").unwrap();
        assert_eq!(c.input, json!({"city": "Oslo"}));
    }

    #[test]
    fn fenced_and_openai_shapes_and_string_arguments() {
        let c = one(
            "```json\n{\"name\": \"read_file\", \"arguments\": \"{\\\"path\\\": \\\"x\\\"}\"}\n```",
        )
        .unwrap();
        assert_eq!(c.input, json!({"path": "x"}));
        let c = one(
            "{\"type\": \"function\", \"function\": {\"name\": \"read_file\", \"arguments\": {\"path\": \"y\", \"limit\": 5}}}",
        )
        .unwrap();
        assert_eq!(c.input, json!({"path": "y", "limit": 5}));
    }

    #[test]
    fn negatives_leave_text_alone() {
        let t = tools();
        for text in [
            "",
            "Sure! I'll call read_file with {\"path\": \"a.rs\"}.",
            "Here is JSON: {\"name\": \"read_file\", \"arguments\": {\"path\": \"a\"}}",
            "<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}</tool_call> and then more prose",
            "{\"name\": \"delete_everything\", \"arguments\": {}}",
            "{\"name\": \"read_file\", \"arguments\": {}}",
            "{\"name\": \"read_file\", \"arguments\": {\"path\": 42}}",
            "{\"name\": \"read_file\", \"arguments\": {\"path\": \"a\", \"evil\": true}}",
            "{\"name\": \"read_file\", \"arguments\": \"not json\"}",
            "{\"name\": \"read_file\", \"arguments\": [1,2]}",
            "{\"name\": \"Alice\", \"age\": 30}",
            "{\"name\": \"read_file\", \"arguments\": {\"path\": \"a\"}, \"extra\": 1}",
            "```python\nprint({\"name\": \"read_file\"})\n```",
            "```json\n{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}\n```\nDone.",
            "[1, 2, 3]",
            "<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}",
        ] {
            assert!(parse_tool_calls(text, &t).is_none(), "should not recover: {text}");
        }
    }

    fn resp(text: &str) -> ChatResponse {
        ChatResponse {
            id: "r1".into(),
            model: "m".into(),
            content: vec![ContentPart::text(text)],
            stop_reason: StopReason::EndTurn,
            usage: Usage::default(),
        }
    }

    #[test]
    fn non_streaming_recovery_in_every_client_format() {
        let mut r = resp("<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"src/main.rs\"}}</tool_call>");
        assert_eq!(recover_response(&mut r, &tools()), 1);
        assert_eq!(r.stop_reason, StopReason::ToolUse);
        let oa = encode_response(WireFormat::OpenaiChat, &r);
        let call = &oa["choices"][0]["message"]["tool_calls"][0];
        assert_eq!(call["function"]["name"], "read_file");
        let args: Value =
            serde_json::from_str(call["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(args, json!({"path": "src/main.rs"}));
        assert_eq!(oa["choices"][0]["finish_reason"], "tool_calls");

        let an = encode_response(WireFormat::AnthropicMessages, &r);
        assert_eq!(an["content"][0]["type"], "tool_use");
        assert_eq!(an["content"][0]["input"]["path"], "src/main.rs");
        assert_eq!(an["stop_reason"], "tool_use");

        let rs = encode_response(WireFormat::OpenaiResponses, &r);
        let fc = rs["output"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["type"] == "function_call")
            .expect("function_call item");
        assert_eq!(fc["name"], "read_file");

        let gm = encode_response(WireFormat::Gemini, &r);
        let fcall = &gm["candidates"][0]["content"]["parts"][0]["functionCall"];
        assert_eq!(fcall["name"], "read_file");
        assert_eq!(fcall["args"]["path"], "src/main.rs");
    }

    #[test]
    fn non_streaming_skips_structured_or_mixed_answers() {
        let mut r = resp("{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}");
        r.content.push(ContentPart::tool_use(
            "t1",
            "read_file",
            json!({"path": "b"}),
        ));
        assert_eq!(recover_response(&mut r, &tools()), 0);
        let mut r = resp("Plain answer.");
        assert_eq!(recover_response(&mut r, &tools()), 0);
        assert_eq!(r.stop_reason, StopReason::EndTurn);
        assert!(!applies(&tools(), Some(&ToolChoice::None)));
        assert!(!applies(&[], None));
    }

    fn run(rec: &mut StreamRecovery, evs: Vec<StreamEvent>) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        for e in evs {
            out.extend(rec.push(e));
        }
        out.extend(rec.finish());
        out
    }

    fn deltas(index: usize, text: &str, chunk: usize) -> Vec<StreamEvent> {
        let chars: Vec<char> = text.chars().collect();
        chars
            .chunks(chunk)
            .map(|c| StreamEvent::TextDelta {
                index,
                text: c.iter().collect(),
            })
            .collect()
    }

    #[test]
    fn streaming_recovers_split_tool_call() {
        let mut rec = StreamRecovery::new(tools());
        let mut evs = vec![
            StreamEvent::Start {
                id: "x".into(),
                model: "m".into(),
            },
            StreamEvent::TextStart { index: 0 },
        ];
        evs.extend(deltas(
            0,
            "<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}</tool_call>\
             <tool_call>{\"name\":\"get_weather\",\"arguments\":{\"city\":\"Hue\"}}</tool_call>",
            3,
        ));
        evs.push(StreamEvent::BlockStop { index: 0 });
        evs.push(StreamEvent::Stop {
            stop_reason: StopReason::EndTurn,
        });
        let out = run(&mut rec, evs);
        assert_eq!(rec.recovered(), 2);
        assert!(!out
            .iter()
            .any(|e| matches!(e, StreamEvent::TextDelta { .. })));
        assert!(
            matches!(&out[1], StreamEvent::ToolUseStart { index: 0, name, .. } if name == "read_file")
        );
        assert!(
            matches!(&out[4], StreamEvent::ToolUseStart { index: 1, name, .. } if name == "get_weather")
        );
        assert_eq!(
            out.last(),
            Some(&StreamEvent::Stop {
                stop_reason: StopReason::ToolUse
            })
        );

        // Encodes as a tool call in an OpenAI and an Anthropic stream.
        for fmt in [
            WireFormat::OpenaiChat,
            WireFormat::AnthropicMessages,
            WireFormat::OpenaiResponses,
        ] {
            let mut enc = StreamEncoder::new(fmt);
            let mut frames: String = out.iter().flat_map(|e| enc.encode(e)).collect();
            frames.extend(enc.finish());
            assert!(
                frames.contains("read_file") && frames.contains("get_weather"),
                "{fmt:?}"
            );
            assert!(!frames.contains("<tool_call>"), "{fmt:?}");
        }
    }

    #[test]
    fn streaming_prose_passes_through_immediately() {
        let mut rec = StreamRecovery::new(tools());
        assert!(rec.push(StreamEvent::TextStart { index: 0 }).is_empty());
        let out = rec.push(StreamEvent::TextDelta {
            index: 0,
            text: "Hel".into(),
        });
        assert_eq!(out.len(), 2, "released at the first non-marker text");
        let out = rec.push(StreamEvent::TextDelta {
            index: 0,
            text: "lo".into(),
        });
        assert_eq!(out.len(), 1);
        assert_eq!(rec.recovered(), 0);
    }

    #[test]
    fn streaming_code_block_and_bad_calls_are_released_unchanged() {
        for text in [
            "```rust\nfn main() {}\n```",
            "{\"answer\": 42}",
            "<tool_call>{\"name\":\"nope\",\"arguments\":{}}</tool_call>",
        ] {
            let mut rec = StreamRecovery::new(tools());
            let mut evs = vec![StreamEvent::TextStart { index: 0 }];
            evs.extend(deltas(0, text, 4));
            evs.push(StreamEvent::BlockStop { index: 0 });
            let out = run(&mut rec, evs.clone());
            assert_eq!(out, evs, "{text}");
            assert_eq!(rec.recovered(), 0);
        }
    }

    #[test]
    fn streaming_hold_is_bounded_and_structured_calls_bypass() {
        let mut rec = StreamRecovery::new(tools());
        rec.push(StreamEvent::TextStart { index: 0 });
        let mut released = Vec::new();
        released.extend(rec.push(StreamEvent::TextDelta {
            index: 0,
            text: "{\"name\"".into(),
        }));
        assert!(released.is_empty());
        let big = format!(": \"{}", "x".repeat(MAX_STREAM_HOLD_BYTES));
        released.extend(rec.push(StreamEvent::TextDelta {
            index: 0,
            text: big,
        }));
        assert_eq!(released.len(), 3, "start + two deltas released at the cap");

        let mut rec = StreamRecovery::new(tools());
        let ev = StreamEvent::ToolUseStart {
            index: 0,
            id: "c".into(),
            name: "read_file".into(),
        };
        assert_eq!(rec.push(ev.clone()), vec![ev]);
        let t = StreamEvent::TextStart { index: 1 };
        assert_eq!(rec.push(t.clone()), vec![t]);
    }

    #[test]
    fn streaming_shifts_later_block_indexes() {
        let mut rec = StreamRecovery::new(tools());
        let mut evs = vec![StreamEvent::TextStart { index: 0 }];
        evs.extend(deltas(
            0,
            "[{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}},{\"name\":\"read_file\",\"arguments\":{\"path\":\"b\"}}]",
            7,
        ));
        evs.push(StreamEvent::BlockStop { index: 0 });
        evs.push(StreamEvent::TextStart { index: 1 });
        evs.push(StreamEvent::TextDelta {
            index: 1,
            text: "tail".into(),
        });
        evs.push(StreamEvent::BlockStop { index: 1 });
        let out = run(&mut rec, evs);
        assert_eq!(rec.recovered(), 2);
        assert!(out.contains(&StreamEvent::TextStart { index: 2 }));
        assert!(out.contains(&StreamEvent::BlockStop { index: 2 }));
    }
}
