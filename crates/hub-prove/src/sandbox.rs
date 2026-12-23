//! Isolation layer (ADR-016 §4): throwaway exports ([`Workspace`]) and the
//! [`Sandbox`] backends that run commands in them (`docker`, `bwrap`, `local`).

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::{git, ProveError, Result};

/// Per-command limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub timeout: Duration,
    /// stdout + stderr bytes kept (head and tail).
    pub output_limit: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(600),
            output_limit: 256 * 1024,
        }
    }
}

/// One command to run in a workspace.
#[derive(Debug, Clone)]
pub struct RunSpec<'a> {
    pub ws: &'a Workspace,
    pub cmd: &'a str,
    /// Only the prepare step gets the network.
    pub network: bool,
    /// Dependency/build cache dir (shared across workspaces of one kind).
    pub cache: &'a Path,
    pub limits: Limits,
}

/// What a command did.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOutput {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    /// Merged stdout + stderr, capped (head … tail).
    pub output: String,
    pub truncated: bool,
    pub duration: Duration,
}

impl RunOutput {
    pub fn success(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

/// A backend that runs commands in a workspace.
pub trait Sandbox: Send + Sync {
    fn name(&self) -> &'static str;
    /// Commands run without network (except the prepare step).
    fn isolates_network(&self) -> bool;
    /// The user's home directory and other files outside the workspace are hidden.
    fn isolates_home(&self) -> bool;
    fn run(&self, spec: &RunSpec<'_>) -> Result<RunOutput>;
}

/// Backend choice (`--sandbox`, `[prove] sandbox`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxKind {
    Auto,
    Docker,
    Bwrap,
    Local,
}

impl std::str::FromStr for SandboxKind {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "docker" => Ok(Self::Docker),
            "bwrap" | "bubblewrap" => Ok(Self::Bwrap),
            "local" => Ok(Self::Local),
            other => Err(format!(
                "unknown sandbox '{other}' (auto, docker, bwrap, local)"
            )),
        }
    }
}

