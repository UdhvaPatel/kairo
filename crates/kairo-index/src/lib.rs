//! Kairo keyword index: Tantivy on an encrypted directory (ADR-0009).
//!
//! - Key: derived from the master key with HKDF-SHA256 (`kairo/index/tantivy/v1`), so the
//!   master key itself never encrypts data directly.
//! - Deletion: Tantivy deletes are tombstones until segments merge. [`KeywordIndex::purge`]
//!   merges all segments and removes old files, so deleted text is physically gone (T15).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod encdir;
mod tokenizer;

pub use tokenizer::KairoTokenizer;

use hkdf::Hkdf;
use sha2::Sha256;
use std::path::Path;
use std::sync::Mutex;
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{
    Field, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::tokenizer::{LowerCaser, RemoveLongFilter, TextAnalyzer};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term, doc};

const TOKENIZER: &str = "kairo";
const WRITER_HEAP: usize = 64 << 20;
/// Shared decrypted-block cache budget.
pub const DEFAULT_CACHE_BYTES: usize = 64 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Tantivy(#[from] tantivy::TantivyError),
    #[error("index lock poisoned")]
    Poisoned,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub chunk_id: String,
    pub doc_id: String,
    pub score: f32,
}

struct Fields {
    chunk_id: Field,
    doc_id: Field,
    text: Field,
}

pub struct KeywordIndex {
    index: Index,
    reader: IndexReader,
    /// Created on first write, so read-only users (searches) never take the writer lock and
    /// can run while another process indexes.
    writer: Mutex<Option<IndexWriter>>,
    f: Fields,
}

/// Subkey for the keyword index, derived from the master key.
pub fn derive_index_key(master: &[u8; 32]) -> [u8; 32] {
    let hk = Hkdf::<Sha256>::new(Some(b"kairo-index-salt-v1"), master);
    let mut out = [0u8; 32];
    // 32 bytes is far below HKDF-SHA256's output limit, so expand cannot fail.
    if hk.expand(b"kairo/index/tantivy/v1", &mut out).is_err() {
        unreachable!("HKDF expand of 32 bytes")
    }
    out
}

fn schema() -> (Schema, Fields) {
    let mut sb = Schema::builder();
    let chunk_id = sb.add_text_field("chunk_id", STRING | STORED);
    let doc_id = sb.add_text_field("doc_id", STRING | STORED);
    let text_opts = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(TOKENIZER)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let text = sb.add_text_field("text", text_opts);
    (
        sb.build(),
        Fields {
            chunk_id,
            doc_id,
            text,
        },
    )
}

