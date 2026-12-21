//! Shape-aware filters. Each is a pure `&str -> String` function that returns
//! its input unchanged when it does not apply, and is idempotent.

pub mod build_log;
pub mod dedupe;
pub mod git_diff;
pub mod git_log;
pub mod git_status;
pub mod grep;
pub mod listing;
pub mod test_output;

pub use build_log::build_log;
pub use dedupe::dedupe;
pub use git_diff::git_diff;
pub use git_log::git_log;
pub use git_status::git_status;
pub use grep::grep;
pub use listing::listing;
pub use test_output::test_output;

use crate::detect::Kind;

/// Apply the filter for `kind`.
pub fn apply(kind: Kind, text: &str, max_chars: usize) -> String {
    match kind {
        Kind::GitDiff => git_diff(text, max_chars),
        Kind::GitStatus => git_status(text),
        Kind::GitLog => git_log(text),
        Kind::Test => test_output(text),
        Kind::Build => build_log(text),
        Kind::Listing => listing(text),
        Kind::Grep => grep(text),
        Kind::Generic => text.to_string(),
    }
}