fn probe(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Whether a docker daemon answers.
pub fn docker_available() -> bool {
    probe(Command::new("docker").args(["info", "--format", "{{.ServerVersion}}"]))
}

/// Whether bubblewrap can create the namespaces we need (Linux only).
pub fn bwrap_available() -> bool {
    cfg!(target_os = "linux")
        && probe(Command::new("bwrap").args([
            "--ro-bind",
            "/",
            "/",
            "--unshare-net",
            "--unshare-pid",
            "--dev",
            "/dev",
            "true",
        ]))
}

/// Pick a backend. `Auto` = docker → bwrap → local.
pub fn choose(kind: SandboxKind, image: Option<String>) -> Result<Box<dyn Sandbox>> {
    match kind {
        SandboxKind::Docker => {
            if !docker_available() {
                return Err(ProveError::Sandbox(
                    "docker is not available (is the daemon running?)".into(),
                ));
            }
            Ok(Box::new(DockerSandbox::new(image)))
        }
        SandboxKind::Bwrap => {
            if !bwrap_available() {
                return Err(ProveError::Sandbox(
                    "bubblewrap (bwrap) is not available or user namespaces are disabled".into(),
                ));
            }
            Ok(Box::new(BwrapSandbox))
        }
        SandboxKind::Local => Ok(Box::new(LocalSandbox)),
        SandboxKind::Auto => {
            if docker_available() {
                Ok(Box::new(DockerSandbox::new(image)))
            } else if bwrap_available() {
                Ok(Box::new(BwrapSandbox))
            } else {
                Ok(Box::new(LocalSandbox))
            }
        }
    }
}

// ------------------------------------------------------------------ workspace

/// Prefix of every workspace directory (stale-dir sweep matches it).
const WS_PREFIX: &str = "ws-";

/// A throwaway export: `<root>/src` is the code (fresh `git init`, no history),
/// `<root>/home` and `<root>/tmp` are HOME and TMPDIR for commands. Removed on drop.
#[derive(Debug)]
pub struct Workspace {
    dir: Option<tempfile::TempDir>,
    root: PathBuf,
    /// Lock file of a slot workspace (removed with it).
    lock: Option<PathBuf>,
}

impl Workspace {
    /// Workspace at the fixed path `<base>/ws-slot-<name>` when no other process
    /// holds that slot, else a random one. A stable path lets build caches
    /// (cargo's per-path artifacts) be overwritten instead of piling up.
    pub fn slot(base: &Path, name: &str) -> Result<Self> {
        std::fs::create_dir_all(base)?;
        let root = base.join(format!("{WS_PREFIX}slot-{name}"));
        let lock = base.join(format!("{WS_PREFIX}slot-{name}.lock"));
        let stale = std::fs::metadata(&lock)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > Duration::from_secs(6 * 3600));
        if stale {
            let _ = std::fs::remove_file(&lock);
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
        {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Self::create(base),
            Err(e) => return Err(e.into()),
        }
        if root.exists() {
            make_writable(&root);
            std::fs::remove_dir_all(&root)?;
        }
        for sub in ["src", "home", "tmp"] {
            std::fs::create_dir_all(root.join(sub))?;
        }
        Ok(Self {
            dir: None,
            root,
            lock: Some(lock),
        })
    }

    /// [`Workspace::slot`] + export.
    pub fn export_slot(base: &Path, name: &str, repo: &Path, sha: &str) -> Result<Self> {
        let ws = Self::slot(base, name)?;
        git::export(repo, sha, &ws.src())?;
        Ok(ws)
    }

    /// Empty workspace under `base` (created if missing).
    pub fn create(base: &Path) -> Result<Self> {
        std::fs::create_dir_all(base)?;
        let dir = tempfile::Builder::new()
            .prefix(WS_PREFIX)
            .tempdir_in(base)?;
        let root = dir.path().to_path_buf();
        for sub in ["src", "home", "tmp"] {
            std::fs::create_dir_all(root.join(sub))?;
        }
        Ok(Self {
            dir: Some(dir),
            root,
            lock: None,
        })
    }

    /// Export `sha` of `repo` into a new workspace (no `.git`; baseline not yet committed).
    pub fn export(base: &Path, repo: &Path, sha: &str) -> Result<Self> {
        let ws = Self::create(base)?;
        git::export(repo, sha, &ws.src())?;
        Ok(ws)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn src(&self) -> PathBuf {
        self.root.join("src")
    }
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
    /// Git dir of the baseline. Outside `src`, and never mounted into a sandbox.
    pub fn git_dir(&self) -> PathBuf {
        self.root.join("meta.git")
    }

    /// Remove now (errors are returned; drop ignores them).
    pub fn close(mut self) -> Result<()> {
        self.remove()
    }

    fn remove(&mut self) -> Result<()> {
        if let Some(d) = self.dir.take() {
            make_writable(d.path());
            d.close()?;
        }
        if let Some(lock) = self.lock.take() {
            make_writable(&self.root);
            let r = std::fs::remove_dir_all(&self.root);
            let _ = std::fs::remove_file(lock);
            if let Err(e) = r {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e.into());
                }
            }
        }
        Ok(())
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if let Err(e) = self.remove() {
            tracing::warn!(error = %e, "prove: cannot remove a workspace");
        }
    }
}

/// Tools (Go's module cache, some npm packages) leave read-only dirs behind.
fn make_writable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut stack = vec![path.to_path_buf()];
        while let Some(p) = stack.pop() {
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let mode = meta.permissions().mode();
                if mode & 0o700 != 0o700 {
                    let _ =
                        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode | 0o700));
                }
                if let Ok(rd) = std::fs::read_dir(&p) {
                    stack.extend(rd.flatten().map(|e| e.path()));
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Delete workspaces under `base` older than `max_age` (left by a crash or `kill -9`).
pub fn sweep_stale(base: &Path, max_age: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(base) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().starts_with(WS_PREFIX) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > max_age);
        if old {
            let p = e.path();
            let removed = if p.is_dir() {
                make_writable(&p);
                std::fs::remove_dir_all(&p).is_ok()
            } else {
                // A leftover slot lock: not counted as a workspace.
                let _ = std::fs::remove_file(&p);
                false
            };
            if removed {
                n += 1;
            }
        }
    }
    n
}

// ------------------------------------------------------------------ environment

/// Variables only the prepare step (network on) receives, so package managers
/// can use the user's proxy and CA bundle.
pub const NETWORK_PASSTHROUGH: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CARGO_HTTP_CAINFO",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "PIP_CERT",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
];