impl KeywordIndex {
    /// Open or create the encrypted index in `dir` using the install's master key.
    pub fn open(dir: &Path, master_key: &[u8; 32]) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(|e| {
            tantivy::TantivyError::from(
                tantivy::directory::error::OpenDirectoryError::wrap_io_error(e, dir.to_path_buf()),
            )
        })?;
        let key = derive_index_key(master_key);
        let directory = encdir::EncDir::open(dir, &key, DEFAULT_CACHE_BYTES)?;
        let (schema, f) = schema();
        let index = Index::open_or_create(directory, schema)?;
        index.tokenizers().register(
            TOKENIZER,
            TextAnalyzer::builder(KairoTokenizer::default())
                .filter(RemoveLongFilter::limit(64))
                .filter(LowerCaser)
                .build(),
        );
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            index,
            reader,
            writer: Mutex::new(None),
            f,
        })
    }

    fn with_writer<R>(&self, f: impl FnOnce(&mut IndexWriter) -> Result<R>) -> Result<R> {
        let mut guard = self.writer.lock().map_err(|_| Error::Poisoned)?;
        if guard.is_none() {
            *guard = Some(self.index.writer_with_num_threads(1, WRITER_HEAP)?);
        }
        match guard.as_mut() {
            Some(w) => f(w),
            None => Err(Error::Poisoned),
        }
    }

    pub fn add_chunk(&self, chunk_id: &str, doc_id: &str, text: &str) -> Result<()> {
        self.with_writer(|w| {
            w.add_document(doc!(
                self.f.chunk_id => chunk_id,
                self.f.doc_id => doc_id,
                self.f.text => text,
            ))?;
            Ok(())
        })
    }

    /// Remove every chunk of a document (visible after `commit`; physically gone after `purge`).
    pub fn delete_document(&self, doc_id: &str) -> Result<()> {
        self.with_writer(|w| {
            w.delete_term(Term::from_field_text(self.f.doc_id, doc_id));
            Ok(())
        })
    }

    pub fn delete_chunk(&self, chunk_id: &str) -> Result<()> {
        self.with_writer(|w| {
            w.delete_term(Term::from_field_text(self.f.chunk_id, chunk_id));
            Ok(())
        })
    }

    pub fn commit(&self) -> Result<()> {
        self.with_writer(|w| {
            w.commit()?;
            Ok(())
        })?;
        self.reader.reload()?;
        Ok(())
    }

    /// Merge all segments and delete obsolete files, so deleted chunks are physically removed.
    pub fn purge(&self) -> Result<()> {
        self.with_writer(|w| {
            w.commit()?;
            let ids = self.index.searchable_segment_ids()?;
            if ids.len() > 1 || self.deleted_docs()? > 0 {
                w.merge(&ids).wait()?;
            }
            w.garbage_collect_files().wait()?;
            Ok(())
        })?;
        self.reader.reload()?;
        Ok(())
    }

    /// Deleted-but-not-yet-purged chunks still stored in segments.
    pub fn deleted_docs(&self) -> Result<u32> {
        Ok(self
            .index
            .searchable_segment_metas()?
            .iter()
            .map(|m| m.num_deleted_docs())
            .sum())
    }

    pub fn num_chunks(&self) -> u64 {
        self.reader.searcher().num_docs()
    }

    /// BM25 search. User input is parsed leniently (syntax errors never fail the search).
    pub fn search(&self, query: &str, k: usize) -> Result<Vec<Hit>> {
        let searcher = self.reader.searcher();
        let qp = QueryParser::for_index(&self.index, vec![self.f.text]);
        let (q, _errors) = qp.parse_query_lenient(query);
        let top = searcher.search(&q, &TopDocs::with_limit(k))?;
        let mut hits = Vec::with_capacity(top.len());
        for (score, addr) in top {
            let d: TantivyDocument = searcher.doc(addr)?;
            let get = |f: Field| {
                d.get_first(f)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string()
            };
            hits.push(Hit {
                chunk_id: get(self.f.chunk_id),
                doc_id: get(self.f.doc_id),
                score,
            });
        }
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: [u8; 32] = [42u8; 32];

    fn sample(idx: &KeywordIndex) {
        idx.add_chunk(
            "c1",
            "d1",
            "Master Services Agreement with Sharma Traders. Notice period 60 days.",
        )
        .unwrap();
        idx.add_chunk("c2", "d1", "Liability is capped at Rs 50 lakh.")
            .unwrap();
        idx.add_chunk("c3", "d2", "बैठक नोट्स: अगली डिलीवरी की तारीख तय हुई")
            .unwrap();
        idx.add_chunk("c4", "d3", "કંપનીની વાર્ષિક સભા અમદાવાદમાં યોજાશે")
            .unwrap();
        idx.commit().unwrap();
    }

    #[test]
    fn search_english_hindi_gujarati() {
        let d = tempfile::tempdir().unwrap();
        let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
        sample(&idx);
        assert_eq!(idx.search("notice period", 5).unwrap()[0].chunk_id, "c1");
        assert_eq!(idx.search("बैठक", 5).unwrap()[0].chunk_id, "c3");
        assert_eq!(idx.search("વાર્ષિક", 5).unwrap()[0].chunk_id, "c4");
        // Lenient parsing: broken syntax still searches.
        assert!(!idx.search("liability AND (", 5).unwrap().is_empty());
    }

    #[test]
    fn concurrent_readers() {
        // Regression: EncDir used Tantivy's default file-creation lock, and on Windows
        // concurrent opens failed with "Access is denied" instead of waiting. (Readers opening
        // while another *process* commits is out of scope: the daemon owns the index, ADR-0008.)
        let d = tempfile::tempdir().unwrap();
        sample(&KeywordIndex::open(d.path(), &MASTER).unwrap());
        let readers: Vec<_> = (0..16)
            .map(|_| {
                let p = d.path().to_path_buf();
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        let idx = KeywordIndex::open(&p, &MASTER).unwrap();
                        assert!(!idx.search("notice", 5).unwrap().is_empty());
                    }
                })
            })
            .collect();
        for r in readers {
            r.join().unwrap();
        }
    }

    #[test]
    fn persists_across_reopen() {
        let d = tempfile::tempdir().unwrap();
        {
            let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
            sample(&idx);
        }
        let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
        assert_eq!(idx.num_chunks(), 4);
        assert_eq!(idx.search("lakh", 5).unwrap()[0].doc_id, "d1");
    }

    #[test]
    fn delete_then_purge_removes_physically() {
        let d = tempfile::tempdir().unwrap();
        let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
        sample(&idx);
        idx.add_chunk("c5", "d4", "second segment").unwrap();
        idx.commit().unwrap();
        idx.delete_document("d1").unwrap();
        idx.commit().unwrap();
        assert!(
            idx.search("Sharma", 5).unwrap().is_empty(),
            "deleted chunks not searchable"
        );
        assert!(idx.deleted_docs().unwrap() >= 2, "tombstones until purge");
        idx.purge().unwrap();
        assert_eq!(
            idx.deleted_docs().unwrap(),
            0,
            "purge rewrites segments without deleted chunks"
        );
        assert_eq!(idx.num_chunks(), 3);
    }

    fn entropy(dir: &Path) -> f64 {
        let mut counts = [0u64; 256];
        let mut n = 0u64;
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.file_name().to_string_lossy().ends_with(".lock") {
                continue;
            }
            for b in std::fs::read(e.path()).unwrap() {
                counts[b as usize] += 1;
                n += 1;
            }
        }
        counts
            .iter()
            .filter(|&&c| c > 0)
            .map(|&c| {
                let p = c as f64 / n as f64;
                -p * p.log2()
            })
            .sum()
    }

    #[test]
    fn files_on_disk_are_encrypted() {
        let d = tempfile::tempdir().unwrap();
        let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
        for i in 0..2000 {
            idx.add_chunk(
                &format!("c{i}"),
                "d",
                &format!("contract clause {i} liability notice period payment terms"),
            )
            .unwrap();
        }
        idx.commit().unwrap();
        drop(idx);
        let e = entropy(d.path());
        assert!(e > 7.9, "encrypted files should look random, entropy {e}");
    }

    #[test]
    fn wrong_key_and_tampering_are_rejected() {
        let d = tempfile::tempdir().unwrap();
        {
            let idx = KeywordIndex::open(d.path(), &MASTER).unwrap();
            sample(&idx);
        }
        assert!(
            KeywordIndex::open(d.path(), &[1u8; 32]).is_err(),
            "wrong key must fail"
        );

        let seg = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .filter(|e| {
                !e.file_name().to_string_lossy().ends_with(".json")
                    && !e.file_name().to_string_lossy().ends_with(".lock")
            })
            .max_by_key(|e| e.metadata().unwrap().len())
            .unwrap()
            .path();
        let mut bytes = std::fs::read(&seg).unwrap();
        bytes[30] ^= 1;
        std::fs::write(&seg, bytes).unwrap();
        let res = KeywordIndex::open(d.path(), &MASTER).and_then(|i| i.search("notice", 5));
        assert!(res.is_err(), "tampered segment must fail authentication");
    }

    #[test]
    fn key_derivation_is_stable_and_distinct() {
        assert_eq!(derive_index_key(&MASTER), derive_index_key(&MASTER));
        assert_ne!(derive_index_key(&MASTER), MASTER);
    }
}
