//! Model manager (README §13.3): which models are installed, and downloading them through the
//! egress gateway. Every file is pinned by SHA-256 in `config/models.json` (compiled in), so a
//! download that doesn't match is deleted, and a file that is later swapped is refused when it
//! is loaded (kairo-embed). Downloads resume after an interruption.

use kairo_egress::Gateway;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const MANIFEST: &str = include_str!("../../../config/models.json");

#[derive(Debug, Clone)]
pub struct ModelFile {
    pub rel: String,
    pub sha256: String,
    pub size: u64,
    repo: String,
    revision: String,
    source_path: Option<String>,
    inline: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ModelSpec {
    pub key: String,
    pub purpose: String,
    pub license: String,
    pub optional: bool,
    pub files: Vec<ModelFile>,
}

impl ModelSpec {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    fn url(file: &ModelFile) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            file.repo,
            file.revision,
            file.source_path.as_deref().unwrap_or(&file.rel)
        )
    }
}

#[derive(Debug, Clone)]
pub struct ModelStatus {
    pub spec: ModelSpec,
    /// Every file present with its pinned size (the hash is checked on load).
    pub installed: bool,
    /// Bytes already on disk (complete files plus partial downloads).
    pub have_bytes: u64,
    pub dir: Option<PathBuf>,
}

/// The pinned model list. Only `files` are managed here (GPU extras stay a developer option).
pub fn specs() -> Result<Vec<ModelSpec>, String> {
    let m: serde_json::Value =
        serde_json::from_str(MANIFEST).map_err(|e| format!("models.json: {e}"))?;
    let obj = m.as_object().ok_or("models.json: not an object")?;
    let mut out = Vec::new();
    for (key, v) in obj {
        if key.starts_with('_') {
            continue;
        }
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let mut files = Vec::new();
        for (rel, value) in v["files"].as_object().ok_or("models.json: files")? {
            if rel.starts_with('_') {
                continue;
            }
            let sha = value
                .as_str()
                .or_else(|| value["sha256"].as_str())
                .unwrap_or_default();
            let size = value["size"]
                .as_u64()
                .or_else(|| v["sizes"][rel].as_u64())
                .ok_or_else(|| format!("models.json: no size for {key}/{rel}"))?;
            files.push(ModelFile {
                rel: rel.clone(),
                sha256: sha.to_string(),
                size,
                repo: value["repo"]
                    .as_str()
                    .map_or_else(|| s("repo"), str::to_string),
                revision: value["revision"]
                    .as_str()
                    .map_or_else(|| s("revision"), str::to_string),
                source_path: value["path"].as_str().map(str::to_string),
                inline: value["inline"].as_str().map(str::to_string),
            });
        }
        out.push(ModelSpec {
            key: key.clone(),
            purpose: s("purpose"),
            license: s("license"),
            optional: v["optional"].as_bool().unwrap_or(false),
            files,
        });
    }
    Ok(out)
}

fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