/// Paths as seen by the command (host paths, or container paths for docker).
struct EnvPaths {
    home: String,
    tmp: String,
    cache: String,
    rustup_home: Option<String>,
}

/// The whole environment of a sandboxed command. Nothing else from the
/// user's environment is inherited (tokens such as `GH_TOKEN`, `AWS_*`).
fn command_env(p: &EnvPaths, network: bool, path_var: &str) -> Vec<(String, String)> {
    let c = &p.cache;
    let mut env: Vec<(String, String)> = vec![
        ("PATH".into(), path_var.into()),
        ("HOME".into(), p.home.clone()),
        ("TMPDIR".into(), p.tmp.clone()),
        ("LANG".into(), "C.UTF-8".into()),
        ("LC_ALL".into(), "C.UTF-8".into()),
        ("TERM".into(), "dumb".into()),
        ("CI".into(), "1".into()),
        ("NO_COLOR".into(), "1".into()),
        ("CARGO_HOME".into(), format!("{c}/cargo")),
        ("CARGO_TARGET_DIR".into(), format!("{c}/target")),
        ("CARGO_TERM_COLOR".into(), "never".into()),
        ("npm_config_cache".into(), format!("{c}/npm")),
        ("npm_config_update_notifier".into(), "false".into()),
        ("PNPM_HOME".into(), format!("{c}/pnpm")),
        ("YARN_CACHE_FOLDER".into(), format!("{c}/yarn")),
        ("GOPATH".into(), format!("{c}/go")),
        ("GOCACHE".into(), format!("{c}/go-build")),
        ("GOMODCACHE".into(), format!("{c}/go/pkg/mod")),
        ("PIP_CACHE_DIR".into(), format!("{c}/pip")),
        ("PYTHONDONTWRITEBYTECODE".into(), "1".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
    ];
    if let Some(r) = &p.rustup_home {
        env.push(("RUSTUP_HOME".into(), r.clone()));
    }
    if network {
        for k in NETWORK_PASSTHROUGH {
            if let Ok(v) = std::env::var(k) {
                env.push(((*k).into(), v));
            }
        }
    } else {
        env.extend(
            [
                ("CARGO_NET_OFFLINE", "true"),
                ("npm_config_offline", "true"),
                ("GOFLAGS", "-mod=mod"),
                ("GOPROXY", "off"),
                ("PIP_NO_INDEX", "1"),
            ]
            .map(|(k, v)| (k.to_string(), v.to_string())),
        );
    }
    env
}

fn host_rustup_home() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("RUSTUP_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(v));
    }
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".rustup"))
        .filter(|p| p.is_dir())
}

fn host_path() -> String {
    std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into())
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ------------------------------------------------------------------ process runner

/// Output kept as head + tail so both the build error and the test summary survive.
struct Capture {
    limit: usize,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    total: usize,
}

impl Capture {
    fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(64),
            head: Vec::new(),
            tail: VecDeque::new(),
            total: 0,
        }
    }
    fn push(&mut self, buf: &[u8]) {
        self.total += buf.len();
        let half = self.limit / 2;
        let mut rest = buf;
        if self.head.len() < half {
            let n = (half - self.head.len()).min(rest.len());
            self.head.extend_from_slice(&rest[..n]);
            rest = &rest[n..];
        }
        for b in rest {
            if self.tail.len() == self.limit - half {
                self.tail.pop_front();
            }
            self.tail.push_back(*b);
        }
    }
    fn finish(self) -> (String, bool) {
        let truncated = self.total > self.head.len() + self.tail.len();
        let mut out = String::from_utf8_lossy(&self.head).into_owned();
        if truncated {
            out.push_str(&format!(
                "\n… [{} bytes cut by 9AIHub Prove] …\n",
                self.total - self.head.len() - self.tail.len()
            ));
        }
        let tail: Vec<u8> = self.tail.into_iter().collect();
        out.push_str(&String::from_utf8_lossy(&tail));
        (out, truncated)
    }
}

