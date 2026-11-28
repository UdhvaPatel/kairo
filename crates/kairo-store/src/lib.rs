//! Kairo metadata store (README §18): schema, migrations, encryption and complete deletion.
//!
//! Encryption: with the `sqlcipher` feature the database is encrypted with the master key
//! (ADR-0009). Without it, **release builds refuse to open a store**, so an unencrypted
//! build can never ship by accident; debug builds print a warning.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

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
        let current: usize = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<usize> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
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
    fn deleting_unknown_document_is_a_no_op() {
        let mut s = Store::open_in_memory(&KEY).unwrap();
        seed(&s);
        assert_eq!(
            s.delete_document("nope").unwrap(),
            DeletionReport::default()
        );
        assert!(s.document_exists("d1").unwrap());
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
