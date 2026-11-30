//! Local multilingual embeddings (README §10, ADR-0005).
//!
//! `multilingual-e5-small` (384 dims) through ONNX Runtime on the CPU, int8 for queries and
//! indexing. e5 needs `query: ` / `passage: ` prefixes, mean pooling over the attention mask
//! and L2 normalisation, so a dot product between two outputs is their cosine similarity.
//!
//! Model files are pinned by SHA-256 in `config/models.json` and verified on every open: a
//! swapped model file is refused before ONNX Runtime parses it.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// An ONNX Runtime session for CPU inference. The CPU memory arena is off: it kept the peak
/// of every batch reserved for the life of the process (+650 MB with both models in the
/// Phase 1 exit check) for no measurable speed gain.
fn cpu_session(threads: usize) -> Result<ort::session::builder::SessionBuilder> {
    Ok(Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(threads.max(1))?
        .with_execution_providers([ort::execution_providers::CPUExecutionProvider::default()
            .with_arena_allocator(false)
            .build()])?)
}
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

/// Model id stored with each chunk (`chunks.embedding_model_id`).
pub const MODEL_ID: &str = "multilingual-e5-small@761b726d-int8";
pub const MODEL_DIR_NAME: &str = "multilingual-e5-small";
pub const DIM: usize = 384;
const MANIFEST: &str = include_str!("../../../config/models.json");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("model folder not found ({0}); run: python scripts/fetch_models.py")]
    NotFound(String),
    #[error("model file {file} failed its SHA-256 check (expected {want}, got {got})")]
    Integrity {
        file: String,
        want: String,
        got: String,
    },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("tokenizer: {0}")]
    Tokenizer(String),
    #[error("onnx runtime: {0}")]
    Ort(String),
    #[error("model output: {0}")]
    Output(String),
}

