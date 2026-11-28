-- Kairo metadata schema v1 (README §18). Applied by migrations in lib.rs.

CREATE TABLE workspaces (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, privacy_level TEXT NOT NULL DEFAULT 'private',
  created_at INTEGER NOT NULL
);
CREATE TABLE sources (
  id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  type TEXT NOT NULL, path TEXT NOT NULL, added_at INTEGER NOT NULL
);
CREATE TABLE documents (
  id TEXT PRIMARY KEY, source_id TEXT NOT NULL REFERENCES sources(id),
  path TEXT NOT NULL, title TEXT, mime TEXT, size INTEGER, mtime_ms INTEGER,
  content_hash BLOB, indexed_at INTEGER,
  status TEXT NOT NULL,             -- indexed | name_only | error
  skip_reason TEXT, acl TEXT
);
CREATE INDEX documents_source ON documents(source_id);
CREATE UNIQUE INDEX documents_path ON documents(source_id, path);

CREATE TABLE chunks (
  id TEXT PRIMARY KEY, document_id TEXT NOT NULL REFERENCES documents(id),
  ord INTEGER NOT NULL, text TEXT NOT NULL, context_header TEXT,
  page INTEGER, section TEXT, token_count INTEGER,
  sensitivity TEXT NOT NULL DEFAULT 'normal',   -- normal | personal | secret
  embedding_model_id TEXT
);
CREATE INDEX chunks_document ON chunks(document_id);

CREATE TABLE entities (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, name TEXT NOT NULL, aliases TEXT,
  canonical_key TEXT, confidence REAL, created_at INTEGER NOT NULL
);
CREATE TABLE edges (
  id TEXT PRIMARY KEY, src_id TEXT NOT NULL, dst_id TEXT NOT NULL, type TEXT NOT NULL, label TEXT,
  source_chunk_id TEXT NOT NULL,     -- no fact without a source
  confidence REAL, extracted_by TEXT, valid_from INTEGER, valid_to INTEGER, created_at INTEGER NOT NULL
);
CREATE INDEX edges_src ON edges(src_id, type);
CREATE INDEX edges_dst ON edges(dst_id, type);
CREATE INDEX edges_chunk ON edges(source_chunk_id);
CREATE TABLE merge_log (
  id TEXT PRIMARY KEY, kept_id TEXT, merged_id TEXT, score REAL, decided_by TEXT, created_at INTEGER
);

CREATE TABLE summaries (
  id TEXT PRIMARY KEY, scope TEXT NOT NULL, scope_id TEXT, level INTEGER,
  text TEXT, updated_at INTEGER, stale INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE facts (
  id TEXT PRIMARY KEY, subject_id TEXT, predicate TEXT, object TEXT,
  source TEXT NOT NULL,              -- 'user' or a chunk id
  author TEXT, trust REAL, review_state TEXT, valid_from INTEGER, valid_to INTEGER, created_at INTEGER NOT NULL
);
CREATE INDEX facts_source ON facts(source);
CREATE TABLE answer_cache (
  id TEXT PRIMARY KEY, query_hash TEXT NOT NULL, answer TEXT NOT NULL, created_at INTEGER NOT NULL
);

-- Every derived item -> its sources. Powers complete deletion (README §15.3).
CREATE TABLE lineage (
  derived_type TEXT NOT NULL, derived_id TEXT NOT NULL, source_type TEXT NOT NULL, source_id TEXT NOT NULL,
  PRIMARY KEY (derived_type, derived_id, source_type, source_id)
) WITHOUT ROWID;
CREATE INDEX lineage_src ON lineage(source_type, source_id);

CREATE TABLE privacy_ledger (
  id TEXT PRIMARY KEY, ts INTEGER NOT NULL, channel TEXT NOT NULL, destination TEXT,
  workspace_id TEXT, bytes INTEGER, chunk_ids TEXT, redactions INTEGER, purpose TEXT
);
CREATE TABLE mcp_grants (
  client_id TEXT PRIMARY KEY, client_name TEXT, workspaces TEXT, max_results INTEGER,
  rate_per_min INTEGER, expires_at INTEGER, revoked INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
);
CREATE TABLE queries (
  id TEXT PRIMARY KEY, text TEXT, route TEXT, latency_ms INTEGER, confidence TEXT,
  feedback INTEGER, created_at INTEGER NOT NULL
);
