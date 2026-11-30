-- Migration 3: the monthly file allowance (new_feature.md §3–§4). One row per file whose
-- content was read under a plan allowance, charged to the period it was first read in.
-- `used`: shown in a result or an answer's sources, or opened, since it was read. Removing an
-- unused file refunds its slot (the row is deleted); a used file keeps counting (removed = 1).
-- `hash`: content hash when charged; the same file added back is not charged again.
CREATE TABLE file_usage (
  doc_id TEXT PRIMARY KEY,
  period TEXT NOT NULL,
  used INTEGER NOT NULL DEFAULT 0,
  removed INTEGER NOT NULL DEFAULT 0,
  hash BLOB
);
CREATE INDEX file_usage_period ON file_usage(period);
