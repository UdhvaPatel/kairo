//! Kairo ingestion front end (README §9.1).
//!
//! - [`filters`]: default exclusions from `config/exclusions.yaml`
//! - [`walk`]: parallel discovery (ADR-0007)
//! - [`placeholder`]: cloud "files on demand" detection and the guarded open (ADR-0010)
//! - [`change`]: size/mtime then BLAKE3 change detection
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod change;
pub mod filters;
pub mod placeholder;
pub mod walk;

/// Why a file or folder was not (fully) indexed. Shown to the user as a skip reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reason {
    /// Directory in the default skip list (node_modules, .git, …): not entered.
    ExcludedDir,
    /// Secret store (.ssh, .aws, browser profiles…): never entered, cannot be overridden.
    NeverIndexDir,
    /// Secret file (.env, *.pem, id_rsa…): skipped entirely, cannot be overridden.
    SecretFile,
    /// Binary/media extension: listed by name only.
    ExcludedExtension,
    /// Larger than the size limit: listed by name only.
    TooLarge,
    /// Cloud online-only file: listed by name only; reading would download it.
    CloudPlaceholder,
    /// Symlink or junction: never followed.
    Link,
    /// Folder could not be read.
    AccessDenied,
}

impl Reason {
    pub fn describe(self) -> &'static str {
        match self {
            Reason::ExcludedDir => "excluded folder (build/cache/system)",
            Reason::NeverIndexDir => "secret store folder (never indexed)",
            Reason::SecretFile => "secret file (never indexed)",
            Reason::ExcludedExtension => "binary or media file (name only)",
            Reason::TooLarge => "larger than size limit (name only)",
            Reason::CloudPlaceholder => "online-only cloud file (name only, not downloaded)",
            Reason::Link => "shortcut/junction (not followed)",
            Reason::AccessDenied => "access denied",
        }
    }
}

/// What to do with a discovered file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Read and index content.
    Index,
    /// Searchable by file name; content is not read.
    NameOnly(Reason),
    /// Not recorded at all.
    Skip(Reason),
}
