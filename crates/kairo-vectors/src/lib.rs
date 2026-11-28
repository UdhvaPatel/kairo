//! Encrypted vector store (ADR-0009): int8 vectors, exact brute-force search, no ANN index.
//!
//! On disk the store is a sequence of **segments** (`seg-00000001.kv`, …). Each commit appends
//! one segment holding that commit's operations (add chunk vector, delete document). A segment
//! is `magic || nonce || XChaCha20-Poly1305(payload)`, with the magic and the segment number as
//! associated data, so a segment cannot be edited, renamed or reordered without detection.
//! Opening replays all segments into memory.
//!
//! Deleting a document hides its vectors at once; [`VectorStore::compact`] rewrites the live
//! vectors into a single new segment and removes the old files, so deleted vectors are gone
//! from disk (README §15.3).
//!
//! Vectors are quantised per vector: `q = round(v / s)`, `s = max|v| / 127`. With unit-length
//! inputs the score `s_a · s_b · Σ qa·qb` is the cosine similarity within ~0.3%.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"KVS1";
const NONCE_LEN: usize = 24;
const OP_ADD: u8 = 1;
const OP_DELETE_DOC: u8 = 2;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("segment {0} is corrupt or was tampered with")]
    Corrupt(String),
    #[error("vector has {got} dims, store expects {want}")]
    Dim { got: usize, want: usize },
    #[error("encryption failure")]
    Crypto,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Subkey for the vector store, derived from the master key.
pub fn derive_vector_key(master: &[u8; 32]) -> [u8; 32] {
    let hk = Hkdf::<Sha256>::new(Some(b"kairo-vectors-salt-v1"), master);
    let mut out = [0u8; 32];
    if hk.expand(b"kairo/vectors/int8/v1", &mut out).is_err() {
        unreachable!("HKDF expand of 32 bytes")
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub chunk_id: String,
    pub doc_id: String,
    pub score: f32,
}

enum Op {
    Add {
        chunk_id: String,
        doc_id: String,
        scale: f32,
        q: Vec<i8>,
    },
    DeleteDoc(String),
}

struct Row {
    chunk_id: String,
    doc_id: String,
    scale: f32,
    alive: bool,
}

pub struct VectorStore {
    dir: PathBuf,
    cipher: XChaCha20Poly1305,
    dim: usize,
    rows: Vec<Row>,
    /// Row-major int8 matrix, `rows.len() × dim`.
    matrix: Vec<i8>,
    by_chunk: HashMap<String, usize>,
    by_doc: HashMap<String, Vec<usize>>,
    pending: Vec<Op>,
    next_seq: u64,
    segments: Vec<PathBuf>,
    dead: usize,
}

pub fn quantize(v: &[f32]) -> (f32, Vec<i8>) {
    let max = v.iter().fold(0f32, |m, x| m.max(x.abs()));
    if max == 0.0 || !max.is_finite() {
        return (0.0, vec![0; v.len()]);
    }
    let s = max / 127.0;
    let q = v
        .iter()
        .map(|x| (x / s).round().clamp(-127.0, 127.0) as i8)
        .collect();
    (s, q)
}

fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| i32::from(x) * i32::from(y))
        .sum()
}

fn seq_of(p: &Path) -> Option<u64> {
    let name = p.file_name()?.to_str()?;
    name.strip_prefix("seg-")?.strip_suffix(".kv")?.parse().ok()
}

fn put_str(buf: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    let n = u16::try_from(b.len()).unwrap_or(u16::MAX);
    buf.extend_from_slice(&n.to_le_bytes());
    buf.extend_from_slice(&b[..usize::from(n)]);
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    fn str(&mut self) -> Option<String> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?);
        String::from_utf8(self.take(usize::from(n))?.to_vec()).ok()
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

