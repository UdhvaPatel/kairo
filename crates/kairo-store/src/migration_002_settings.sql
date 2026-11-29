-- Migration 2 (week 10): app settings (Offline mode, …). Small key/value pairs, encrypted with the database.
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