impl From<ort::Error> for Error {
    fn from(e: ort::Error) -> Self {
        Error::Ort(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Where downloaded models live: `$KAIRO_MODELS`, else `%LOCALAPPDATA%\Kairo\models` (beside
/// the data folder, outside the install folder, so updates never touch them).
pub fn default_models_dir() -> PathBuf {
    if let Some(base) = std::env::var_os("KAIRO_MODELS") {
        return PathBuf::from(base);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(|b| PathBuf::from(b).join("Kairo").join("models"))
        .unwrap_or_else(|| PathBuf::from("models"))
}

/// Where to look for `models/<name>`: `$KAIRO_MODELS/<name>`, then the downloads folder
/// ([`default_models_dir`]), then `models/<name>` next to the executable or any of its
/// ancestors (dev builds live in `target/debug`), then the same from the current directory.
pub fn find_model_dir(name: &str) -> Result<PathBuf> {
    if let Some(base) = std::env::var_os("KAIRO_MODELS") {
        let p = PathBuf::from(base).join(name);
        return if p.is_dir() {
            Ok(p)
        } else {
            Err(Error::NotFound(p.display().to_string()))
        };
    }
    let downloaded = default_models_dir().join(name);
    if downloaded.is_dir() {
        return Ok(downloaded);
    }
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.push(exe);
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    for s in &starts {
        for dir in s.ancestors().take(8) {
            let p = dir.join("models").join(name);
            if p.is_dir() {
                return Ok(p);
            }
        }
    }
    Err(Error::NotFound(format!("models/{name}")))
}

fn sha256_file(p: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Check one file of `model` against the pinned manifest (`config/models.json`) and return
/// its path. Any model Kairo loads (ONNX or GGUF) must pass this first.
pub fn verify_model_file(model: &str, dir: &Path, rel: &str) -> Result<PathBuf> {
    verify(model, dir, rel)
}

fn verify(model: &str, dir: &Path, rel: &str) -> Result<PathBuf> {
    let manifest: serde_json::Value =
        serde_json::from_str(MANIFEST).map_err(|e| Error::Output(e.to_string()))?;
    let want = manifest[model]["files"][rel]
        .as_str()
        .ok_or_else(|| Error::Output(format!("{rel} missing from config/models.json")))?
        .to_string();
    let p = dir.join(rel);
    if !p.is_file() {
        return Err(Error::NotFound(p.display().to_string()));
    }
    let got = sha256_file(&p)?;
    if got != want {
        return Err(Error::Integrity {
            file: rel.to_string(),
            want,
            got,
        });
    }
    Ok(p)
}

#[derive(Debug, Clone)]
pub struct EmbedConfig {
    /// ONNX Runtime intra-op threads (SP-2: 4 is the sweet spot; more does not help).
    pub threads: usize,
    /// Token limit per text. e5 supports 512; chunks are ~2400 chars ≈ 500–650 tokens.
    pub max_tokens: usize,
    /// Texts per forward pass.
    pub batch: usize,
}

impl Default for EmbedConfig {
    fn default() -> Self {
        Self {
            threads: 4,
            max_tokens: 512,
            batch: 16,
        }
    }
}

pub struct Embedder {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    needs_token_type_ids: bool,
    cfg: EmbedConfig,
}

impl Embedder {
    /// Open the int8 model from `dir` (see [`find_model_dir`]) after verifying its hashes.
    pub fn open(dir: &Path, cfg: EmbedConfig) -> Result<Self> {
        let model = verify(MODEL_DIR_NAME, dir, "onnx/model_quantized.onnx")?;
        let tok_path = verify(MODEL_DIR_NAME, dir, "tokenizer.json")?;
        let mut tokenizer =
            Tokenizer::from_file(&tok_path).map_err(|e| Error::Tokenizer(e.to_string()))?;
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: cfg.max_tokens,
                ..Default::default()
            }))
            .map_err(|e| Error::Tokenizer(e.to_string()))?;
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::BatchLongest,
            ..Default::default()
        }));
        let session = cpu_session(cfg.threads)?.commit_from_file(&model)?;
        let needs_token_type_ids = session.inputs.iter().any(|i| i.name == "token_type_ids");
        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            needs_token_type_ids,
            cfg,
        })
    }

    /// Open the model found by [`find_model_dir`].
    pub fn open_default(cfg: EmbedConfig) -> Result<Self> {
        Self::open(&find_model_dir(MODEL_DIR_NAME)?, cfg)
    }

    pub fn embed_query(&self, q: &str) -> Result<Vec<f32>> {
        let mut v = self.embed_prefixed("query: ", &[q])?;
        v.pop().ok_or_else(|| Error::Output("no vector".into()))
    }

    pub fn embed_passages(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embed_prefixed("passage: ", texts)
    }

    fn embed_prefixed(&self, prefix: &str, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        // Sort by length so each batch pads to similar lengths, then restore the order.
        let mut order: Vec<usize> = (0..texts.len()).collect();
        order.sort_by_key(|&i| texts[i].len());
        let mut out: Vec<Vec<f32>> = vec![Vec::new(); texts.len()];
        for batch in order.chunks(self.cfg.batch.max(1)) {
            let inputs: Vec<String> = batch
                .iter()
                .map(|&i| format!("{prefix}{}", texts[i]))
                .collect();
            let vecs = self.forward(inputs)?;
            for (&i, v) in batch.iter().zip(vecs) {
                out[i] = v;
            }
        }
        Ok(out)
    }

    fn forward(&self, inputs: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let enc = self
            .tokenizer
            .encode_batch(inputs, true)
            .map_err(|e| Error::Tokenizer(e.to_string()))?;
        let n = enc.len();
        let len = enc.first().map_or(0, |e| e.get_ids().len());
        if n == 0 || len == 0 {
            return Ok(vec![vec![0.0; DIM]; n]);
        }
        let mut ids = Vec::with_capacity(n * len);
        let mut mask = Vec::with_capacity(n * len);
        for e in &enc {
            ids.extend(e.get_ids().iter().map(|&x| i64::from(x)));
            mask.extend(e.get_attention_mask().iter().map(|&x| i64::from(x)));
        }
        let shape = [n as i64, len as i64];
        let mut session = self
            .session
            .lock()
            .map_err(|_| Error::Ort("session lock poisoned".into()))?;
        let mut feed = ort::inputs![
            "input_ids" => Tensor::from_array((shape, ids))?,
            "attention_mask" => Tensor::from_array((shape, mask.clone()))?,
        ];
        if self.needs_token_type_ids {
            feed.push((
                "token_type_ids".into(),
                Tensor::from_array((shape, vec![0i64; n * len]))?.into(),
            ));
        }
        let outputs = session.run(feed)?;
        let (oshape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = oshape.iter().copied().collect();
        if dims.len() != 3 || dims[0] as usize != n || dims[1] as usize != len {
            return Err(Error::Output(format!("unexpected output shape {dims:?}")));
        }
        let hidden = dims[2] as usize;
        if hidden != DIM {
            return Err(Error::Output(format!("expected {DIM} dims, got {hidden}")));
        }
        // Mean pooling over real tokens, then L2 normalisation.
        let mut result = Vec::with_capacity(n);
        for b in 0..n {
            let mut v = vec![0f32; hidden];
            for t in 0..len {
                if mask[b * len + t] == 0 {
                    continue;
                }
                let row = &data[(b * len + t) * hidden..(b * len + t + 1) * hidden];
                for (acc, x) in v.iter_mut().zip(row) {
                    *acc += x;
                }
            }
            // Dividing by the token count before normalising would cancel out, so skip it.
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            let scale = if norm > 0.0 { 1.0 / norm } else { 0.0 };
            v.iter_mut().for_each(|x| *x *= scale);
            result.push(v);
        }
        Ok(result)
    }
}

