//! Kairo metadata store (README §18): schema, migrations, encryption and complete deletion.
//!
//! Encryption: with the `sqlcipher` feature the database is encrypted with the master key
//! (ADR-0009). Without it, **release builds refuse to open a store**, so an unencrypted
//! build can never ship by accident; debug builds print a warning.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

/// Re-exported so callers that run their own queries on `conn()` use the same version.
pub use rusqlite;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("migration_002_settings.sql"),
    include_str!("migration_003_allowance.sql"),
    include_str!("migration_004_tokens.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(
        "this build has no database encryption (enable feature `sqlcipher`); refusing to run in release mode"
    )]
    EncryptionUnavailable,
    #[error("wrong key or not a Kairo database")]
    WrongKeyOrCorrupt,
}

pub type Result<T> = std::result::Result<T, Error>;

pub const fn encryption_available() -> bool {
    cfg!(feature = "sqlcipher")
}

/// What `delete_document` removed. `chunk_ids` must also be removed from the keyword
/// index and vector store by the caller (same transaction boundary in kairo-core).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DeletionReport {
    pub chunk_ids: Vec<String>,
    pub edges: usize,
    pub entities: usize,
    pub facts: usize,
    pub cached_answers: usize,
    pub summaries_invalidated: usize,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (or create) the store at `path`, encrypted with `key` when SQLCipher is available.
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn, key)
    }

    /// In-memory store for tests.
    pub fn open_in_memory(key: &[u8; 32]) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, key)
    }

    fn init(conn: Connection, key: &[u8; 32]) -> Result<Self> {
        if encryption_available() {
            let hex: String = key.iter().map(|b| format!("{b:02X}")).collect();
            conn.pragma_update(None, "key", format!("x'{hex}'"))?;
        } else if cfg!(debug_assertions) {
            eprintln!(
                "WARNING: kairo-store built without `sqlcipher`; database is NOT encrypted (debug build only)"
            );
        } else {
            return Err(Error::EncryptionUnavailable);
        }
        // Fails here (not later) if the key is wrong.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| Error::WrongKeyOrCorrupt)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;",
        )?;
        let mut s = Self { conn };
        s.migrate()?;
        Ok(s)
    }

    fn migrate(&mut self) -> Result<()> {
        let current = self.schema_version()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        self.repair()
    }

    /// Columns added to a migration after some data folders had already run it (development
    /// builds): added here if missing, so those folders keep working.
    fn repair(&mut self) -> Result<()> {
        let has_hash: bool = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('file_usage') WHERE name = 'hash'")?
            .exists([])?;
        if !has_hash && self.schema_version()? >= 3 {
            self.conn
                .execute_batch("ALTER TABLE file_usage ADD COLUMN hash BLOB;")?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<usize> {
        let v: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        // A negative or huge user_version means a foreign/corrupt file: run no migrations
        // past it rather than wrapping around.
        Ok(usize::try_from(v).unwrap_or(usize::MAX))
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Delete a document and everything derived from it (README §15.3, threat T15).
    ///
    /// - chunks, edges sourced from those chunks, entities left with no edges
    /// - facts sourced from those chunks (user facts are kept)
    /// - cached answers that used any of those chunks
    /// - summaries built from them: text erased and marked stale for regeneration
    /// - lineage rows pointing at any of the above
    pub fn delete_document(&mut self, doc_id: &str) -> Result<DeletionReport> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DROP TABLE IF EXISTS temp.del_chunks; DROP TABLE IF EXISTS temp.del_answers;
             DROP TABLE IF EXISTS temp.del_entities;",
        )?;
        tx.execute(
            "CREATE TEMP TABLE del_chunks AS SELECT id FROM chunks WHERE document_id = ?1",
            params![doc_id],
        )?;
        let mut rep = DeletionReport::default();
        {
            let mut st = tx.prepare("SELECT id FROM temp.del_chunks ORDER BY id")?;
            rep.chunk_ids = st
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        tx.execute_batch(
            "CREATE TEMP TABLE del_answers AS
               SELECT DISTINCT derived_id AS id FROM lineage
               WHERE derived_type = 'answer' AND source_type = 'chunk' AND source_id IN (SELECT id FROM temp.del_chunks);
             CREATE TEMP TABLE del_entities AS
               SELECT src_id AS id FROM edges WHERE source_chunk_id IN (SELECT id FROM temp.del_chunks)
               UNION SELECT dst_id FROM edges WHERE source_chunk_id IN (SELECT id FROM temp.del_chunks);",
        )?;
        rep.edges = tx.execute(
            "DELETE FROM edges WHERE source_chunk_id IN (SELECT id FROM temp.del_chunks)",
            [],
        )?;
        rep.entities = tx.execute(
            "DELETE FROM entities WHERE id IN (SELECT id FROM temp.del_entities)
               AND id NOT IN (SELECT src_id FROM edges UNION SELECT dst_id FROM edges)",
            [],
        )?;
        rep.facts = tx.execute(
            "DELETE FROM facts WHERE source IN (SELECT id FROM temp.del_chunks)",
            [],
        )?;
        rep.cached_answers = tx.execute(
            "DELETE FROM answer_cache WHERE id IN (SELECT id FROM temp.del_answers)",
            [],
        )?;
        rep.summaries_invalidated = tx.execute(
            "UPDATE summaries SET text = NULL, stale = 1 WHERE id IN (
               SELECT derived_id FROM lineage WHERE derived_type = 'summary' AND (
                 (source_type = 'chunk' AND source_id IN (SELECT id FROM temp.del_chunks))
                 OR (source_type = 'document' AND source_id = ?1)))",
            params![doc_id],
        )?;
        tx.execute(
            "DELETE FROM lineage WHERE
               (source_type = 'chunk' AND source_id IN (SELECT id FROM temp.del_chunks))
               OR (source_type = 'document' AND source_id = ?1)
               OR (derived_type = 'chunk' AND derived_id IN (SELECT id FROM temp.del_chunks))
               OR (derived_type = 'answer' AND derived_id IN (SELECT id FROM temp.del_answers))",
            params![doc_id],
        )?;
        tx.execute("DELETE FROM chunks WHERE document_id = ?1", params![doc_id])?;
        tx.execute("DELETE FROM documents WHERE id = ?1", params![doc_id])?;
        tx.execute_batch("DROP TABLE temp.del_chunks; DROP TABLE temp.del_answers; DROP TABLE temp.del_entities;")?;
        tx.commit()?;
        Ok(rep)
    }

    /// Count rows anywhere in the store whose text columns contain `needle`.
    /// Used by the deletion test ("no trace left") and diagnostics.
    pub fn rows_containing(&self, needle: &str) -> Result<usize> {
        let tables: Vec<String> = {
            let mut st = self.conn.prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            )?;
            st.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut total = 0usize;
        for t in tables {
            let cols: Vec<String> = {
                let mut st = self
                    .conn
                    .prepare(&format!("SELECT name, type FROM pragma_table_info('{t}')"))?;
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                    .filter_map(|c| c.ok())
                    .filter(|(_, ty)| ty.eq_ignore_ascii_case("TEXT"))
                    .map(|(n, _)| n)
                    .collect()
            };
            if cols.is_empty() {
                continue;
            }
            let cond = cols
                .iter()
                .map(|c| format!("instr(coalesce({c}, ''), ?1) > 0"))
                .collect::<Vec<_>>()
                .join(" OR ");
            let n: i64 = self.conn.query_row(
                &format!("SELECT count(*) FROM {t} WHERE {cond}"),
                params![needle],
                |r| r.get(0),
            )?;
            total += n as usize;
        }
        Ok(total)
    }

    pub fn document_exists(&self, doc_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM documents WHERE id = ?1",
                params![doc_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Create the workspace and source rows if missing.
    pub fn ensure_source(&self, workspace_id: &str, source_id: &str, path: &str) -> Result<()> {
        let now = now_ms();
        self.conn.execute(
            "INSERT OR IGNORE INTO workspaces (id, name, privacy_level, created_at) VALUES (?1, ?1, 'private', ?2)",
            params![workspace_id, now],
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO sources (id, workspace_id, type, path, added_at) VALUES (?1, ?2, 'folder', ?3, ?4)",
            params![source_id, workspace_id, path, now],
        )?;
        Ok(())
    }

    /// Forget a folder. Its documents must already be deleted ([`Store::delete_document`]).
    pub fn delete_source(&self, source_id: &str) -> Result<bool> {
        let n = self
            .conn
            .execute("DELETE FROM sources WHERE id = ?1", params![source_id])?;
        Ok(n > 0)
    }

    pub fn source_path(&self, source_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT path FROM sources WHERE id = ?1",
                params![source_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Size, mtime and content hash last recorded for a document (change detection).
    pub fn document_state(&self, doc_id: &str) -> Result<Option<DocState>> {
        Ok(self
            .conn
            .query_row(
                "SELECT size, mtime_ms, content_hash, status, skip_reason FROM documents WHERE id = ?1",
                params![doc_id],
                |r| {
                    Ok(DocState {
                        size: r.get::<_, Option<i64>>(0)?.unwrap_or(0) as u64,
                        mtime_ms: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                        hash: r.get::<_, Option<Vec<u8>>>(2)?,
                        status: r.get(3)?,
                        skip_reason: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Ids and paths of every document recorded for a source (deleted-file detection).
    pub fn documents_for_source(&self, source_id: &str) -> Result<Vec<(String, String)>> {
        let mut st = self
            .conn
            .prepare("SELECT id, path FROM documents WHERE source_id = ?1")?;
        let rows = st.query_map(params![source_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replace a document and all its chunks in one transaction. Everything derived from the
    /// old version is removed first via [`Store::delete_document`] (lineage cascade).
    pub fn replace_document(
        &mut self,
        doc: &NewDocument,
        chunks: &[NewChunk],
    ) -> Result<DeletionReport> {
        let old = self.delete_document(&doc.id)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO documents (id, source_id, path, title, mime, size, mtime_ms, content_hash, indexed_at, status, skip_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                doc.id, doc.source_id, doc.path, doc.title, doc.mime, doc.size as i64, doc.mtime_ms,
                doc.content_hash, now_ms(), doc.status, doc.skip_reason
            ],
        )?;
        {
            let mut ins = tx.prepare(
                "INSERT INTO chunks (id, document_id, ord, text, context_header, page, section, token_count, sensitivity)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            let mut lin = tx.prepare("INSERT INTO lineage VALUES ('chunk', ?1, 'document', ?2)")?;
            for c in chunks {
                ins.execute(params![
                    c.id,
                    doc.id,
                    c.ord,
                    c.text,
                    c.context_header,
                    c.page,
                    c.section,
                    c.token_count,
                    c.sensitivity
                ])?;
                lin.execute(params![c.id, doc.id])?;
            }
        }
        tx.commit()?;
        Ok(old)
    }

    /// Text, header, sensitivity and document path for chunk ids (search results, snippets).
    pub fn chunk_details(&self, ids: &[String]) -> Result<Vec<ChunkDetail>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.text, c.context_header, c.sensitivity, d.id, d.path, c.page
             FROM chunks c JOIN documents d ON d.id = c.document_id WHERE c.id = ?1",
        )?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(d) = st
                .query_row(params![id], |r| {
                    Ok(ChunkDetail {
                        chunk_id: r.get(0)?,
                        text: r.get(1)?,
                        context_header: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        sensitivity: r.get(3)?,
                        doc_id: r.get(4)?,
                        path: r.get(5)?,
                        page: r.get(6)?,
                    })
                })
                .optional()?
            {
                out.push(d);
            }
        }
        Ok(out)
    }

    /// Every content chunk of a document in reading order, for the built-in viewer. The
    /// file-name chunk (`<doc>:name`) is left out.
    pub fn document_chunks(&self, doc_id: &str) -> Result<Vec<ChunkDetail>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.text, c.context_header, c.sensitivity, d.id, d.path, c.page
             FROM chunks c JOIN documents d ON d.id = c.document_id
             WHERE c.document_id = ?1 AND c.id <> ?1 || ':name' ORDER BY c.ord",
        )?;
        let rows = st.query_map(params![doc_id], |r| {
            Ok(ChunkDetail {
                chunk_id: r.get(0)?,
                text: r.get(1)?,
                context_header: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                sensitivity: r.get(3)?,
                doc_id: r.get(4)?,
                path: r.get(5)?,
                page: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Path, title, status and skip reason of one document.
    pub fn document_info(&self, doc_id: &str) -> Result<Option<DocumentInfo>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, path, title, status, skip_reason, mtime_ms FROM documents WHERE id = ?1",
                params![doc_id],
                DocumentInfo::from_row,
            )
            .optional()?)
    }

    /// Folders added to Kairo, with how many documents are indexed, name-only or failed.
    pub fn sources(&self) -> Result<Vec<SourceInfo>> {
        let mut st = self.conn.prepare(
            "SELECT s.id, s.path,
                    count(d.id),
                    coalesce(sum(d.status = 'indexed'), 0),
                    coalesce(sum(d.status = 'name_only'), 0),
                    coalesce(sum(d.status = 'error'), 0),
                    coalesce(sum(d.status = 'indexed' AND d.skip_reason IS NOT NULL), 0)
             FROM sources s LEFT JOIN documents d ON d.source_id = s.id
             GROUP BY s.id ORDER BY s.added_at",
        )?;
        let rows = st.query_map([], |r| {
            Ok(SourceInfo {
                id: r.get(0)?,
                path: r.get(1)?,
                documents: r.get::<_, i64>(2)? as u64,
                indexed: r.get::<_, i64>(3)? as u64,
                name_only: r.get::<_, i64>(4)? as u64,
                errors: r.get::<_, i64>(5)? as u64,
                partial: r.get::<_, i64>(6)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Documents that are not fully indexed (name only or failed), with the reason; errors
    /// first, then by path. Shown in the app so nothing is skipped silently.
    pub fn not_fully_indexed(&self, source_id: &str, limit: usize) -> Result<Vec<DocumentInfo>> {
        let mut st = self.conn.prepare(
            "SELECT id, path, title, status, skip_reason, mtime_ms FROM documents
             WHERE source_id = ?1 AND (status <> 'indexed' OR skip_reason IS NOT NULL)
             ORDER BY CASE status WHEN 'error' THEN 0 WHEN 'indexed' THEN 1 ELSE 2 END, path
             LIMIT ?2",
        )?;
        let rows = st.query_map(params![source_id, limit as i64], DocumentInfo::from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A setting, or `None` if never set.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn counts(&self) -> Result<(u64, u64)> {
        let d: i64 = self
            .conn
            .query_row("SELECT count(*) FROM documents", [], |r| r.get(0))?;
        let c: i64 = self
            .conn
            .query_row("SELECT count(*) FROM chunks", [], |r| r.get(0))?;
        Ok((d as u64, c as u64))
    }

    /// Total UTF-8 bytes of chunk text (the "extracted text size" of README §19's index-size
    /// budget; chunk overlap makes it slightly larger than the documents' text).
    pub fn text_bytes(&self) -> Result<u64> {
        let n: i64 = self.conn.query_row(
            "SELECT coalesce(sum(length(CAST(text AS BLOB))), 0) FROM chunks",
            [],
            |r| r.get(0),
        )?;
        Ok(n as u64)
    }

    /// Privacy ledger (README §14.4): one row per request that leaves the machine. Records
    /// where, how much and why, never the content. Written **before** the request is sent.
    pub fn record_egress(&self, e: &EgressRecord) -> Result<()> {
        let mut id = [0u8; 8];
        getrandom::fill(&mut id).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
        self.conn.execute(
            "INSERT INTO privacy_ledger (id, ts, channel, destination, workspace_id, bytes, chunk_ids, redactions, purpose)
             VALUES (?1, ?2, ?3, ?4, 'default', ?5, ?6, ?7, ?8)",
            (
                &id,
                now_ms(),
                &e.channel,
                &e.destination,
                e.bytes as i64,
                e.chunk_ids.join(","),
                e.redactions as i64,
                &e.purpose,
            ),
        )?;
        Ok(())
    }

    /// Most recent ledger rows first.
    pub fn egress_log(&self, limit: usize) -> Result<Vec<(i64, EgressRecord)>> {
        let mut st = self.conn.prepare(
            "SELECT ts, channel, destination, bytes, chunk_ids, redactions, purpose
             FROM privacy_ledger ORDER BY ts DESC LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            let ids: String = r.get(4)?;
            Ok((
                r.get(0)?,
                EgressRecord {
                    channel: r.get(1)?,
                    destination: r.get(2)?,
                    bytes: r.get::<_, i64>(3)? as usize,
                    chunk_ids: ids
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                    redactions: r.get::<_, i64>(5)? as usize,
                    purpose: r.get(6)?,
                },
            ))
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressRecord {
    pub channel: String,
    pub destination: String,
    pub bytes: usize,
    pub redactions: usize,
    pub purpose: String,
    pub chunk_ids: Vec<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: String,
    pub path: String,
    pub documents: u64,
    pub indexed: u64,
    pub name_only: u64,
    pub errors: u64,
    /// Indexed, but with a note: no text found, or passages left out for the plan.
    pub partial: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentInfo {
    pub id: String,
    pub path: String,
    pub title: String,
    /// indexed | name_only | error
    pub status: String,
    pub skip_reason: Option<String>,
    pub mtime_ms: i64,
}

impl DocumentInfo {
    fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            path: r.get(1)?,
            title: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            status: r.get(3)?,
            skip_reason: r.get(4)?,
            mtime_ms: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocState {
    pub size: u64,
    pub mtime_ms: i64,
    pub hash: Option<Vec<u8>>,
    pub status: String,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewDocument {
    pub id: String,
    pub source_id: String,
    pub path: String,
    pub title: String,
    pub mime: Option<String>,
    pub size: u64,
    pub mtime_ms: i64,
    pub content_hash: Option<Vec<u8>>,
    /// indexed | name_only | error
    pub status: String,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChunk {
    pub id: String,
    pub ord: u32,
    pub text: String,
    pub context_header: String,
    pub page: Option<u32>,
    pub section: Option<String>,
    pub token_count: u32,
    /// normal | personal | secret
    pub sensitivity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkDetail {
    pub chunk_id: String,
    pub doc_id: String,
    pub path: String,
    pub text: String,
    pub context_header: String,
    pub sensitivity: String,
    pub page: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7u8; 32];

    fn seed(s: &Store) {
        let c = s.conn();
        c.execute_batch(
            "INSERT INTO workspaces VALUES ('w1','Default','private',0);
             INSERT INTO sources VALUES ('s1','w1','folder','C:/docs',0);
             INSERT INTO documents (id, source_id, path, status) VALUES
               ('d1','s1','C:/docs/acme.pdf','indexed'), ('d2','s1','C:/docs/beta.pdf','indexed');
             INSERT INTO chunks (id, document_id, ord, text) VALUES
               ('c1','d1',0,'SECRET-CLAUSE-D1 liability capped at 50 lakh'),
               ('c2','d1',1,'Ramesh Shah signed for Acme'),
               ('c3','d2',0,'Beta contract mentions Kavita Desai');
             INSERT INTO entities VALUES
               ('e_ramesh','person','Ramesh Shah',NULL,NULL,0.9,0),
               ('e_kavita','person','Kavita Desai',NULL,NULL,0.9,0);
             INSERT INTO edges VALUES
               ('x1','e_ramesh','d1','MENTIONS',NULL,'c2',0.7,'L1',NULL,NULL,0),
               ('x2','e_kavita','d2','MENTIONS',NULL,'c3',0.7,'L1',NULL,NULL,0),
               ('x3','e_kavita','d1','MENTIONS',NULL,'c1',0.7,'L1',NULL,NULL,0);
             INSERT INTO facts VALUES
               ('f1','e_ramesh','role','signatory','c2',NULL,0.8,NULL,NULL,NULL,0),
               ('f2','e_kavita','role','approver','user','me',1.0,'confirmed',NULL,NULL,0);
             INSERT INTO answer_cache VALUES
               ('a1','h1','The cap is 50 lakh [SECRET-CLAUSE-D1]',0),
               ('a2','h2','Kavita approved Beta',0);
             INSERT INTO summaries VALUES
               ('sum1','folder','s1',1,'Acme cap SECRET-CLAUSE-D1; Beta approved',0,0);
             INSERT INTO lineage VALUES
               ('answer','a1','chunk','c1'), ('answer','a2','chunk','c3'),
               ('summary','sum1','chunk','c1'), ('summary','sum1','chunk','c3'),
               ('chunk','c1','document','d1'), ('chunk','c2','document','d1'), ('chunk','c3','document','d2');",
        )
        .unwrap();
    }

    #[test]
    fn migration_4_backfills_tokens_and_renames_the_waiting_reason() {
        if encryption_available() {
            return; // the raw connection below can't open an encrypted file
        }
        let dir = std::env::temp_dir().join(format!("kairo-store-m4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("k.db");
        let _ = std::fs::remove_file(&path);
        {
            let c = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..3] {
                c.execute_batch(sql).unwrap();
            }
            c.pragma_update(None, "user_version", 3).unwrap();
            c.execute_batch(
                "INSERT INTO workspaces (id, name, created_at) VALUES ('w', 'w', 0);
                 INSERT INTO sources (id, workspace_id, type, path, added_at) VALUES ('s1', 'w', 'folder', 'C:/d', 0);
                 INSERT INTO documents (id, source_id, path, status, skip_reason) VALUES
                   ('d1', 's1', 'C:/d/a.txt', 'indexed', NULL),
                   ('d2', 's1', 'C:/d/b.txt', 'name_only', 'Waiting · over this month''s file limit');
                 INSERT INTO chunks (id, document_id, ord, text, token_count) VALUES
                   ('d1:0', 'd1', 0, 'x', 40), ('d1:1', 'd1', 1, 'y', 60);
                 INSERT INTO file_usage (doc_id, period) VALUES ('d1', '2026-11-30');",
            )
            .unwrap();
        }
        let s = Store::open(&path, &KEY).unwrap();
        assert_eq!(s.schema_version().unwrap(), MIGRATIONS.len());
        let (t, peak): (i64, i64) = s
            .conn()
            .query_row(
                "SELECT tokens, doc_tokens FROM file_usage WHERE doc_id = 'd1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((t, peak), (100, 100));
        assert_eq!(
            s.document_info("d2")
                .unwrap()
                .unwrap()
                .skip_reason
                .as_deref(),
            Some("Waiting · more than what's left of this month's limit")
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_v3_folder_without_the_hash_column_is_repaired() {
        let dir = std::env::temp_dir().join(format!("kairo-store-repair-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("k.db");
        let _ = std::fs::remove_file(&db);
        let key = KEY;
        {
            let s = Store::open(&db, &key).unwrap();
            s.conn()
                .execute_batch("ALTER TABLE file_usage DROP COLUMN hash;")
                .unwrap();
        }
        let s = Store::open(&db, &key).unwrap();
        s.conn()
            .execute(
                "INSERT INTO file_usage (doc_id, period, hash) VALUES ('d', '2026-01-01', x'00')",
                [],
            )
            .unwrap();
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrations_apply_once() {
        let s = Store::open_in_memory(&KEY).unwrap();
        assert_eq!(s.schema_version().unwrap(), MIGRATIONS.len());
    }

    #[test]
    fn reopening_a_file_store_keeps_data() {
        let dir = std::env::temp_dir().join(format!("kairo-store-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kairo.db");
        {
            let s = Store::open(&path, &KEY).unwrap();
            seed(&s);
        }
        let s = Store::open(&path, &KEY).unwrap();
        assert!(s.document_exists("d1").unwrap());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_document_leaves_no_trace() {
        let mut s = Store::open_in_memory(&KEY).unwrap();
        seed(&s);
        assert!(s.rows_containing("SECRET-CLAUSE-D1").unwrap() >= 3);

        let rep = s.delete_document("d1").unwrap();
        assert_eq!(rep.chunk_ids, vec!["c1".to_string(), "c2".to_string()]);
        assert_eq!(rep.edges, 2);
        assert_eq!(rep.entities, 1, "Ramesh only appeared in d1");
        assert_eq!(rep.facts, 1, "fact sourced from c2 removed; user fact kept");
        assert_eq!(rep.cached_answers, 1);
        assert_eq!(rep.summaries_invalidated, 1);

        // No text from d1 anywhere in the store.
        assert_eq!(s.rows_containing("SECRET-CLAUSE-D1").unwrap(), 0);
        assert_eq!(s.rows_containing("Ramesh Shah").unwrap(), 0);
        // No dangling references to d1 or its chunks.
        let c = s.conn();
        let refs: i64 = c
            .query_row(
                "SELECT (SELECT count(*) FROM lineage WHERE source_id IN ('d1','c1','c2') OR derived_id IN ('c1','c2','a1'))
                      + (SELECT count(*) FROM edges WHERE source_chunk_id IN ('c1','c2'))
                      + (SELECT count(*) FROM chunks WHERE document_id = 'd1')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(refs, 0);
        // Unrelated data survives.
        assert!(s.document_exists("d2").unwrap());
        assert_eq!(
            s.rows_containing("Kavita Desai").unwrap(),
            2,
            "entity + chunk c3 remain"
        );
        let stale: i64 = c
            .query_row("SELECT stale FROM summaries WHERE id='sum1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(stale, 1);
        let user_fact: i64 = c
            .query_row("SELECT count(*) FROM facts WHERE id='f2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(user_fact, 1);
    }

    #[test]
    fn settings_round_trip_and_survive_reopen() {
        let dir = std::env::temp_dir().join(format!("kairo-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kairo.db");
        {
            let s = Store::open(&path, &KEY).unwrap();
            assert_eq!(s.setting("offline").unwrap(), None);
            s.set_setting("offline", "1").unwrap();
            s.set_setting("offline", "0").unwrap();
            s.set_setting("offline", "1").unwrap();
        }
        let s = Store::open(&path, &KEY).unwrap();
        assert_eq!(s.setting("offline").unwrap().as_deref(), Some("1"));
        assert_eq!(s.schema_version().unwrap(), MIGRATIONS.len());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn viewer_and_folder_queries() {
        let s = Store::open_in_memory(&KEY).unwrap();
        seed(&s);
        s.conn()
            .execute_batch(
                "INSERT INTO chunks (id, document_id, ord, text) VALUES ('d1:name','d1',99,'acme.pdf');
                 INSERT INTO documents (id, source_id, path, status, skip_reason) VALUES
                   ('d3','s1','C:/docs/big.zip','name_only','file too large'),
                   ('d4','s1','C:/docs/bad.pdf','error','parser crashed');",
            )
            .unwrap();
        let chunks = s.document_chunks("d1").unwrap();
        let ids: Vec<&str> = chunks.iter().map(|c| c.chunk_id.as_str()).collect();
        assert_eq!(ids, ["c1", "c2"], "reading order, no name chunk");
        assert_eq!(s.document_info("d3").unwrap().unwrap().status, "name_only");
        assert!(s.document_info("nope").unwrap().is_none());

        let src = s.sources().unwrap();
        assert_eq!(src.len(), 1);
        assert_eq!(
            (
                src[0].documents,
                src[0].indexed,
                src[0].name_only,
                src[0].errors
            ),
            (4, 2, 1, 1)
        );
        let skipped = s.not_fully_indexed("s1", 10).unwrap();
        let paths: Vec<&str> = skipped.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(
            paths,
            ["C:/docs/bad.pdf", "C:/docs/big.zip"],
            "errors first"
        );
        assert_eq!(skipped[1].skip_reason.as_deref(), Some("file too large"));
    }

    #[test]
    fn deleting_unknown_document_is_a_no_op() {
        let mut s = Store::open_in_memory(&KEY).unwrap();
        seed(&s);
        assert_eq!(
            s.delete_document("nope").unwrap(),
            DeletionReport::default()
        );
        assert!(s.document_exists("d1").unwrap());
    }

    #[test]
    fn replace_document_swaps_chunks_and_lineage() {
        let mut s = Store::open_in_memory(&KEY).unwrap();
        s.ensure_source("w1", "s1", "C:/docs").unwrap();
        let doc = |hash: u8| NewDocument {
            id: "d9".into(),
            source_id: "s1".into(),
            path: "C:/docs/a.txt".into(),
            title: "a.txt".into(),
            mime: None,
            size: 10,
            mtime_ms: 1,
            content_hash: Some(vec![hash; 32]),
            status: "indexed".into(),
            skip_reason: None,
        };
        let ch = |id: &str, text: &str| NewChunk {
            id: id.into(),
            ord: 0,
            text: text.into(),
            context_header: "[a.txt]".into(),
            page: None,
            section: None,
            token_count: 3,
            sensitivity: "normal".into(),
        };
        s.replace_document(&doc(1), &[ch("d9:0", "OLD-VERSION text")])
            .unwrap();
        assert_eq!(
            s.document_state("d9").unwrap().unwrap().hash,
            Some(vec![1; 32])
        );
        let rep = s
            .replace_document(&doc(2), &[ch("d9:0", "new version"), ch("d9:1", "more")])
            .unwrap();
        assert_eq!(rep.chunk_ids, vec!["d9:0".to_string()]);
        assert_eq!(
            s.rows_containing("OLD-VERSION").unwrap(),
            0,
            "old text fully replaced"
        );
        assert_eq!(s.counts().unwrap(), (1, 2));
        let details = s.chunk_details(&["d9:1".into()]).unwrap();
        assert_eq!(details[0].path, "C:/docs/a.txt");
        assert_eq!(s.documents_for_source("s1").unwrap().len(), 1);
    }

    #[cfg(feature = "sqlcipher")]
    #[test]
    fn wrong_key_is_rejected() {
        let dir = std::env::temp_dir().join(format!("kairo-store-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("k.db");
        drop(Store::open(&path, &KEY).unwrap());
        assert!(matches!(
            Store::open(&path, &[9u8; 32]),
            Err(Error::WrongKeyOrCorrupt)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
