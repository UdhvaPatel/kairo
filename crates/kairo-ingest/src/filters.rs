//! Exclusion rules (config/exclusions.yaml). `never_index` rules can't be overridden.

use crate::{Decision, Reason};
use std::collections::HashSet;
use yaml_rust2::{Yaml, YamlLoader};

const BUILTIN: &str = include_str!("../../../config/exclusions.yaml");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid exclusions config: {0}")]
    Config(String),
}

#[derive(Debug, Clone)]
pub struct Filters {
    pub max_file_size: u64,
    skip_dirs: HashSet<String>,
    skip_extensions: HashSet<String>,
    never_globs: Vec<String>,
    /// Lower-case, '/'-separated directory names or multi-segment paths ("google/chrome/user data").
    never_dirs: Vec<Vec<String>>,
    pub skip_cloud_placeholders: bool,
}

fn strings(y: &Yaml) -> Vec<String> {
    y.as_vec()
        .map(|v| {
            v.iter()
                .filter_map(|s| s.as_str().map(|s| s.to_lowercase()))
                .collect()
        })
        .unwrap_or_default()
}

impl Filters {
    pub fn builtin() -> Result<Self, Error> {
        Self::from_yaml(BUILTIN)
    }

    pub fn from_yaml(src: &str) -> Result<Self, Error> {
        let docs = YamlLoader::load_from_str(src).map_err(|e| Error::Config(e.to_string()))?;
        let d = docs.first().ok_or_else(|| Error::Config("empty".into()))?;
        let mb = d["max_file_size_mb"]
            .as_i64()
            .ok_or_else(|| Error::Config("max_file_size_mb missing".into()))?;
        let never_dirs = strings(&d["never_index"]["dirs"])
            .into_iter()
            .map(|p| {
                p.split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .collect();
        Ok(Self {
            max_file_size: (mb.max(1) as u64) << 20,
            skip_dirs: strings(&d["skip_dirs"]).into_iter().collect(),
            skip_extensions: strings(&d["skip_extensions"]).into_iter().collect(),
            never_globs: strings(&d["never_index"]["file_globs"]),
            never_dirs,
            skip_cloud_placeholders: d["cloud_placeholders"]["skip_by_default"]
                .as_bool()
                .unwrap_or(true),
        })
    }

    /// Decide whether to enter a directory. `rel_segments` are the lower-cased path
    /// segments from the user-selected root down to and including this directory.
    pub fn dir_decision(&self, rel_segments: &[String]) -> Option<Reason> {
        let name = rel_segments.last().map(String::as_str).unwrap_or("");
        for pat in &self.never_dirs {
            if !pat.is_empty()
                && rel_segments.len() >= pat.len()
                && rel_segments[rel_segments.len() - pat.len()..] == pat[..]
            {
                return Some(Reason::NeverIndexDir);
            }
        }
        if self.skip_dirs.contains(name) {
            return Some(Reason::ExcludedDir);
        }
        None
    }

    /// Decide what to do with a file from its name, size and Windows attributes.
    pub fn file_decision(&self, file_name: &str, size: u64, attrs: u32) -> Decision {
        let name = file_name.to_lowercase();
        if self.never_globs.iter().any(|g| glob_match(g, &name)) {
            return Decision::Skip(Reason::SecretFile);
        }
        if self.skip_cloud_placeholders && crate::placeholder::is_cloud_placeholder(attrs) {
            return Decision::NameOnly(Reason::CloudPlaceholder);
        }
        if let Some((_, ext)) = name.rsplit_once('.') {
            if self.skip_extensions.contains(ext) {
                return Decision::NameOnly(Reason::ExcludedExtension);
            }
        }
        if size > self.max_file_size {
            return Decision::NameOnly(Reason::TooLarge);
        }
        Decision::Index
    }
}

/// Case-sensitive glob with `*` only (inputs are already lower-cased).
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !name.starts_with(first)
        || !name[first.len()..].ends_with(last)
        || name.len() < first.len() + last.len()
    {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(p: &str) -> Vec<String> {
        p.split('/').map(String::from).collect()
    }

    #[test]
    fn builtin_config_loads() {
        let f = Filters::builtin().unwrap();
        assert_eq!(f.max_file_size, 50 << 20);
        assert!(f.skip_dirs.contains("node_modules"));
        assert!(f.skip_cloud_placeholders);
    }

    #[test]
    fn secret_files_are_never_indexed() {
        let f = Filters::builtin().unwrap();
        for n in [
            ".env",
            ".env.production",
            "server.pem",
            "id_rsa",
            "id_rsa.pub",
            "id_ed25519",
            "vault.kdbx",
            "credentials.json",
            ".npmrc",
        ] {
            assert_eq!(
                f.file_decision(n, 10, 0),
                Decision::Skip(Reason::SecretFile),
                "{n}"
            );
        }
        assert_eq!(
            f.file_decision("environment_notes.txt", 10, 0),
            Decision::Index
        );
    }

    #[test]
    fn secret_and_build_folders() {
        let f = Filters::builtin().unwrap();
        assert_eq!(
            f.dir_decision(&seg("projects/app/node_modules")),
            Some(Reason::ExcludedDir)
        );
        assert_eq!(
            f.dir_decision(&seg("home/.ssh")),
            Some(Reason::NeverIndexDir)
        );
        assert_eq!(
            f.dir_decision(&seg("appdata/local/google/chrome/user data")),
            Some(Reason::NeverIndexDir)
        );
        assert_eq!(f.dir_decision(&seg("documents/clients")), None);
    }

    #[test]
    fn media_large_and_placeholders_are_name_only() {
        let f = Filters::builtin().unwrap();
        assert_eq!(
            f.file_decision("holiday.MP4", 10, 0),
            Decision::NameOnly(Reason::ExcludedExtension)
        );
        assert_eq!(
            f.file_decision("scan.pdf", 60 << 20, 0),
            Decision::NameOnly(Reason::TooLarge)
        );
        // OneDrive online-only attributes observed in SP-7
        assert_eq!(
            f.file_decision("contract.pdf", 1000, 0x0050_0020),
            Decision::NameOnly(Reason::CloudPlaceholder)
        );
        assert_eq!(
            f.file_decision("contract.pdf", 1000, 0x0000_0020),
            Decision::Index
        );
    }

    #[test]
    fn glob() {
        assert!(glob_match("*.pem", "a.pem"));
        assert!(glob_match(".env.*", ".env.local"));
        assert!(!glob_match(".env.*", ".env"));
        assert!(glob_match("id_rsa*", "id_rsa"));
        assert!(!glob_match("*.pem", "pem"));
        assert!(glob_match("a*b*c", "axxbyyc"));
    }
}
