//! Opening Kairo's data folder: protected directory, master key, store, keyword index and
//! vector store. The embedding model is loaded on first use (~1 s), so commands that never
//! need it stay instant.

use kairo_embed::{EmbedConfig, Embedder, Reranker};
use kairo_index::KeywordIndex;
use kairo_secrets::Scanner;
use kairo_store::Store;
use kairo_vectors::VectorStore;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct App {
    pub data_dir: PathBuf,
    pub store: Store,
    pub index: KeywordIndex,
    pub vectors: VectorStore,
    pub scanner: Scanner,
    /// For short-lived extra connections (e.g. the privacy ledger writer). Never logged.
    pub(crate) master_key: [u8; 32],
    /// Weight of the keyword ranking in hybrid fusion (vector ranking = 1.0).
    pub keyword_weight: f32,
    /// Rerank this many top results with the cross-encoder (0 = off; SP-9).
    pub rerank_top: usize,
    embedder: OnceLock<Result<Embedder, String>>,
    reranker: OnceLock<Result<Reranker, String>>,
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
        let vectors = VectorStore::open(&data_dir.join("vectors"), &key, kairo_embed::DIM)
            .map_err(|e| format!("vector store: {e}"))?;
        let scanner = Scanner::builtin().map_err(|e| format!("secret rules: {e}"))?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            store,
            index,
            vectors,
            scanner,
            master_key: key,
            keyword_weight: crate::search::DEFAULT_KEYWORD_WEIGHT,
            rerank_top: 0,
            embedder: OnceLock::new(),
            reranker: OnceLock::new(),
        })
    }

    /// The embedding model, loaded (and hash-verified) on first call.
    pub fn embedder(&self) -> Result<&Embedder, String> {
        self.embedder
            .get_or_init(|| {
                let cfg = EmbedConfig {
                    threads: kairo_ingest::walk::usable_cpus().clamp(1, 4),
                    ..EmbedConfig::default()
                };
                Embedder::open_default(cfg).map_err(|e| format!("embeddings: {e}"))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Forget loaded (or missing) models, so the next use loads them again: after the model
    /// manager downloads one, the running app picks it up without a restart.
    pub fn reload_models(&mut self) {
        self.embedder = OnceLock::new();
        self.reranker = OnceLock::new();
    }

    /// The optional reranker, loaded (and hash-verified) on first call.
    pub fn reranker(&self) -> Result<&Reranker, String> {
        self.reranker
            .get_or_init(|| {
                Reranker::open_default(kairo_ingest::walk::usable_cpus().clamp(1, 4))
                    .map_err(|e| format!("reranker: {e}"))
            })
            .as_ref()
            .map_err(Clone::clone)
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