impl VectorStore {
    /// Open (or create) the store in `dir` for vectors of `dim` dimensions.
    pub fn open(dir: &Path, master_key: &[u8; 32], dim: usize) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let key = derive_vector_key(master_key);
        let mut s = Self {
            dir: dir.to_path_buf(),
            cipher: XChaCha20Poly1305::new((&key).into()),
            dim,
            rows: Vec::new(),
            matrix: Vec::new(),
            by_chunk: HashMap::new(),
            by_doc: HashMap::new(),
            pending: Vec::new(),
            next_seq: 1,
            segments: Vec::new(),
            dead: 0,
        };
        let mut segs: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter_map(|p| seq_of(&p).map(|n| (n, p)))
            .collect();
        segs.sort();
        for (seq, path) in segs {
            let ops = s.read_segment(seq, &path)?;
            for op in ops {
                s.apply(op);
            }
            s.next_seq = seq + 1;
            s.segments.push(path);
        }
        // Leftovers of an interrupted commit or compaction.
        for e in std::fs::read_dir(dir)?.flatten() {
            if e.path().extension().is_some_and(|x| x == "tmp") {
                let _ = std::fs::remove_file(e.path());
            }
        }
        Ok(s)
    }

    fn aad(seq: u64) -> Vec<u8> {
        let mut a = MAGIC.to_vec();
        a.extend_from_slice(&seq.to_le_bytes());
        a
    }

    fn read_segment(&self, seq: u64, path: &Path) -> Result<Vec<Op>> {
        let name = path.display().to_string();
        let bytes = std::fs::read(path)?;
        if bytes.len() < MAGIC.len() + NONCE_LEN || &bytes[..4] != MAGIC {
            return Err(Error::Corrupt(name));
        }
        let nonce = XNonce::from_slice(&bytes[4..4 + NONCE_LEN]);
        let aad = Self::aad(seq);
        let plain = self
            .cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &bytes[4 + NONCE_LEN..],
                    aad: &aad,
                },
            )
            .map_err(|_| Error::Corrupt(name.clone()))?;
        let mut r = Reader { b: &plain, at: 0 };
        let mut ops = Vec::new();
        while r.at < plain.len() {
            let op = (|| -> Option<Op> {
                match r.u8()? {
                    OP_ADD => {
                        let chunk_id = r.str()?;
                        let doc_id = r.str()?;
                        let scale = r.f32()?;
                        let q = r.take(self.dim)?.iter().map(|&b| b as i8).collect();
                        Some(Op::Add {
                            chunk_id,
                            doc_id,
                            scale,
                            q,
                        })
                    }
                    OP_DELETE_DOC => Some(Op::DeleteDoc(r.str()?)),
                    _ => None,
                }
            })()
            .ok_or_else(|| Error::Corrupt(name.clone()))?;
            ops.push(op);
        }
        Ok(ops)
    }

    fn kill(&mut self, i: usize) {
        if self.rows[i].alive {
            self.rows[i].alive = false;
            self.dead += 1;
        }
    }

    fn apply(&mut self, op: Op) {
        match op {
            Op::Add {
                chunk_id,
                doc_id,
                scale,
                q,
            } => {
                if let Some(&old) = self.by_chunk.get(&chunk_id) {
                    self.kill(old);
                }
                let i = self.rows.len();
                self.matrix.extend_from_slice(&q);
                self.by_chunk.insert(chunk_id.clone(), i);
                self.by_doc.entry(doc_id.clone()).or_default().push(i);
                self.rows.push(Row {
                    chunk_id,
                    doc_id,
                    scale,
                    alive: true,
                });
            }
            Op::DeleteDoc(doc) => {
                for i in self.by_doc.remove(&doc).unwrap_or_default() {
                    self.by_chunk.remove(&self.rows[i].chunk_id);
                    self.kill(i);
                }
            }
        }
    }

    /// Add (or replace) a chunk's vector. Visible to search at once; durable after `commit`.
    pub fn add(&mut self, chunk_id: &str, doc_id: &str, v: &[f32]) -> Result<()> {
        if v.len() != self.dim {
            return Err(Error::Dim {
                got: v.len(),
                want: self.dim,
            });
        }
        let (scale, q) = quantize(v);
        let op = Op::Add {
            chunk_id: chunk_id.to_string(),
            doc_id: doc_id.to_string(),
            scale,
            q: q.clone(),
        };
        self.apply(Op::Add {
            chunk_id: chunk_id.to_string(),
            doc_id: doc_id.to_string(),
            scale,
            q,
        });
        self.pending.push(op);
        Ok(())
    }

    pub fn delete_document(&mut self, doc_id: &str) {
        if self.by_doc.contains_key(doc_id) {
            self.apply(Op::DeleteDoc(doc_id.to_string()));
            self.pending.push(Op::DeleteDoc(doc_id.to_string()));
        }
    }

    pub fn contains(&self, chunk_id: &str) -> bool {
        self.by_chunk.contains_key(chunk_id)
    }

    /// Live vectors.
    pub fn len(&self) -> usize {
        self.rows.len() - self.dead
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Deleted or replaced vectors still present in segment files.
    pub fn dead(&self) -> usize {
        self.dead
    }

    fn encode(&self, ops: &[Op]) -> Vec<u8> {
        let mut buf = Vec::new();
        for op in ops {
            match op {
                Op::Add {
                    chunk_id,
                    doc_id,
                    scale,
                    q,
                } => {
                    buf.push(OP_ADD);
                    put_str(&mut buf, chunk_id);
                    put_str(&mut buf, doc_id);
                    buf.extend_from_slice(&scale.to_le_bytes());
                    buf.extend(q.iter().map(|&x| x as u8));
                }
                Op::DeleteDoc(d) => {
                    buf.push(OP_DELETE_DOC);
                    put_str(&mut buf, d);
                }
            }
        }
        buf
    }

    fn write_segment(&mut self, plain: &[u8]) -> Result<PathBuf> {
        let seq = self.next_seq;
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| Error::Crypto)?;
        let aad = Self::aad(seq);
        let ct = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: &aad,
                },
            )
            .map_err(|_| Error::Crypto)?;
        let path = self.dir.join(format!("seg-{seq:08}.kv"));
        let tmp = path.with_extension("tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(MAGIC)?;
            f.write_all(&nonce)?;
            f.write_all(&ct)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        self.next_seq += 1;
        Ok(path)
    }

    /// Persist pending operations as one new segment.
    pub fn commit(&mut self) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let plain = self.encode(&self.pending);
        let path = self.write_segment(&plain)?;
        self.segments.push(path);
        self.pending.clear();
        Ok(())
    }

    /// Rewrite only live vectors into one segment and delete all older segment files.
    pub fn compact(&mut self) -> Result<()> {
        let live: Vec<Op> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.alive)
            .map(|(i, r)| Op::Add {
                chunk_id: r.chunk_id.clone(),
                doc_id: r.doc_id.clone(),
                scale: r.scale,
                q: self.matrix[i * self.dim..(i + 1) * self.dim].to_vec(),
            })
            .collect();
        let plain = self.encode(&live);
        let path = self.write_segment(&plain)?;
        for old in std::mem::take(&mut self.segments) {
            std::fs::remove_file(&old)?;
        }
        self.segments.push(path);
        self.pending.clear();
        // Rebuild memory without the dead rows.
        self.rows.clear();
        self.matrix.clear();
        self.by_chunk.clear();
        self.by_doc.clear();
        self.dead = 0;
        for op in live {
            self.apply(op);
        }
        Ok(())
    }

    /// Exact top-k by cosine similarity (inputs are expected to be unit length).
    pub fn search(&self, query: &[f32], k: usize) -> Result<Vec<Hit>> {
        if query.len() != self.dim {
            return Err(Error::Dim {
                got: query.len(),
                want: self.dim,
            });
        }
        let (qs, q) = quantize(query);
        let mut scored: Vec<(f32, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.alive)
            .map(|(i, r)| {
                let d = dot_i8(&q, &self.matrix[i * self.dim..(i + 1) * self.dim]);
                (d as f32 * qs * r.scale, i)
            })
            .collect();
        let k = k.min(scored.len());
        if k == 0 {
            return Ok(Vec::new());
        }
        scored.select_nth_unstable_by(k - 1, |a, b| b.0.total_cmp(&a.0));
        scored.truncate(k);
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(scored
            .into_iter()
            .map(|(score, i)| Hit {
                chunk_id: self.rows[i].chunk_id.clone(),
                doc_id: self.rows[i].doc_id.clone(),
                score,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];

    fn unit(seed: u64, dim: usize) -> Vec<f32> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let v: Vec<f32> = (0..dim)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 2000) as f32 / 1000.0 - 1.0
            })
            .collect();
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt();
        v.into_iter().map(|a| a / n).collect()
    }

    #[test]
    fn add_search_persist_delete_compact() {
        let t = tempfile::tempdir().unwrap();
        let dim = 16;
        {
            let mut s = VectorStore::open(t.path(), &KEY, dim).unwrap();
            for i in 0..50u64 {
                s.add(&format!("c{i}"), &format!("d{}", i / 5), &unit(i, dim))
                    .unwrap();
            }
            let hits = s.search(&unit(7, dim), 3).unwrap();
            assert_eq!(hits[0].chunk_id, "c7");
            assert!((hits[0].score - 1.0).abs() < 0.01, "{}", hits[0].score);
            s.commit().unwrap();
            s.delete_document("d1"); // c5..c9
            s.commit().unwrap();
        }
        let mut s = VectorStore::open(t.path(), &KEY, dim).unwrap();
        assert_eq!(s.len(), 45);
        assert!(!s.contains("c7"));
        assert_ne!(s.search(&unit(7, dim), 1).unwrap()[0].chunk_id, "c7");
        assert_eq!(s.dead(), 5);
        s.compact().unwrap();
        assert_eq!(s.dead(), 0);
        let files: Vec<_> = std::fs::read_dir(t.path()).unwrap().collect();
        assert_eq!(files.len(), 1, "old segments removed");
        let s = VectorStore::open(t.path(), &KEY, dim).unwrap();
        assert_eq!(s.len(), 45);
        assert_eq!(s.search(&unit(12, dim), 1).unwrap()[0].chunk_id, "c12");
    }

    #[test]
    fn replace_tamper_and_wrong_key() {
        let t = tempfile::tempdir().unwrap();
        let dim = 8;
        let mut s = VectorStore::open(t.path(), &KEY, dim).unwrap();
        s.add("a", "d", &unit(1, dim)).unwrap();
        s.add("a", "d", &unit(2, dim)).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s.search(&unit(2, dim), 1).unwrap()[0].chunk_id, "a");
        assert!(s.add("b", "d", &[0.0; 3]).is_err());
        s.commit().unwrap();
        drop(s);
        assert!(matches!(
            VectorStore::open(t.path(), &[8; 32], dim),
            Err(Error::Corrupt(_))
        ));
        // Renaming a segment breaks its associated data.
        std::fs::rename(
            t.path().join("seg-00000001.kv"),
            t.path().join("seg-00000002.kv"),
        )
        .unwrap();
        assert!(VectorStore::open(t.path(), &KEY, dim).is_err());
        std::fs::rename(
            t.path().join("seg-00000002.kv"),
            t.path().join("seg-00000001.kv"),
        )
        .unwrap();
        let p = t.path().join("seg-00000001.kv");
        let mut b = std::fs::read(&p).unwrap();
        let last = b.len() - 1;
        b[last] ^= 1;
        std::fs::write(&p, b).unwrap();
        assert!(VectorStore::open(t.path(), &KEY, dim).is_err());
    }

    #[test]
    fn plaintext_ids_never_hit_disk() {
        let t = tempfile::tempdir().unwrap();
        let mut s = VectorStore::open(t.path(), &KEY, 8).unwrap();
        s.add("secret-chunk-id", "secret-doc-id", &unit(3, 8))
            .unwrap();
        s.commit().unwrap();
        for e in std::fs::read_dir(t.path()).unwrap() {
            let b = std::fs::read(e.unwrap().path()).unwrap();
            assert!(!b.windows(6).any(|w| w == b"secret"));
        }
    }
}
