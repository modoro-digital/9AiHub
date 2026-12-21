//! `listing`: compress directory listings (`find`, `ls -R`, `tree`, `ls -la`).
//!
//! - Contents of generated/vendored directories (`node_modules`, `.git`,
//!   `target`, `dist`, ...) are replaced by a count.
//! - When the listing has more than [`MAX_ENTRIES`] entries, each directory
//!   keeps its first [`PER_DIR`] entries followed by `… N more`.

use std::collections::{HashMap, HashSet};

use crate::util::{is_marker, join_lines};

/// Listings with more entries than this get per-directory caps.
pub const MAX_ENTRIES: usize = 200;
/// Entries kept per directory once capping is active.
pub const PER_DIR: usize = 20;
/// Noise subtrees smaller than this are left alone.
const MIN_NOISE: usize = 3;

const NOISE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".gradle",
    ".cache",
    "bower_components",
    ".parcel-cache",
    "coverage",
];

fn is_noise_name(name: &str) -> bool {
    let n = name.trim_end_matches('/');
    NOISE_DIRS.contains(&n)
}

#[derive(Debug, PartialEq, Eq)]
enum Format {
    Tree,
    LsRecursive,
    Paths,
}

fn tree_connector(line: &str) -> Option<(usize, usize)> {
    // Returns (byte offset of connector, connector byte length).
    for c in ["├── ", "└── ", "|-- ", "`-- "] {
        if let Some(i) = line.find(c) {
            return Some((i, c.len()));
        }
    }
    None
}

fn is_ls_header(lines: &[&str], i: usize) -> bool {
    let l = lines[i];
    l.ends_with(':') && !l.starts_with(' ') && (i == 0 || lines[i - 1].trim().is_empty())
}

fn detect_format(lines: &[&str]) -> Format {
    let tree = lines
        .iter()
        .take(2000)
        .filter(|l| tree_connector(l).is_some())
        .count();
    if tree >= 3 {
        return Format::Tree;
    }
    let headers = (0..lines.len()).filter(|&i| is_ls_header(lines, i)).count();
    if headers >= 2 {
        return Format::LsRecursive;
    }
    Format::Paths
}

/// The `listing` filter.
pub fn listing(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let out = match detect_format(&lines) {
        Format::Tree => tree(&lines),
        Format::LsRecursive => ls_recursive(&lines),
        Format::Paths => paths(&lines),
    };
    join_lines(&out, text.ends_with('\n'))
}

/// Path of the first noise component that has something below it.
fn noise_root(path: &str, include_last: bool) -> Option<String> {
    let comps: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let limit = if include_last {
        comps.len()
    } else {
        comps.len().saturating_sub(1)
    };
    comps[..limit]
        .iter()
        .position(|c| is_noise_name(c))
        .map(|i| comps[..=i].join("/"))
}

fn parent_dir(path: &str) -> &str {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(i) => &p[..i],
        None => ".",
    }
}

// ---------------------------------------------------------------- paths

fn paths(lines: &[&str]) -> Vec<String> {
    let entry = |l: &str| !l.trim().is_empty() && !is_marker(l);
    let total = lines.iter().filter(|l| entry(l)).count();
    let cap = total > MAX_ENTRIES;
    let mut noise: HashMap<String, usize> = HashMap::new();
    let mut per_dir: HashMap<&str, usize> = HashMap::new();
    for l in lines.iter().filter(|l| entry(l)) {
        let p = l.trim();
        match noise_root(p, false) {
            Some(r) => *noise.entry(r).or_insert(0) += 1,
            None => *per_dir.entry(parent_dir(p)).or_insert(0) += 1,
        }
    }
    let mut out = Vec::new();
    let mut noise_done: HashSet<String> = HashSet::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for l in lines {
        if !entry(l) {
            out.push(l.to_string());
            continue;
        }
        let p = l.trim();
        if let Some(r) = noise_root(p, false) {
            let n = noise.get(&r).copied().unwrap_or(0);
            if n >= MIN_NOISE {
                if noise_done.insert(r.clone()) {
                    out.push(format!("{r}/ [squeeze: {n} entries omitted]"));
                }
                continue;
            }
            out.push(l.to_string());
            continue;
        }
        let dir = parent_dir(p);
        let k = seen.entry(dir).or_insert(0);
        *k += 1;
        if cap && *k > PER_DIR {
            if *k == PER_DIR + 1 {
                let n = per_dir
                    .get(dir)
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(PER_DIR);
                out.push(format!("… {n} more in {dir}/"));
            }
            continue;
        }
        out.push(l.to_string());
    }
    out
}

