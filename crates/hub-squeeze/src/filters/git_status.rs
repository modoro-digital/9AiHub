//! `git-status`: turn long-form `git status` into porcelain-like lines and
//! drop the `(use "git add ...")` hint lines.

use crate::util::{is_marker, join_lines};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Staged,
    Unstaged,
    Untracked,
    Ignored,
    Unmerged,
}

fn code_for(section: Section, label: &str) -> Option<&'static str> {
    match (section, label) {
        (Section::Staged, "modified") => Some("M "),
        (Section::Staged, "new file") => Some("A "),
        (Section::Staged, "deleted") => Some("D "),
        (Section::Staged, "renamed") => Some("R "),
        (Section::Staged, "copied") => Some("C "),
        (Section::Staged, "typechange") => Some("T "),
        (Section::Unstaged, "modified") => Some(" M"),
        (Section::Unstaged, "deleted") => Some(" D"),
        (Section::Unstaged, "renamed") => Some(" R"),
        (Section::Unstaged, "typechange") => Some(" T"),
        (Section::Unstaged, "new file") => Some(" A"),
        (Section::Unmerged, "both modified") => Some("UU"),
        (Section::Unmerged, "both added") => Some("AA"),
        (Section::Unmerged, "both deleted") => Some("DD"),
        (Section::Unmerged, "added by us") => Some("AU"),
        (Section::Unmerged, "added by them") => Some("UA"),
        (Section::Unmerged, "deleted by us") => Some("DU"),
        (Section::Unmerged, "deleted by them") => Some("UD"),
        _ => None,
    }
}

fn is_hint(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("(use \"git ")
        || t.starts_with("(fix conflicts and run")
        || t.starts_with("(all conflicts fixed:")
        || t.starts_with("(commit or discard the untracked")
}

/// The `git-status` filter. Text that is not long-form status is returned unchanged.
pub fn git_status(text: &str) -> String {
    let has_sections = text.lines().any(|l| {
        matches!(
            l,
            "Changes to be committed:"
                | "Changes not staged for commit:"
                | "Untracked files:"
                | "Ignored files:"
                | "Unmerged paths:"
        )
    });
    let mut out: Vec<String> = Vec::new();
    let mut section = Section::None;
    for line in text.lines() {
        if is_marker(line) {
            out.push(line.to_string());
            continue;
        }
        if is_hint(line) {
            continue;
        }
        if !has_sections {
            out.push(line.to_string());
            continue;
        }
        match line {
            "Changes to be committed:" => {
                section = Section::Staged;
                continue;
            }
            "Changes not staged for commit:" => {
                section = Section::Unstaged;
                continue;
            }
            "Untracked files:" => {
                section = Section::Untracked;
                continue;
            }
            "Ignored files:" => {
                section = Section::Ignored;
                continue;
            }
            "Unmerged paths:" => {
                section = Section::Unmerged;
                continue;
            }
            _ => {}
        }
        if line.trim().is_empty() {
            continue;
        }
        let indented = line.starts_with('\t') || line.starts_with("  ");
        if section != Section::None && indented {
            let entry = line.trim();
            match section {
                Section::Untracked => {
                    out.push(format!("?? {entry}"));
                    continue;
                }
                Section::Ignored => {
                    out.push(format!("!! {entry}"));
                    continue;
                }
                _ => {
                    if let Some((label, path)) = entry.split_once(':') {
                        if let Some(code) = code_for(section, label.trim()) {
                            out.push(format!("{code} {}", path.trim()));
                            continue;
                        }
                    }
                }
            }
            out.push(line.to_string());
            continue;
        }
        if !indented {
            section = Section::None;
        }
        if line.starts_with("no changes added to commit") {
            continue;
        }
        out.push(line.to_string());
    }
    join_lines(&out, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_form_to_porcelain() {
        let s = "On branch main
Your branch is ahead of 'origin/main' by 2 commits.
  (use \"git push\" to publish your local commits)

Changes to be committed:
  (use \"git restore --staged <file>...\" to unstage)
\tmodified:   src/lib.rs
\tnew file:   src/new.rs
\trenamed:    a.rs -> b.rs

Changes not staged for commit:
  (use \"git add <file>...\" to update what will be committed)
  (use \"git restore <file>...\" to discard changes in working directory)
\tmodified:   Cargo.toml
\tdeleted:    old.txt

Untracked files:
  (use \"git add <file>...\" to include in what will be committed)
\tnotes.md
\ttmp/

no changes added to commit (use \"git add\" and/or \"git commit -a\")
";
        let out = git_status(s);
        assert_eq!(
            out,
            "On branch main
Your branch is ahead of 'origin/main' by 2 commits.
M  src/lib.rs
A  src/new.rs
R  a.rs -> b.rs
 M Cargo.toml
 D old.txt
?? notes.md
?? tmp/
"
        );
        assert_eq!(git_status(&out), out);
    }

    #[test]
    fn clean_tree_unchanged() {
        let s = "On branch main\nnothing to commit, working tree clean\n";
        assert_eq!(git_status(s), s);
    }
}