/// Spawn `cmd` in its own process group with piped output; enforce the
/// timeout (kill the whole group, then `on_timeout`) and the output cap.
fn run_process(
    mut cmd: Command,
    limits: Limits,
    on_timeout: Option<Box<dyn Fn() + Send>>,
) -> Result<RunOutput> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let start = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| ProveError::Sandbox(format!("cannot start command: {e}")))?;
    let pid = child.id();
    let cap = Arc::new(Mutex::new(Capture::new(limits.output_limit)));
    let mut readers = Vec::new();
    let pipes: Vec<Box<dyn Read + Send>> = [
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for mut pipe in pipes {
        let cap = Arc::clone(&cap);
        readers.push(std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Ok(mut c) = cap.lock() {
                            c.push(&buf[..n]);
                        }
                    }
                }
            }
        }));
    }
    let mut timed_out = false;
    let status = loop {
        match child.try_wait()? {
            Some(st) => break Some(st),
            None if start.elapsed() >= limits.timeout => {
                timed_out = true;
                kill_group(pid);
                let _ = child.kill();
                if let Some(f) = &on_timeout {
                    f();
                }
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    // Grandchildren may keep the pipes open: give them a moment, then kill the
    // group (its id cannot be reused while any member is alive).
    let grace = Instant::now();
    while readers.iter().any(|r| !r.is_finished()) && grace.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if readers.iter().any(|r| !r.is_finished()) {
        kill_group(pid);
    }
    for r in readers {
        let _ = r.join();
    }
    let cap = Arc::try_unwrap(cap)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .unwrap_or_else(|| Capture::new(64));
    let (output, truncated) = cap.finish();
    Ok(RunOutput {
        exit_code: status.and_then(|s| s.code()),
        timed_out,
        output,
        truncated,
        duration: start.elapsed(),
    })
}

#[cfg(unix)]
fn kill_group(pid: u32) {
    use nix::sys::signal::{killpg, Signal};
    use nix::unistd::Pid;
    if let Ok(p) = i32::try_from(pid) {
        if p > 1 {
            let _ = killpg(Pid::from_raw(p), Signal::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_group(_pid: u32) {}

// ------------------------------------------------------------------ local

/// Plain child process: scrubbed environment, HOME/TMPDIR in the workspace,
/// limits. **No** filesystem or network isolation (`--unsafe-local`).
#[derive(Debug, Default)]
pub struct LocalSandbox;

impl Sandbox for LocalSandbox {
    fn name(&self) -> &'static str {
        "local"
    }
    fn isolates_network(&self) -> bool {
        false
    }
    fn isolates_home(&self) -> bool {
        false
    }
    fn run(&self, spec: &RunSpec<'_>) -> Result<RunOutput> {
        std::fs::create_dir_all(spec.cache)?;
        let paths = EnvPaths {
            home: s(&spec.ws.home()),
            tmp: s(&spec.ws.tmp()),
            cache: s(spec.cache),
            rustup_home: host_rustup_home().map(|p| s(&p)),
        };
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(spec.cmd)
            .current_dir(spec.ws.src())
            .env_clear()
            .envs(command_env(&paths, spec.network, &host_path()));
        run_process(cmd, spec.limits, None)
    }
}

// ------------------------------------------------------------------ bubblewrap

/// Linux namespaces via bubblewrap: read-only root, home dirs and `/tmp`
/// hidden, only the workspace and cache writable, no network (except prepare).
#[derive(Debug, Default)]
pub struct BwrapSandbox;

/// Directories hidden by a tmpfs (home dirs, temp, docker socket dir).
const BWRAP_HIDE: &[&str] = &["/home", "/root", "/tmp", "/var/tmp", "/Users"];

impl BwrapSandbox {
    fn args(&self, spec: &RunSpec<'_>) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "--ro-bind".into(),
            "/".into(),
            "/".into(),
            "--dev".into(),
            "/dev".into(),
            "--proc".into(),
            "/proc".into(),
        ];
        for d in BWRAP_HIDE {
            if Path::new(d).is_dir() {
                a.extend(["--tmpfs".into(), (*d).into()]);
            }
        }
        if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
            if h.is_dir() && !BWRAP_HIDE.iter().any(|d| h.starts_with(d)) {
                a.extend(["--tmpfs".into(), s(&h)]);
            }
        }
        // Unix sockets ignore network namespaces: hide the docker socket.
        let mut socks: Vec<PathBuf> = ["/run/docker.sock", "/var/run/docker.sock"]
            .iter()
            .filter_map(|p| Path::new(p).canonicalize().ok())
            .collect();
        socks.dedup();
        for sock in socks {
            a.extend(["--ro-bind".into(), "/dev/null".into(), s(&sock)]);
        }
        // Toolchains that live under a hidden home (rustup, ~/.cargo/bin, nvm, pyenv…).
        let mut ro: Vec<PathBuf> = host_path()
            .split(':')
            .map(PathBuf::from)
            .filter(|p| p.is_dir() && hidden_by_bwrap(p) && !too_broad(p))
            .collect();
        if let Some(r) = host_rustup_home() {
            ro.push(r);
        }
        if spec.network {
            for k in NETWORK_PASSTHROUGH {
                if let Some(v) = std::env::var_os(k).map(PathBuf::from) {
                    if v.is_absolute() && v.exists() && hidden_by_bwrap(&v) {
                        ro.push(v);
                    }
                }
            }
        }
        ro.retain(|p| !too_broad(p));
        ro.sort();
        ro.dedup();
        for p in ro {
            a.extend(["--ro-bind".into(), s(&p), s(&p)]);
        }
        for dir in [spec.ws.src(), spec.ws.home(), spec.ws.tmp()] {
            a.extend(["--bind".into(), s(&dir), s(&dir)]);
        }
        a.extend([
            "--bind".into(),
            s(spec.cache),
            s(spec.cache),
            "--chdir".into(),
            s(&spec.ws.src()),
            "--unshare-pid".into(),
            "--unshare-ipc".into(),
            "--unshare-uts".into(),
            "--die-with-parent".into(),
            "--new-session".into(),
            "--clearenv".into(),
        ]);
        if !spec.network {
            a.push("--unshare-net".into());
        }
        a
    }
}

/// A PATH entry like `$HOME` or `/root` itself must never be re-exposed.
fn too_broad(p: &Path) -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    BWRAP_HIDE.iter().any(|d| p == Path::new(d)) || home.is_some_and(|h| h.starts_with(p))
}

fn hidden_by_bwrap(p: &Path) -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    BWRAP_HIDE.iter().any(|d| p.starts_with(d)) || home.is_some_and(|h| p.starts_with(h))
}

impl Sandbox for BwrapSandbox {
    fn name(&self) -> &'static str {
        "bwrap"
    }
    fn isolates_network(&self) -> bool {
        true
    }
    fn isolates_home(&self) -> bool {
        true
    }
    fn run(&self, spec: &RunSpec<'_>) -> Result<RunOutput> {
        std::fs::create_dir_all(spec.cache)?;
        let paths = EnvPaths {
            home: s(&spec.ws.home()),
            tmp: s(&spec.ws.tmp()),
            cache: s(spec.cache),
            rustup_home: host_rustup_home().map(|p| s(&p)),
        };
        let mut cmd = Command::new("bwrap");
        cmd.args(self.args(spec));
        for (k, v) in command_env(&paths, spec.network, &host_path()) {
            cmd.args(["--setenv", &k, &v]);
        }
        cmd.args(["sh", "-c", spec.cmd]).env_clear();
        if let Ok(p) = std::env::var("PATH") {
            cmd.env("PATH", p);
        }
        run_process(cmd, spec.limits, None)
    }
}

