-- Migration 4: the monthly limit counts tokens of text read, not files (ADR-0023).
-- tokens: what this row charges to `period`. doc_tokens: the file's size in tokens when last
-- charged (its peak), the basis for charging only growth when it changes.
ALTER TABLE file_usage ADD COLUMN tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE file_usage ADD COLUMN doc_tokens INTEGER NOT NULL DEFAULT 0;
-- Existing charges: the size Kairo holds for the file now (retired or removed rows have no
-- passages left and become 0: a one-time difference in the user's favour).
UPDATE file_usage SET
  tokens = coalesce((SELECT sum(token_count) FROM chunks c WHERE c.document_id = file_usage.doc_id), 0),
  doc_tokens = coalesce((SELECT sum(token_count) FROM chunks c WHERE c.document_id = file_usage.doc_id), 0);
-- The measured cost of files that are waiting (or too big), keyed by size and date, so they
-- are ordered exactly and not read again until they fit.
CREATE TABLE token_measure (
  doc_id TEXT PRIMARY KEY,
  size INTEGER NOT NULL,
  mtime_ms INTEGER NOT NULL,
  tokens INTEGER NOT NULL
);
-- The waiting reason's wording changed with the unit.
UPDATE documents SET skip_reason = 'Waiting · more than what''s left of this month''s limit'
  WHERE skip_reason = 'Waiting · over this month''s file limit';