pub const RERANKER_DIR_NAME: &str = "gte-multilingual-reranker-base";

/// Cross-encoder reranker (SP-9: gte-multilingual-reranker-base int8). Scores each
/// (query, passage) pair jointly, which settles disagreements between keyword and vector
/// rankings far better than fusion alone. Slower (~15–90 ms per pair on CPU), so it is
/// applied to a handful of top chunks only.
pub struct Reranker {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    needs_token_type_ids: bool,
}

impl Reranker {
    pub fn open(dir: &Path, threads: usize) -> Result<Self> {
        let model = verify(RERANKER_DIR_NAME, dir, "onnx/model_int8.onnx")?;
        let tok_path = verify(RERANKER_DIR_NAME, dir, "tokenizer.json")?;
        let mut tokenizer =
            Tokenizer::from_file(&tok_path).map_err(|e| Error::Tokenizer(e.to_string()))?;
        tokenizer
            .with_truncation(Some(TruncationParams {
                // 256 was ~30% faster at p95 but lowered MRR 0.952 → 0.938 (exit-check set).
                max_length: 512,
                ..Default::default()
            }))
            .map_err(|e| Error::Tokenizer(e.to_string()))?;
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::BatchLongest,
            ..Default::default()
        }));
        let session = cpu_session(threads)?.commit_from_file(&model)?;
        let needs_token_type_ids = session.inputs.iter().any(|i| i.name == "token_type_ids");
        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            needs_token_type_ids,
        })
    }

    pub fn open_default(threads: usize) -> Result<Self> {
        Self::open(&find_model_dir(RERANKER_DIR_NAME)?, threads)
    }

    /// Relevance logits, one per passage (higher = more relevant).
    pub fn score(&self, query: &str, passages: &[&str]) -> Result<Vec<f32>> {
        if passages.is_empty() {
            return Ok(Vec::new());
        }
        let pairs: Vec<tokenizers::EncodeInput> = passages
            .iter()
            .map(|p| (query.to_string(), p.to_string()).into())
            .collect();
        let enc = self
            .tokenizer
            .encode_batch(pairs, true)
            .map_err(|e| Error::Tokenizer(e.to_string()))?;
        let n = enc.len();
        let len = enc.first().map_or(0, |e| e.get_ids().len());
        let mut ids = Vec::with_capacity(n * len);
        let mut mask = Vec::with_capacity(n * len);
        let mut types = Vec::with_capacity(n * len);
        for e in &enc {
            ids.extend(e.get_ids().iter().map(|&x| i64::from(x)));
            mask.extend(e.get_attention_mask().iter().map(|&x| i64::from(x)));
            types.extend(e.get_type_ids().iter().map(|&x| i64::from(x)));
        }
        let shape = [n as i64, len as i64];
        let mut session = self
            .session
            .lock()
            .map_err(|_| Error::Ort("session lock poisoned".into()))?;
        let mut feed = ort::inputs![
            "input_ids" => Tensor::from_array((shape, ids))?,
            "attention_mask" => Tensor::from_array((shape, mask))?,
        ];
        if self.needs_token_type_ids {
            feed.push((
                "token_type_ids".into(),
                Tensor::from_array((shape, types))?.into(),
            ));
        }
        let outputs = session.run(feed)?;
        let (oshape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let per = data.len().checked_div(n).unwrap_or(0);
        if per == 0 || oshape.first().copied() != Some(n as i64) {
            return Err(Error::Output(format!(
                "unexpected reranker output {oshape:?}"
            )));
        }
        Ok((0..n).map(|i| data[i * per]).collect())
    }
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embedder() -> Option<Embedder> {
        match find_model_dir(MODEL_DIR_NAME) {
            Ok(d) => Some(Embedder::open(&d, EmbedConfig::default()).unwrap()),
            Err(e) => {
                eprintln!("SKIP: {e}");
                None
            }
        }
    }

    #[test]
    fn multilingual_paraphrases_land_close() {
        let Some(e) = embedder() else { return };
        let q = e
            .embed_query("When does the contract with the supplier end?")
            .unwrap();
        let docs = [
            "The agreement with Sharma Traders terminates on 31 March 2027.",
            "आपूर्तिकर्ता के साथ अनुबंध 31 मार्च 2027 को समाप्त होगा।",
            "Lunch menu: paneer tikka, dal makhani and jeera rice.",
        ];
        let v = e.embed_passages(&docs).unwrap();
        assert_eq!(v.len(), 3);
        for x in &v {
            assert_eq!(x.len(), DIM);
            assert!((dot(x, x) - 1.0).abs() < 1e-3, "normalised");
        }
        let s: Vec<f32> = v.iter().map(|d| dot(&q, d)).collect();
        assert!(s[0] > s[2] && s[1] > s[2], "scores {s:?}");
        // Order is preserved even though batches are length-sorted.
        let again = e.embed_passages(&[docs[2], docs[0]]).unwrap();
        let same = dot(&again[1], &v[0]);
        eprintln!("self-similarity across batches: {same}");
        assert!(same > 0.98, "{same}");
    }

    #[test]
    fn reranker_prefers_the_answer() {
        let Ok(dir) = find_model_dir(RERANKER_DIR_NAME) else {
            eprintln!("SKIP: reranker not downloaded");
            return;
        };
        let r = Reranker::open(&dir, 4).unwrap();
        let s = r
            .score(
                "दिवाली पर दफ्तर बंद रहेगा क्या?",
                &[
                    "The cafeteria menu changes every Monday.",
                    "The office will remain closed for Diwali, and all staff get two extra days off.",
                ],
            )
            .unwrap();
        assert!(s[1] > s[0], "{s:?}");
        assert!(r.score("q", &[]).unwrap().is_empty());
    }

    #[test]
    fn tampered_model_is_refused() {
        let Ok(real) = find_model_dir(MODEL_DIR_NAME) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("kairo-embed-tamper-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("onnx")).unwrap();
        std::fs::copy(real.join("tokenizer.json"), dir.join("tokenizer.json")).unwrap();
        std::fs::write(dir.join("onnx/model_quantized.onnx"), b"not a model").unwrap();
        let r = Embedder::open(&dir, EmbedConfig::default());
        std::fs::remove_dir_all(&dir).ok();
        assert!(matches!(r, Err(Error::Integrity { .. })));
    }
}