// ---------------------------------------------------------------- ls -R

fn ls_recursive(lines: &[&str]) -> Vec<String> {
    #[derive(Clone)]
    enum Sec {
        Pre,
        Dir(String),
        Noise(String),
    }
    // Pass 1: classify sections and count.
    let mut secs: Vec<Sec> = Vec::with_capacity(lines.len());
    let mut cur = Sec::Pre;
    let mut noise_sections: HashMap<String, (usize, usize)> = HashMap::new();
    let mut dir_entries: HashMap<String, usize> = HashMap::new();
    let mut total = 0usize;
    for i in 0..lines.len() {
        let l = lines[i];
        if !is_marker(l) && is_ls_header(lines, i) {
            let path = l.trim_end_matches(':');
            cur = match noise_root(path, true) {
                Some(r) => {
                    noise_sections.entry(r.clone()).or_insert((0, 0)).0 += 1;
                    Sec::Noise(r)
                }
                None => Sec::Dir(path.to_string()),
            };
        } else if !l.trim().is_empty() && !is_marker(l) && !l.starts_with("total ") {
            match &cur {
                Sec::Noise(r) => {
                    noise_sections.entry(r.clone()).or_insert((0, 0)).1 += 1;
                }
                Sec::Dir(d) => {
                    total += 1;
                    *dir_entries.entry(d.clone()).or_insert(0) += 1;
                }
                Sec::Pre => total += 1,
            }
        }
        secs.push(cur.clone());
    }
    let cap = total > MAX_ENTRIES;
    // Pass 2: emit.
    let mut out: Vec<String> = Vec::new();
    let mut noise_done: HashSet<String> = HashSet::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        match &secs[i] {
            Sec::Noise(r) => {
                if noise_done.insert(r.clone()) {
                    let (s, e) = noise_sections.get(r).copied().unwrap_or((0, 0));
                    out.push(format!("{r}: [squeeze: {s} dirs, {e} entries omitted]"));
                    out.push(String::new());
                }
            }
            Sec::Dir(d) => {
                let is_entry = !l.trim().is_empty()
                    && !is_marker(l)
                    && !l.starts_with("total ")
                    && !is_ls_header(lines, i);
                if !is_entry {
                    out.push(l.to_string());
                    continue;
                }
                let k = seen.entry(d.clone()).or_insert(0);
                *k += 1;
                if cap && *k > PER_DIR {
                    if *k == PER_DIR + 1 {
                        let n = dir_entries
                            .get(d)
                            .copied()
                            .unwrap_or(0)
                            .saturating_sub(PER_DIR);
                        out.push(format!("… {n} more"));
                    }
                    continue;
                }
                out.push(l.to_string());
            }
            Sec::Pre => out.push(l.to_string()),
        }
    }
    // A noise section swallows its trailing blank line; we pushed one with the
    // marker, so make sure we do not end up with doubled blanks.
    crate::util::tidy_blank_lines(out)
}

// ---------------------------------------------------------------- tree

struct Open {
    depth: usize,
    children: usize,
    skipped: usize,
    placeholder: Option<(usize, String)>,
}