fn file_bytes(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn file_sha256(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// What is installed, wherever it is (downloads folder, `$KAIRO_MODELS` or a dev `models/`).
pub fn status() -> Result<Vec<ModelStatus>, String> {
    Ok(specs()?
        .into_iter()
        .map(|spec| {
            let dir = kairo_embed::find_model_dir(&spec.key)
                .ok()
                .unwrap_or_else(|| kairo_embed::default_models_dir().join(&spec.key));
            let mut installed = true;
            let mut have = 0u64;
            for f in &spec.files {
                let p = dir.join(&f.rel);
                let n = file_bytes(&p);
                let valid = n == f.size
                    && (spec.key != "kairo-screen-text"
                        || file_sha256(&p).as_deref() == Some(f.sha256.as_str()));
                if valid {
                    have += n;
                } else {
                    installed = false;
                    have += file_bytes(&part_path(&p)).min(f.size);
                }
            }
            ModelStatus {
                installed,
                have_bytes: have,
                dir: dir.is_dir().then_some(dir),
                spec,
            }
        })
        .collect())
}

/// Download every missing file of `key` into the downloads folder. `on_progress` gets
/// (file, bytes done for the model, total bytes for the model).
pub fn download(
    gw: &Gateway,
    key: &str,
    on_progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<(), String> {
    let spec = specs()?
        .into_iter()
        .find(|s| s.key == key)
        .ok_or_else(|| format!("unknown model: {key}"))?;
    let dir = kairo_embed::default_models_dir().join(&spec.key);
    let total = spec.total_bytes();
    let mut done_before = 0u64;
    for f in &spec.files {
        let dest = dir.join(&f.rel);
        let valid_existing = file_bytes(&dest) == f.size
            && (spec.key != "kairo-screen-text"
                || file_sha256(&dest).as_deref() == Some(f.sha256.as_str()));
        if valid_existing {
            done_before += f.size;
            on_progress(&f.rel, done_before, total);
            continue;
        }
        if let Some(inline) = &f.inline {
            let bytes = inline.as_bytes();
            if bytes.len() as u64 != f.size || sha256(bytes) != f.sha256 {
                return Err(format!(
                    "model manifest integrity check failed: {}/{}",
                    spec.key, f.rel
                ));
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", f.rel))?;
            }
            let part = part_path(&dest);
            std::fs::write(&part, bytes).map_err(|e| format!("{}: {e}", f.rel))?;
            if dest.exists() {
                std::fs::remove_file(&dest).map_err(|e| format!("{}: {e}", f.rel))?;
            }
            std::fs::rename(&part, &dest).map_err(|e| format!("{}: {e}", f.rel))?;
            done_before += f.size;
            on_progress(&f.rel, done_before, total);
            continue;
        }
        if dest.exists() {
            std::fs::remove_file(&dest).map_err(|e| format!("{}: {e}", f.rel))?;
        }
        let purpose = format!("model download: {}/{}", spec.key, f.rel);
        gw.download(
            &ModelSpec::url(f),
            &dest,
            Some(&f.sha256),
            f.size,
            "download",
            &purpose,
            &mut |n, _| on_progress(&f.rel, done_before + n, total),
        )
        .map_err(|e| format!("{}: {e}", f.rel))?;
        done_before += f.size;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_has_sizes_hashes_and_hf_urls() {
        let specs = specs().unwrap();
        let e5 = specs
            .iter()
            .find(|s| s.key == "multilingual-e5-small")
            .unwrap();
        assert!(!e5.optional, "the embedding model is required");
        assert!(e5.total_bytes() > 100_000_000);
        for f in &e5.files {
            assert_eq!(f.sha256.len(), 64, "{}", f.rel);
            let url = ModelSpec::url(f);
            assert!(url.starts_with("https://huggingface.co/"), "{url}");
            assert!(
                kairo_egress::check_url(
                    &url,
                    &kairo_egress::MODEL_ALLOWLIST
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<_>>()
                )
                .is_ok()
            );
        }
        assert!(
            specs
                .iter()
                .any(|s| s.key == "llama-3.2-3b-instruct" && s.optional)
        );
        let ocr = specs.iter().find(|s| s.key == "kairo-screen-text").unwrap();
        assert_eq!(ocr.total_bytes(), 6_318_176);
        let dict = ocr
            .files
            .iter()
            .find(|f| f.rel == "ppocrv6_dict.txt")
            .unwrap();
        assert_eq!(
            dict.source_path.as_deref(),
            Some("ppocr/utils/dict/ppocrv6_dict.txt")
        );
        assert!(ModelSpec::url(dict).ends_with("/ppocr/utils/dict/ppocrv6_dict.txt"));
    }

    #[test]
    fn partial_downloads_count_toward_progress() {
        assert_eq!(
            part_path(Path::new("a/model.onnx")),
            PathBuf::from("a/model.onnx.part")
        );
    }
}
