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
    /// What the activated plan allows (unrestricted until the app sets a licence).
    pub(crate) entitlements: crate::plan::Entitlements,
    embedder: OnceLock<Result<Embedder, String>>,
    reranker: OnceLock<Result<Reranker, String>>,
}

/// `%LOCALAPPDATA%\Kairo\data` (or `./kairo-data` if LOCALAPPDATA is not set).
///
/// Builds without database encryption (plain `cargo run`, development only) use
/// `...\Kairo\data-dev` instead: an encrypted build (the installer, `cargo app`) can't open an
/// unencrypted database and vice versa, so the two must never share a folder.
pub fn default_data_dir() -> PathBuf {
    let name = if kairo_store::encryption_available() {
        "data"
    } else {
        "data-dev"
    };
    std::env::var_os("LOCALAPPDATA")
        .map(|b| PathBuf::from(b).join("Kairo").join(name))
        .unwrap_or_else(|| PathBuf::from(format!("kairo-{name}")))
}

impl App {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        kairo_keys::secure_dir(data_dir).map_err(|e| format!("data folder: {e}"))?;
        let key = kairo_keys::load_or_create_master_key(data_dir)
            .map_err(|e| format!("master key: {e}"))?;
        let store = Store::open(&data_dir.join("kairo.db"), &key).map_err(|e| match e {
            kairo_store::Error::WrongKeyOrCorrupt => format!(
                "the data folder {} was created by a different build of Kairo (for example an \
                 unencrypted development build), so this build can't open it. Close Kairo, \
                 rename or move that folder, and start Kairo again; it will create a new one",
                data_dir.display()
            ),
            other => format!("database: {other}"),
        })?;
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
            entitlements: crate::plan::Entitlements::unrestricted(),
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

    /// Whether the reranker is in memory now.
    pub fn reranker_loaded(&self) -> bool {
        self.reranker.get().is_some_and(Result::is_ok)
    }

    /// Free the reranker (~600 MB); the next answer loads it again (~1 s).
    pub fn unload_reranker(&mut self) {
        self.reranker = OnceLock::new();
    }

    /// The optional reranker, loaded (and hash-verified) on first call.
    pub fn reranker(&self) -> Result<&Reranker, String> {
        self.reranker
            .get_or_init(|| {
                // Compute-bound and used only while answering: up to 8 threads (p50 1.75 s at
                // 4 threads → 0.99 s at 8 on the exit-check set; the embedder stays at 4, SP-2).
                Reranker::open_default(kairo_ingest::walk::usable_cpus().clamp(1, 8))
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