fn tree(lines: &[&str]) -> Vec<String> {
    // Depth = (connector byte offset in chars) / 4 + 1; root lines are depth 0.
    let depth_of = |l: &str| -> Option<(usize, String, usize)> {
        let (i, n) = tree_connector(l)?;
        let prefix = &l[..i];
        let depth = prefix.chars().count() / 4 + 1;
        Some((depth, l[i + n..].to_string(), i))
    };
    let total = lines
        .iter()
        .filter(|l| tree_connector(l).is_some() && !is_marker(l))
        .count();
    let cap = total > MAX_ENTRIES;

    let mut out: Vec<String> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    // Dropping everything deeper than this depth (noise or capped subtree).
    let mut drop_below: Option<usize> = None;
    let mut noise_open: Option<(usize, usize)> = None; // (out index, count)

    let close = |stack: &mut Vec<Open>, out: &mut Vec<String>, depth: usize| {
        while stack.last().is_some_and(|o| o.depth >= depth) {
            if let Some(o) = stack.pop() {
                if let Some((idx, indent)) = o.placeholder {
                    out[idx] = format!("{indent}└── … {} more", o.skipped);
                }
            }
        }
    };

    for l in lines {
        let Some((depth, name, conn_at)) = depth_of(l) else {
            // Root or summary line: closes everything.
            if let Some((idx, n)) = noise_open.take() {
                annotate_noise(&mut out, idx, n);
            }
            drop_below = None;
            close(&mut stack, &mut out, 0);
            out.push(l.to_string());
            continue;
        };
        if let Some(d) = drop_below {
            if depth > d {
                if let Some((_, n)) = noise_open.as_mut() {
                    *n += 1;
                }
                continue;
            }
            if let Some((idx, n)) = noise_open.take() {
                annotate_noise(&mut out, idx, n);
            }
            drop_below = None;
        }
        close(&mut stack, &mut out, depth);
        if is_marker(&name) || is_marker(l) {
            out.push(l.to_string());
            continue;
        }
        // Count as a child of the enclosing directory.
        if let Some(parent) = stack.last_mut() {
            parent.children += 1;
            if cap && parent.children > PER_DIR {
                parent.skipped += 1;
                if parent.placeholder.is_none() {
                    let indent = l[..conn_at].to_string();
                    parent.placeholder = Some((out.len(), indent));
                    out.push(String::new());
                }
                drop_below = Some(depth);
                continue;
            }
        } else if cap {
            // Top-level entries under the root line.
            stack.push(Open {
                depth: 0,
                children: 1,
                skipped: 0,
                placeholder: None,
            });
        }
        out.push(l.to_string());
        if is_noise_name(name.split(" -> ").next().unwrap_or(&name)) {
            noise_open = Some((out.len() - 1, 0));
            drop_below = Some(depth);
        } else {
            stack.push(Open {
                depth,
                children: 0,
                skipped: 0,
                placeholder: None,
            });
        }
    }
    if let Some((idx, n)) = noise_open.take() {
        annotate_noise(&mut out, idx, n);
    }
    close(&mut stack, &mut out, 0);
    out
}

fn annotate_noise(out: &mut [String], idx: usize, n: usize) {
    if n > 0 {
        out[idx] = format!("{} [squeeze: {n} entries omitted]", out[idx]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_noise_collapsed() {
        let mut s = String::from("./package.json\n./src/index.ts\n");
        for i in 0..50 {
            s.push_str(&format!("./node_modules/pkg{i}/index.js\n"));
        }
        s.push_str("./README.md\n");
        let out = listing(&s);
        assert_eq!(
            out,
            "./package.json\n./src/index.ts\n./node_modules/ [squeeze: 50 entries omitted]\n./README.md\n"
        );
        assert_eq!(listing(&out), out);
    }

    #[test]
    fn paths_capped_per_dir() {
        let mut s = String::new();
        for i in 0..300 {
            s.push_str(&format!("src/gen/file{i}.rs\n"));
        }
        s.push_str("src/lib.rs\n");
        let out = listing(&s);
        assert!(out.contains("src/gen/file19.rs\n… 280 more in src/gen/\nsrc/lib.rs"));
        assert!(!out.contains("file20.rs"));
        assert_eq!(listing(&out), out);
    }

    #[test]
    fn ls_recursive_noise_sections() {
        let mut s = String::from(".:\nnode_modules\npackage.json\nsrc\n\n./src:\nindex.ts\n\n");
        for i in 0..5 {
            s.push_str(&format!("./node_modules/p{i}:\na.js\nb.js\n\n"));
        }
        s.push_str("./tests:\na.test.ts\n");
        let out = listing(&s);
        assert_eq!(
            out,
            ".:\nnode_modules\npackage.json\nsrc\n\n./src:\nindex.ts\n\n./node_modules: [squeeze: 5 dirs, 10 entries omitted]\n\n./tests:\na.test.ts\n"
        );
        assert_eq!(listing(&out), out);
    }

    #[test]
    fn tree_noise_and_cap() {
        let mut s =
            String::from(".\n├── node_modules\n│   ├── a\n│   │   └── x.js\n│   └── b\n├── src\n");
        for i in 0..250 {
            s.push_str(&format!("│   ├── f{i}.ts\n"));
        }
        s.push_str("│   └── last.ts\n└── package.json\n\n3 directories, 254 files\n");
        let out = listing(&s);
        assert!(out.contains("├── node_modules [squeeze: 3 entries omitted]\n├── src\n"));
        assert!(out.contains("│   ├── f19.ts\n│   └── … 231 more\n└── package.json"));
        assert!(out.ends_with("3 directories, 254 files\n"));
        assert_eq!(listing(&out), out);
    }
}
