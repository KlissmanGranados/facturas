-- Indexes for two queries that scan their whole table today. Only indexes:
-- no data change, no constraint, no extension.
--
-- Each CREATE INDEX takes a SHARE lock: reads go on, writes to that table wait
-- until the build ends (sqlx runs a migration in a transaction, so
-- CONCURRENTLY is not available). Measured on PostgreSQL 17 at 380,000 bank
-- movements (200,000 of one owner, 72 MB table) and 500,000 sessions:
--   bank_movements_keyset_idx  about 0.4 s (21 MB)
--   auth_sessions_expires_idx  about 0.2 s
--   auth_sessions_revoked_idx  about 0.05 s (partial, holds revoked rows only)
-- so writes (an import, a login or a refresh) wait well under a second here;
-- the time grows about linearly with the rows.

-- The movement list and the export page by (booked_on, import_id, line_no,
-- id) descending inside an owner, with a keyset cursor: the first page of an
-- owner with 200,000 movements went from a parallel seq scan plus top-N sort
-- (25 to 33 ms) to an index scan that stops at the limit (0.1 to 1.3 ms).
CREATE INDEX IF NOT EXISTS bank_movements_keyset_idx
    ON bank_movements (owner_id, booked_on DESC, import_id DESC, line_no DESC, id DESC);

-- The session purge selects `revoked_at < $1 OR expires_at < $1`: a BitmapOr
-- of these two indexes replaces a sequential scan of every session on each
-- purge run (about 150 ms to 2.5 ms with 500 dead sessions among 500,000).
CREATE INDEX IF NOT EXISTS auth_sessions_expires_idx ON auth_sessions (expires_at);
CREATE INDEX IF NOT EXISTS auth_sessions_revoked_idx ON auth_sessions (revoked_at)
    WHERE revoked_at IS NOT NULL;
