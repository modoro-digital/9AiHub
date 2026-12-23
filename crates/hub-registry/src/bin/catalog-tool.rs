//! Maintainer / CI tool for the signed model & price catalog (ADR-013, docs/catalog.md).
//!
//! ```text
//! catalog-tool keygen
//! catalog-tool public-key                       # from $CATALOG_SIGNING_KEY
//! catalog-tool embedded-key                     # CATALOG_PUBLIC_KEY of this build
//! catalog-tool build --providers providers --sequence N --generated-at TIME [--commit SHA] --out catalog.json
//! catalog-tool sign --in catalog.json --out catalog.json.sig   # key from $CATALOG_SIGNING_KEY
//! catalog-tool verify --in catalog.json --sig catalog.json.sig [--public-key HEX]
//! ```
//! The secret key is only ever read from the `CATALOG_SIGNING_KEY` environment variable,
//! never from arguments (they show up in process lists and CI logs).

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

use hub_registry::catalog::{self, PublicKey, SecretKey};

const KEY_ENV: &str = "CATALOG_SIGNING_KEY";

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  catalog-tool keygen\n  catalog-tool public-key\n  catalog-tool embedded-key\n  \
         catalog-tool build --providers DIR --sequence N --generated-at TIME [--commit SHA] --out FILE\n  \
         catalog-tool sign --in FILE --out FILE.sig\n  \
         catalog-tool verify --in FILE --sig FILE.sig [--public-key HEX]\n\
         The signing key is read from ${KEY_ENV}."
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

fn secret() -> Result<SecretKey, String> {
    let v = std::env::var(KEY_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            format!("${KEY_ENV} is not set (64 hex characters from `catalog-tool keygen`)")
        })?;
    SecretKey::from_hex(&v).map_err(|e| format!("${KEY_ENV}: {e}"))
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
    let (cmd, rest) = args.split_first().ok_or("missing command")?;
    let f = flags(rest)?;
    match cmd.as_str() {
        "keygen" => {
            let k = SecretKey::generate();
            println!(
                "CATALOG_SIGNING_KEY (secret — add as a GitHub Actions secret, never commit):"
            );
            println!("{}", k.to_hex());
            println!();
            println!("Public key (put in crates/hub-registry/src/catalog.rs CATALOG_PUBLIC_KEY):");
            println!("{}", k.public().to_hex());
        }
        "public-key" => println!("{}", secret()?.public().to_hex()),
        // The key compiled into this build (empty line = placeholder, updates disabled).
        "embedded-key" => println!("{}", catalog::CATALOG_PUBLIC_KEY),
        "build" => {
            let files = read_provider_files(Path::new(need(&f, "providers")?))?;
            let seq: u64 = need(&f, "sequence")?
                .parse()
                .map_err(|_| "--sequence must be a non-negative integer")?;
            let bytes = catalog::build(
                &files,
                seq,
                need(&f, "generated-at")?,
                f.get("commit").map(String::as_str),
            )
            .map_err(|e| e.to_string())?;
            let out = need(&f, "out")?;
            std::fs::write(out, &bytes).map_err(|e| format!("{out}: {e}"))?;
            eprintln!(
                "wrote {out}: {} provider files, {} bytes, sequence {seq}",
                files.len(),
                bytes.len()
            );
        }
        "sign" => {
            let key = secret()?;
            let input = need(&f, "in")?;
            let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
            let out = need(&f, "out")?;
            std::fs::write(out, key.sign(&bytes)).map_err(|e| format!("{out}: {e}"))?;
            eprintln!(
                "signed {input} -> {out} (public key {})",
                key.public().to_hex()
            );
        }
        "verify" => {
            let input = need(&f, "in")?;
            let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
            let sig_path = need(&f, "sig")?;
            let sig = std::fs::read(sig_path).map_err(|e| format!("{sig_path}: {e}"))?;
            let key = match f.get("public-key") {
                Some(k) => PublicKey::from_hex(k).map_err(|e| e.to_string())?,
                None => PublicKey::configured(None)
                    .map_err(|e| e.to_string())?
                    .ok_or("no --public-key and CATALOG_PUBLIC_KEY is empty in this build")?,
            };
            let c = catalog::verify(&bytes, &sig, &key).map_err(|e| e.to_string())?;
            println!(
                "ok: sequence {} generated {} providers {} skipped {}",
                c.sequence,
                c.generated_at,
                c.providers.len(),
                c.skipped.len()
            );
            for s in &c.skipped {
                println!("  skipped {s}");
            }
        }
        _ => return Err(format!("unknown command `{cmd}`")),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        return usage();
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