// ------------------------------------------------------------------ docker

/// `docker run --rm --network none …` with the workspace at `/ws` and the cache
/// at `/cache`. The image must contain the repo's toolchain (`[prove] image`).
#[derive(Debug)]
pub struct DockerSandbox {
    image: Option<String>,
}

impl DockerSandbox {
    pub fn new(image: Option<String>) -> Self {
        Self { image }
    }

    /// Image for a workspace: configured, else by language of its files.
    pub fn image_for(&self, src: &Path) -> String {
        if let Some(i) = &self.image {
            return i.clone();
        }
        let lang = if src.join("Cargo.toml").exists() {
            crate::detect::Lang::Rust
        } else if src.join("package.json").exists() {
            crate::detect::Lang::Node
        } else if src.join("go.mod").exists() {
            crate::detect::Lang::Go
        } else if src.join("pyproject.toml").exists() || src.join("setup.cfg").exists() {
            crate::detect::Lang::Python
        } else {
            crate::detect::Lang::Make
        };
        lang.default_image().to_string()
    }

    pub fn args(&self, spec: &RunSpec<'_>, name: &str) -> Vec<String> {
        let paths = EnvPaths {
            home: "/ws/home".into(),
            tmp: "/ws/tmp".into(),
            cache: "/cache".into(),
            rustup_home: None,
        };
        let mut a: Vec<String> = [
            "run",
            "--rm",
            "--name",
            name,
            "--init",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--pids-limit",
            "512",
            "--memory",
            "4g",
            "-w",
            "/ws/src",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        a.extend([
            "--network".into(),
            if spec.network { "bridge" } else { "none" }.into(),
        ]);
        #[cfg(unix)]
        {
            let uid = std::fs::metadata(spec.ws.src())
                .map(|m| std::os::unix::fs::MetadataExt::uid(&m))
                .unwrap_or(1000);
            let gid = std::fs::metadata(spec.ws.src())
                .map(|m| std::os::unix::fs::MetadataExt::gid(&m))
                .unwrap_or(1000);
            a.extend(["--user".into(), format!("{uid}:{gid}")]);
        }
        a.extend([
            "-v".into(),
            format!("{}:/ws/src", s(&spec.ws.src())),
            "-v".into(),
            format!("{}:/ws/home", s(&spec.ws.home())),
            "-v".into(),
            format!("{}:/ws/tmp", s(&spec.ws.tmp())),
            "-v".into(),
            format!("{}:/cache", s(spec.cache)),
        ]);
        // Keep the image's PATH (toolchain locations differ per image).
        for (k, v) in command_env(&paths, spec.network, "")
            .into_iter()
            .filter(|(k, _)| k != "PATH")
        {
            a.extend(["-e".into(), format!("{k}={v}")]);
        }
        a.push(self.image_for(&spec.ws.src()));
        a.extend(["sh".into(), "-c".into(), spec.cmd.into()]);
        a
    }
}

impl Sandbox for DockerSandbox {
    fn name(&self) -> &'static str {
        "docker"
    }
    fn isolates_network(&self) -> bool {
        true
    }
    fn isolates_home(&self) -> bool {
        true
    }
    fn run(&self, spec: &RunSpec<'_>) -> Result<RunOutput> {
        std::fs::create_dir_all(spec.cache)?;
        let name = format!("9aihub-prove-{}", uuid::Uuid::new_v4().simple());
        let mut cmd = Command::new("docker");
        cmd.args(self.args(spec, &name));
        let n = name.clone();
        // Killing the docker client does not stop the container.
        let kill: Box<dyn Fn() + Send> = Box::new(move || {
            let _ = Command::new("docker")
                .args(["kill", &n])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
        run_process(cmd, spec.limits, Some(kill))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_keeps_head_and_tail() {
        let mut c = Capture::new(100);
        c.push(&[b'a'; 60]);
        c.push(&[b'b'; 200]);
        let (out, truncated) = c.finish();
        assert!(truncated);
        assert!(out.starts_with(&"a".repeat(50)));
        assert!(out.ends_with(&"b".repeat(50)));
        assert!(out.contains("bytes cut"));
    }

    #[test]
    fn sandbox_kind_parses() {
        assert_eq!("auto".parse::<SandboxKind>().unwrap(), SandboxKind::Auto);
        assert_eq!("BWRAP".parse::<SandboxKind>().unwrap(), SandboxKind::Bwrap);
        assert!("vm".parse::<SandboxKind>().is_err());
    }

    #[test]
    fn docker_args_have_no_network_and_no_home() {
        let base = tempfile::tempdir().unwrap();
        let ws = Workspace::create(base.path()).unwrap();
        let cache = base.path().join("cache");
        let spec = RunSpec {
            ws: &ws,
            cmd: "cargo test",
            network: false,
            cache: &cache,
            limits: Limits::default(),
        };
        let a = DockerSandbox::new(Some("img:1".into())).args(&spec, "n1");
        let j = a.join(" ");
        assert!(j.contains("--network none"), "{j}");
        assert!(j.contains("--cap-drop ALL"));
        assert!(j.contains(":/ws/src "));
        assert!(!j.contains("meta.git"), "the git dir is never mounted");
        assert!(j.contains("CARGO_NET_OFFLINE=true"));
        assert!(!j.contains("GH_TOKEN"));
        assert!(!j.contains(".ssh"));
        assert_eq!(a.last().map(String::as_str), Some("cargo test"));
        assert!(j.contains(" img:1 sh -c"));
    }
}
