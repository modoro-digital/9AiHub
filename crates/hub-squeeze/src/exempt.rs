//! Which tool results must never be modified, and how to recover the shell
//! command behind a Bash-like tool call.
//!
//! File contents feed later edit calls (`Edit`, `str_replace`, `apply_patch`),
//! which match text byte-for-byte; touching them would break those edits.

use serde_json::Value;

/// Built-in file-read tool names (compared case-insensitively).
pub const READ_TOOLS: &[&str] = &[
    "read",
    "read_file",
    "readfile",
    "view",
    "view_file",
    "open_file",
    "cat_file",
    "notebookread",
];

/// Name fragments that mark a tool as a file reader (e.g. MCP servers).
const READ_FRAGMENTS: &[&str] = &[
    "read_file",
    "readfile",
    "read_text_file",
    "get_file_contents",
    "file_content",
    "view_file",
];

/// Programs whose output is file content.
const READ_PROGRAMS: &[&str] = &[
    "cat",
    "bat",
    "batcat",
    "head",
    "tail",
    "nl",
    "less",
    "more",
    "sed",
    "awk",
    "type",
    "get-content",
    "gc",
    "xxd",
    "hexdump",
    "od",
];

/// Extract the shell command from a tool input (`command` / `cmd` / `script`;
/// strings or argv arrays such as `["bash", "-lc", "git diff"]`).
pub fn command_of(input: &Value) -> Option<String> {
    let obj = input.as_object()?;
    for key in ["command", "cmd", "script", "commandLine", "command_line"] {
        match obj.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.clone()),
            Some(Value::Array(a)) => {
                let argv: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
                if argv.is_empty() {
                    continue;
                }
                let shells = [
                    "bash",
                    "sh",
                    "zsh",
                    "/bin/bash",
                    "/bin/sh",
                    "/bin/zsh",
                    "pwsh",
                ];
                if argv.len() >= 3
                    && shells.contains(&argv[0])
                    && matches!(argv[1], "-c" | "-lc" | "-ic" | "-Command")
                {
                    return Some(argv[2..].join(" "));
                }
                return Some(argv.join(" "));
            }
            _ => {}
        }
    }
    None
}

/// Strip `cd x &&`, env assignments, `sudo`, `time`… and return the program
/// of the first real command.
fn first_program(command: &str) -> Option<(String, Vec<String>)> {
    let segments = command
        .split(&['&', ';', '\n'][..])
        .map(str::trim)
        .filter(|s| !s.is_empty());
    for seg in segments {
        let stage = seg.split('|').next().unwrap_or(seg).trim();
        let mut words = stage.split_whitespace().peekable();
        while let Some(&w) = words.peek() {
            if (w.contains('=') && !w.starts_with('-'))
                || matches!(w, "sudo" | "time" | "env" | "command" | "exec")
            {
                words.next();
            } else {
                break;
            }
        }
        let Some(prog) = words.next() else { continue };
        let prog = prog.rsplit('/').next().unwrap_or(prog).to_lowercase();
        if matches!(
            prog.as_str(),
            "cd" | "pushd" | "popd" | "export" | "set" | "source" | "." | "true"
        ) {
            continue;
        }
        return Some((prog, words.map(str::to_string).collect()));
    }
    None
}

/// Does this shell command print file contents?
pub fn is_file_read_command(command: &str) -> bool {
    let Some((prog, args)) = first_program(command) else {
        return false;
    };
    if prog == "sed" {
        // `sed -i` edits in place; `sed -n 1,80p file` reads.
        return !args
            .iter()
            .any(|a| a.starts_with("-i") || a == "--in-place");
    }
    if prog == "git" {
        // `git show REV:path` prints a file at a revision.
        return args.first().is_some_and(|a| a == "show")
            && args
                .iter()
                .skip(1)
                .any(|a| !a.starts_with('-') && a.contains(':'));
    }
    READ_PROGRAMS.contains(&prog.as_str())
}

/// Is this tool result off-limits for Squeeze?
pub fn is_exempt(name: &str, command: Option<&str>, extra: &[String]) -> bool {
    let lower = name.to_lowercase();
    // MCP-style names: `mcp__server__read_file`, `fs.read_file`, `fs/read`.
    let last_seg = lower.rsplit("__").next().unwrap_or(&lower);
    let candidates = [lower.as_str(), last_seg];
    if candidates.iter().any(|c| READ_TOOLS.contains(c)) {
        return true;
    }
    if READ_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return true;
    }
    if extra
        .iter()
        .any(|e| e.to_lowercase() == lower || e.to_lowercase() == last_seg)
    {
        return true;
    }
    command.is_some_and(is_file_read_command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exempt_names() {
        for n in [
            "Read",
            "read_file",
            "VIEW",
            "NotebookRead",
            "mcp__filesystem__read_file",
            "mcp__fs__read_text_file",
        ] {
            assert!(is_exempt(n, None, &[]), "{n}");
        }
        assert!(!is_exempt("Bash", Some("cargo test"), &[]));
        assert!(is_exempt("my_tool", None, &["MY_TOOL".to_string()]));
    }

    #[test]
    fn exempt_commands() {
        assert!(is_exempt("Bash", Some("cat src/main.rs"), &[]));
        assert!(is_exempt(
            "shell",
            Some("cd repo && sed -n '1,200p' src/lib.rs"),
            &[]
        ));
        assert!(is_exempt(
            "shell",
            Some("nl -ba src/lib.rs | sed -n 1,50p"),
            &[]
        ));
        assert!(is_exempt("Bash", Some("git show HEAD:src/lib.rs"), &[]));
        assert!(!is_exempt("Bash", Some("git show HEAD"), &[]));
        assert!(!is_exempt("Bash", Some("sed -i s/a/b/ x"), &[]));
        assert!(!is_exempt("Bash", Some("cargo test 2>&1 | tail -50"), &[]));
    }

    #[test]
    fn commands_from_inputs() {
        assert_eq!(command_of(&json!({"command": "ls"})).as_deref(), Some("ls"));
        assert_eq!(
            command_of(&json!({"cmd": ["bash", "-lc", "git diff"]})).as_deref(),
            Some("git diff")
        );
        assert_eq!(
            command_of(&json!({"cmd": ["rg", "-n", "foo"]})).as_deref(),
            Some("rg -n foo")
        );
        assert_eq!(command_of(&json!({"path": "x"})), None);
    }
}
