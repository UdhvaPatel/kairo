//! Change detection: cheap size + mtime check first; BLAKE3 content hash only when needed.

use crate::placeholder::{OpenError, open_for_read};
use std::io::Read;
use std::path::Path;

/// What Kairo remembers about an indexed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub size: u64,
    pub mtime_ms: i64,
    pub hash: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    New,
    /// Size and mtime identical: assume unchanged, no read needed.
    Unchanged,
    /// Size or mtime differ: hash the content to decide.
    NeedsHash,
}

pub fn quick_check(known: Option<&Known>, size: u64, mtime_ms: i64) -> Change {
    match known {
        None => Change::New,
        Some(k) if k.size == size && k.mtime_ms == mtime_ms => Change::Unchanged,
        Some(_) => Change::NeedsHash,
    }
}

/// BLAKE3 of the file content, read through the cloud-placeholder guard.
pub fn content_hash(path: &Path) -> Result<[u8; 32], OpenError> {
    let mut f = open_for_read(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(OpenError::Io)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(*h.finalize().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_check_rules() {
        let k = Known {
            size: 10,
            mtime_ms: 5,
            hash: [0; 32],
        };
        assert_eq!(quick_check(None, 10, 5), Change::New);
        assert_eq!(quick_check(Some(&k), 10, 5), Change::Unchanged);
        assert_eq!(quick_check(Some(&k), 11, 5), Change::NeedsHash);
        assert_eq!(quick_check(Some(&k), 10, 6), Change::NeedsHash);
    }

    #[test]
    fn hash_detects_content_change_only() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        std::fs::write(&p, b"same").unwrap();
        let h1 = content_hash(&p).unwrap();
        std::fs::write(&p, b"same").unwrap();
        assert_eq!(h1, content_hash(&p).unwrap());
        std::fs::write(&p, b"diff").unwrap();
        assert_ne!(h1, content_hash(&p).unwrap());
    }
}
