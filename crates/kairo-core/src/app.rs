//! Opening Kairo's data folder: protected directory, master key, store and keyword index.

use kairo_index::KeywordIndex;
use kairo_secrets::Scanner;
use kairo_store::Store;
use std::path::{Path, PathBuf};

pub struct App {
    pub data_dir: PathBuf,
    pub store: Store,
    pub index: KeywordIndex,
    pub scanner: Scanner,
}

/// `%LOCALAPPDATA%\Kairo\data` (or `./kairo-data` if LOCALAPPDATA is not set).
pub fn default_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|b| PathBuf::from(b).join("Kairo").join("data"))
        .unwrap_or_else(|| PathBuf::from("kairo-data"))
}

impl App {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        kairo_keys::secure_dir(data_dir).map_err(|e| format!("data folder: {e}"))?;
        let key = kairo_keys::load_or_create_master_key(data_dir)
            .map_err(|e| format!("master key: {e}"))?;
        let store =
            Store::open(&data_dir.join("kairo.db"), &key).map_err(|e| format!("database: {e}"))?;
        let index = KeywordIndex::open(&data_dir.join("keyword-index"), &key)
            .map_err(|e| format!("keyword index: {e}"))?;
        let scanner = Scanner::builtin().map_err(|e| format!("secret rules: {e}"))?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            store,
            index,
            scanner,
        })
    }
}

/// Canonical absolute path without the Windows `\\?\` prefix.
pub fn clean_path(p: &Path) -> Result<PathBuf, String> {
    let abs = std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let s = abs.to_string_lossy();
    Ok(PathBuf::from(
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    ))
}

/// Short stable id: `prefix-` + 16 hex chars of BLAKE3.
pub fn short_id(prefix: &str, input: &str) -> String {
    let h = blake3::hash(input.as_bytes()).to_hex();
    format!("{prefix}-{}", &h.as_str()[..16])
}
