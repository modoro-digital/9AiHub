//! Format-preserving config documents (JSON, TOML) and the generic
//! apply/revert engine that records exactly what 9AIHub changed.

use crate::fsutil;
use crate::ojson::J;
use crate::{ConnectError, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, Value};

/// A key path inside a config document, e.g. `["env", "ANTHROPIC_BASE_URL"]`.
pub type KeyPath = Vec<String>;

pub fn kp(parts: &[&str]) -> KeyPath {
    parts.iter().map(|s| s.to_string()).collect()
}

/// A value 9AIHub wants at `path`.
#[derive(Debug, Clone)]
pub struct Setting {
    pub path: KeyPath,
    pub value: serde_json::Value,
}

/// Serialized previous value of a key, in the document's own syntax.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub text: String,
    /// TOML only: the previous item was a `[table]` (restore as a table).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_table: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prev {
    pub path: KeyPath,
    /// `None`: the key did not exist before 9AIHub set it.
    pub previous: Option<Snapshot>,
}

/// Sidecar `<file>.9aihub.json`: what to undo on disconnect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct State {
    pub version: u32,
    pub client: String,
    pub entries: Vec<Prev>,
    /// Containers (objects/tables) 9AIHub created; removed on disconnect if
    /// they end up empty.
    pub created: Vec<KeyPath>,
}

impl State {
    pub fn load(config_file: &Path) -> Result<Option<State>> {
        let path = fsutil::state_path(config_file);
        match fsutil::read_opt(&path)? {
            None => Ok(None),
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| ConnectError::Parse {
                    path: path.display().to_string(),
                    message: e.to_string(),
                }),
        }
    }

    pub fn save(&self, config_file: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| ConnectError::Parse {
            path: fsutil::state_path(config_file).display().to_string(),
            message: e.to_string(),
        })?;
        fsutil::write_atomic(&fsutil::state_path(config_file), &(text + "\n"))
    }
}

pub trait ConfigDoc {
    fn exists(&self, path: &[String]) -> bool;
    fn is_container(&self, path: &[String]) -> bool;
    fn container_is_empty(&self, path: &[String]) -> bool;
    fn snapshot(&self, path: &[String]) -> Option<Snapshot>;
    /// Create an empty container at `path` (parent must exist).
    fn create_container(&mut self, path: &[String]) -> Result<()>;
    /// Create the container at `path` that will hold key `child`. JSON makes
    /// an array when `child` is an element selector (`[field=value]`).
    fn create_container_for(&mut self, path: &[String], _child: &str) -> Result<()> {
        self.create_container(path)
    }
    fn set(&mut self, path: &[String], value: &serde_json::Value) -> Result<()>;
    fn restore(&mut self, path: &[String], snap: &Snapshot) -> Result<()>;
    fn remove(&mut self, path: &[String]);
    fn get_str(&self, path: &[String]) -> Option<String>;
    fn render(&self) -> String;
}

fn shape_err(file: &str, path: &[String]) -> ConnectError {
    ConnectError::Parse {
        path: file.to_string(),
        message: format!("expected an object/table at `{}`", path.join(".")),
    }
}

/// Apply settings, recording previous values into `state` (only the first
/// time a key is touched, so repeated connects keep the original value).
pub fn apply(
    doc: &mut dyn ConfigDoc,
    file: &str,
    settings: &[Setting],
    state: &mut State,
) -> Result<()> {
    for s in settings {
        for i in 1..s.path.len() {
            let parent = &s.path[..i];
            if !doc.exists(parent) {
                doc.create_container_for(parent, &s.path[i])?;
                if !state.created.iter().any(|c| c.as_slice() == parent) {
                    state.created.push(parent.to_vec());
                }
            } else if !doc.is_container(parent) {
                return Err(shape_err(file, parent));
            }
        }
        if !state.entries.iter().any(|e| e.path == s.path) {
            state.entries.push(Prev {
                path: s.path.clone(),
                previous: doc.snapshot(&s.path),
            });
        }
        doc.set(&s.path, &s.value)?;
    }
    Ok(())
}

/// Undo one recorded change: restore the previous value or remove the key.
pub fn revert_entry(doc: &mut dyn ConfigDoc, e: &Prev) -> Result<()> {
    match &e.previous {
        Some(snap) => {
            // Parents may have been removed by the user meanwhile.
            for i in 1..e.path.len() {
                if !doc.exists(&e.path[..i]) {
                    doc.create_container_for(&e.path[..i], &e.path[i])?;
                }
            }
            doc.restore(&e.path, snap)
        }
        None => {
            doc.remove(&e.path);
            Ok(())
        }
    }
}

