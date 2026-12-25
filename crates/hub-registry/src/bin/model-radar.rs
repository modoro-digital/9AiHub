//! Model radar (ADR-020, docs/model-radar.md): compare `providers/*.toml` with a downloaded
//! models.dev `api.json`, edit the provider files conservatively and write a Markdown summary.
//!
//! ```text
//! model-radar --source api.json --providers providers --date YYYY-MM-DD --summary summary.md
//!             [--mapping FILE] [--max-changes 40] [--max-new-per-provider 5]
//!             [--max-ratio 5] [--new-within-days 60] [--min-price-change 0.01]
//!             [--min-limit-change 0.05] [--dry-run true]
//! ```
//! No network: the workflow downloads the source. Prints `applied=N needs_check=M` and exits 0
//! whether or not anything changed; exits 1 on errors (bad source, an edit that does not validate).

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use hub_registry::radar::{self, Mapping, Options};

fn usage() -> ExitCode {
    eprintln!(
        "usage: model-radar --source api.json --providers DIR --date YYYY-MM-DD --summary FILE\n\
         \x20      [--mapping FILE] [--max-changes N] [--max-new-per-provider N] [--max-ratio X]\n\
         \x20      [--new-within-days N] [--min-price-change F] [--min-limit-change F] [--dry-run true]"
    );
    ExitCode::from(2)
}

fn flags(args: &[String]) -> Result<HashMap<String, String>, String> {
    let mut out = HashMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let k = a
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected argument `{a}`"))?;
        let v = it.next().ok_or_else(|| format!("--{k} needs a value"))?;
        out.insert(k.to_string(), v.clone());
    }
    Ok(out)
}

fn need<'a>(f: &'a HashMap<String, String>, k: &str) -> Result<&'a str, String> {
    f.get(k)
        .map(String::as_str)
        .ok_or_else(|| format!("missing --{k}"))
}

fn num<T: std::str::FromStr>(
    f: &HashMap<String, String>,
    k: &str,
    default: T,
) -> Result<T, String> {
    match f.get(k) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| format!("--{k}: not a number: {v}")),
    }
}

fn read_capped(path: &str) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut s = String::new();
    file.take(radar::MAX_SOURCE_BYTES + 1)
        .read_to_string(&mut s)
        .map_err(|e| format!("{path}: {e}"))?;
    if s.len() as u64 > radar::MAX_SOURCE_BYTES {
        return Err(format!(
            "{path}: larger than {} bytes",
            radar::MAX_SOURCE_BYTES
        ));
    }
    Ok(s)
}

fn read_provider_files(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = e.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|x| x == "toml") {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let src = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
            files.push((name, src));
        }
    }
    files.sort();
    Ok(files)
}

fn run(args: &[String]) -> Result<(), String> {
    let f = flags(args)?;
    let source = read_capped(need(&f, "source")?)?;
    let dir = Path::new(need(&f, "providers")?);
    let mapping = match f.get("mapping") {
        Some(p) => Mapping::parse(&std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?)?,
        None => Mapping::parse(radar::DEFAULT_MAPPING)?,
    };
    let defaults = Options::new(need(&f, "date")?);
    let opts = Options {
        max_changes: num(&f, "max-changes", defaults.max_changes)?,
        max_new_per_provider: num(&f, "max-new-per-provider", defaults.max_new_per_provider)?,
        max_ratio: num(&f, "max-ratio", defaults.max_ratio)?,
        new_within_days: num(&f, "new-within-days", defaults.new_within_days)?,
        min_price_change: num(&f, "min-price-change", defaults.min_price_change)?,
        min_limit_change: num(&f, "min-limit-change", defaults.min_limit_change)?,
        ..defaults
    };
    if opts.max_ratio.is_nan() || opts.max_ratio <= 1.0 {
        return Err("--max-ratio must be > 1".into());
    }
    let dry = f.get("dry-run").is_some_and(|v| v == "true");
    let files = read_provider_files(dir)?;
    let out = radar::run(&source, &files, &mapping, &opts)?;
    let summary = radar::summary_markdown(&out.report, &opts);
    let sp = need(&f, "summary")?;
    std::fs::write(sp, &summary).map_err(|e| format!("{sp}: {e}"))?;
    if !dry {
        for (name, content) in &out.edited {
            let p = dir.join(name);
            std::fs::write(&p, content).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    println!(
        "applied={} needs_check={} deferred={} new_reported={} files={}",
        out.report.applied.len(),
        out.report.needs_check.len(),
        out.report.deferred.len(),
        out.report
            .new_reported
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        out.edited.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        return usage();
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("model-radar: {e}");
            ExitCode::FAILURE
        }
    }
}