/// Undo recorded changes that `settings` no longer asks for (e.g. a model
/// override the user cleared) and forget them, so a re-connect with fewer
/// overrides leaves exactly what a fresh connect would.
pub fn prune_stale(doc: &mut dyn ConfigDoc, settings: &[Setting], state: &mut State) -> Result<()> {
    let wanted = |p: &KeyPath| settings.iter().any(|s| &s.path == p);
    for e in state.entries.iter().rev().filter(|e| !wanted(&e.path)) {
        revert_entry(doc, e)?;
    }
    state.entries.retain(|e| wanted(&e.path));
    Ok(())
}

/// Undo exactly what `state` records; unrelated keys are left alone.
pub fn revert(doc: &mut dyn ConfigDoc, state: &State) -> Result<()> {
    for e in state.entries.iter().rev() {
        revert_entry(doc, e)?;
    }
    let mut created = state.created.clone();
    created.sort_by_key(|c| std::cmp::Reverse(c.len()));
    for c in created {
        if doc.exists(&c) && doc.is_container(&c) && doc.container_is_empty(&c) {
            doc.remove(&c);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- JSON ----

pub struct JsonDoc {
    root: J,
}

impl JsonDoc {
    pub fn parse(text: &str, file: &str) -> Result<Self> {
        if text.trim().is_empty() {
            return Ok(Self {
                root: J::Obj(Vec::new()),
            });
        }
        let root: J = serde_json::from_str(text).map_err(|e| ConnectError::Parse {
            path: file.to_string(),
            message: e.to_string(),
        })?;
        if !root.is_obj() {
            return Err(ConnectError::Parse {
                path: file.to_string(),
                message: "top-level value must be a JSON object".into(),
            });
        }
        Ok(Self { root })
    }

    fn at(&self, path: &[String]) -> Option<&J> {
        path.iter().try_fold(&self.root, |cur, k| cur.get(k))
    }

    fn at_mut(&mut self, path: &[String]) -> Option<&mut J> {
        path.iter()
            .try_fold(&mut self.root, |cur, k| cur.get_mut(k))
    }

    fn put(&mut self, path: &[String], v: J) -> Result<()> {
        let (last, parent) = path.split_last().ok_or_else(|| shape_err("<json>", path))?;
        let p = self
            .at_mut(parent)
            .ok_or_else(|| shape_err("<json>", parent))?;
        // An element selector needs an array; never write it as an object key.
        if crate::ojson::selector(last).is_some() && !p.is_arr() {
            return Err(shape_err("<json>", parent));
        }
        if p.insert(last, v) {
            Ok(())
        } else {
            Err(shape_err("<json>", parent))
        }
    }
}

impl ConfigDoc for JsonDoc {
    fn exists(&self, path: &[String]) -> bool {
        self.at(path).is_some()
    }
    fn is_container(&self, path: &[String]) -> bool {
        self.at(path).is_some_and(|j| j.is_obj() || j.is_arr())
    }
    fn container_is_empty(&self, path: &[String]) -> bool {
        match self.at(path) {
            Some(J::Obj(m)) => m.is_empty(),
            Some(J::Arr(a)) => a.is_empty(),
            _ => false,
        }
    }
    fn snapshot(&self, path: &[String]) -> Option<Snapshot> {
        let v = self.at(path)?;
        serde_json::to_string(v).ok().map(|text| Snapshot {
            text,
            is_table: false,
        })
    }
    fn create_container(&mut self, path: &[String]) -> Result<()> {
        self.put(path, J::Obj(Vec::new()))
    }
    fn create_container_for(&mut self, path: &[String], child: &str) -> Result<()> {
        if crate::ojson::selector(child).is_some() {
            self.put(path, J::Arr(Vec::new()))
        } else {
            self.create_container(path)
        }
    }
    fn set(&mut self, path: &[String], value: &serde_json::Value) -> Result<()> {
        self.put(path, J::from(value))
    }
    fn restore(&mut self, path: &[String], snap: &Snapshot) -> Result<()> {
        let v: J = serde_json::from_str(&snap.text).map_err(|e| ConnectError::Parse {
            path: "<9aihub state>".into(),
            message: e.to_string(),
        })?;
        self.put(path, v)
    }
    fn remove(&mut self, path: &[String]) {
        if let Some((last, parent)) = path.split_last() {
            if let Some(p) = self.at_mut(parent) {
                p.remove(last);
            }
        }
    }
    fn get_str(&self, path: &[String]) -> Option<String> {
        self.at(path).and_then(J::as_str).map(str::to_string)
    }
    fn render(&self) -> String {
        // Serializing an in-memory value cannot fail; fall back defensively.
        let mut s = serde_json::to_string_pretty(&self.root).unwrap_or_else(|_| "{}".into());
        s.push('\n');
        s
    }
}

// ---------------------------------------------------------------- TOML ----

pub struct TomlDoc {
    doc: DocumentMut,
}

impl TomlDoc {
    pub fn parse(text: &str, file: &str) -> Result<Self> {
        let doc = text
            .parse::<DocumentMut>()
            .map_err(|e| ConnectError::Parse {
                path: file.to_string(),
                message: e.to_string(),
            })?;
        Ok(Self { doc })
    }

    fn at(&self, path: &[String]) -> Option<&Item> {
        let mut cur: &Item = self.doc.as_item();
        for k in path {
            cur = cur.as_table_like()?.get(k)?;
        }
        Some(cur)
    }

    fn at_mut(&mut self, path: &[String]) -> Option<&mut Item> {
        let mut cur: &mut Item = self.doc.as_item_mut();
        for k in path {
            cur = cur.as_table_like_mut()?.get_mut(k)?;
        }
        Some(cur)
    }

    fn put(&mut self, path: &[String], item: Item) -> Result<()> {
        let (last, parent) = path.split_last().ok_or_else(|| shape_err("<toml>", path))?;
        let p = self
            .at_mut(parent)
            .ok_or_else(|| shape_err("<toml>", parent))?;
        match p {
            Item::Table(t) => {
                // Replace in place so the key's decor (leading comments) and
                // the old value's decor (trailing comment) survive;
                // `Table::insert` would reset the key formatting.
                match t.get_mut(last) {
                    Some(slot) => {
                        let mut item = item;
                        if let (Item::Value(old), Item::Value(new)) = (&*slot, &mut item) {
                            *new.decor_mut() = old.decor().clone();
                        }
                        *slot = item;
                    }
                    None => {
                        t.insert(last, item);
                    }
                }
                Ok(())
            }
            Item::Value(Value::InlineTable(t)) => {
                let v = item.into_value().map_err(|_| shape_err("<toml>", parent))?;
                t.insert(last, v);
                Ok(())
            }
            _ => Err(shape_err("<toml>", parent)),
        }
    }
}

fn json_to_toml_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Bool(b) => Value::from(*b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::from(i),
            None => Value::from(n.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::String(s) => Value::from(s.as_str()),
        serde_json::Value::Array(a) => Value::Array(
            a.iter()
                .map(json_to_toml_value)
                .collect::<toml_edit::Array>(),
        ),
        serde_json::Value::Object(o) => {
            let mut t = toml_edit::InlineTable::new();
            for (k, v) in o {
                t.insert(k, json_to_toml_value(v));
            }
            Value::InlineTable(t)
        }
        serde_json::Value::Null => Value::from(""),
    }
}

fn json_to_toml_item(v: &serde_json::Value) -> Item {
    match v {
        serde_json::Value::Object(o) => {
            let mut t = Table::new();
            for (k, v) in o {
                t.insert(k, json_to_toml_item(v));
            }
            Item::Table(t)
        }
        other => Item::Value(json_to_toml_value(other)),
    }
}

impl ConfigDoc for TomlDoc {
    fn exists(&self, path: &[String]) -> bool {
        self.at(path).is_some_and(|i| !i.is_none())
    }
    fn is_container(&self, path: &[String]) -> bool {
        self.at(path).is_some_and(|i| i.is_table_like())
    }
    fn container_is_empty(&self, path: &[String]) -> bool {
        self.at(path)
            .and_then(Item::as_table_like)
            .is_some_and(|t| t.is_empty())
    }
    fn snapshot(&self, path: &[String]) -> Option<Snapshot> {
        match self.at(path)? {
            Item::None => None,
            Item::Value(v) => {
                let mut v = v.clone();
                v.decor_mut().clear();
                Some(Snapshot {
                    text: v.to_string(),
                    is_table: false,
                })
            }
            Item::Table(t) => {
                let mut it = t.clone().into_inline_table();
                it.decor_mut().clear();
                Some(Snapshot {
                    text: it.to_string(),
                    is_table: true,
                })
            }
            Item::ArrayOfTables(a) => {
                let mut arr = a.clone().into_array();
                arr.decor_mut().clear();
                Some(Snapshot {
                    text: arr.to_string(),
                    is_table: false,
                })
            }
        }
    }
    fn create_container(&mut self, path: &[String]) -> Result<()> {
        let mut t = Table::new();
        t.set_implicit(true);
        self.put(path, Item::Table(t))
    }
    fn set(&mut self, path: &[String], value: &serde_json::Value) -> Result<()> {
        self.put(path, json_to_toml_item(value))
    }
    fn restore(&mut self, path: &[String], snap: &Snapshot) -> Result<()> {
        let parsed = format!("v = {}", snap.text)
            .parse::<DocumentMut>()
            .map_err(|e| ConnectError::Parse {
                path: "<9aihub state>".into(),
                message: e.to_string(),
            })?;
        let item = parsed.get("v").cloned().unwrap_or(Item::None);
        let item = match (item, snap.is_table) {
            (Item::Value(Value::InlineTable(t)), true) => Item::Table(t.into_table()),
            (other, _) => other,
        };
        self.put(path, item)
    }
    fn remove(&mut self, path: &[String]) {
        if let Some((last, parent)) = path.split_last() {
            if let Some(t) = self.at_mut(parent).and_then(Item::as_table_like_mut) {
                t.remove(last);
            }
        }
    }
    fn get_str(&self, path: &[String]) -> Option<String> {
        self.at(path).and_then(Item::as_str).map(str::to_string)
    }
    fn render(&self) -> String {
        self.doc.to_string()
    }
}

// -------------------------------------------------------------- dotenv ----

/// Flat `KEY=value` file (e.g. DeepSeek Harness's `~/.dsh/.env`). Only
/// one-segment paths exist; lines we do not set (comments, blanks, other
/// keys, `export KEY=…`) are kept verbatim. A value is written unquoted, so
/// [`ConfigDoc::set`] refuses one with whitespace, quotes, `#` or `\`.
pub struct DotenvDoc {
    lines: Vec<String>,
}

impl DotenvDoc {
    pub fn parse(text: &str) -> Self {
        Self {
            lines: text.lines().map(str::to_string).collect(),
        }
    }

    /// Key of a `KEY=value` / `export KEY=value` line.
    fn key_of(line: &str) -> Option<&str> {
        let t = line.trim_start();
        let t = t.strip_prefix("export ").map_or(t, str::trim_start);
        let (k, _) = t.split_once('=')?;
        let k = k.trim_end();
        (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(k)
    }

    /// Index of the last line defining `key` (dotenv: the last one wins).
    fn find(&self, path: &[String]) -> Option<usize> {
        let [key] = path else { return None };
        self.lines
            .iter()
            .rposition(|l| Self::key_of(l) == Some(key.as_str()))
    }

    fn put_line(&mut self, path: &[String], line: String) {
        match self.find(path) {
            Some(i) => self.lines[i] = line,
            None => self.lines.push(line),
        }
    }
}

fn dotenv_value(line: &str) -> Option<String> {
    let (_, v) = line.split_once('=')?;
    let v = v.trim();
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|r| r.split_once(q)) {
            return Some(inner.0.to_string());
        }
    }
    Some(v.split(" #").next().unwrap_or("").trim().to_string())
}

impl ConfigDoc for DotenvDoc {
    fn exists(&self, path: &[String]) -> bool {
        path.is_empty() || self.find(path).is_some()
    }
    fn is_container(&self, path: &[String]) -> bool {
        path.is_empty()
    }
    fn container_is_empty(&self, path: &[String]) -> bool {
        path.is_empty() && self.lines.iter().all(|l| Self::key_of(l).is_none())
    }
    fn snapshot(&self, path: &[String]) -> Option<Snapshot> {
        self.find(path).map(|i| Snapshot {
            text: self.lines[i].clone(),
            is_table: false,
        })
    }
    fn create_container(&mut self, path: &[String]) -> Result<()> {
        Err(shape_err("<dotenv>", path))
    }
    fn set(&mut self, path: &[String], value: &serde_json::Value) -> Result<()> {
        let ([key], Some(v)) = (path, value.as_str()) else {
            return Err(shape_err("<dotenv>", path));
        };
        if v.is_empty()
            || v.chars()
                .any(|c| c.is_whitespace() || c.is_control() || "\"'#\\$`".contains(c))
        {
            return Err(ConnectError::Invalid(format!(
                "cannot write {key} to a .env file: unsupported characters in the value"
            )));
        }
        self.put_line(path, format!("{key}={v}"));
        Ok(())
    }
    fn restore(&mut self, path: &[String], snap: &Snapshot) -> Result<()> {
        self.put_line(path, snap.text.clone());
        Ok(())
    }
    fn remove(&mut self, path: &[String]) {
        if let Some(i) = self.find(path) {
            self.lines.remove(i);
        }
    }
    fn get_str(&self, path: &[String]) -> Option<String> {
        self.find(path).and_then(|i| dotenv_value(&self.lines[i]))
    }
    fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }
}
