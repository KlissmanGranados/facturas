-- Durable queue of invoice export jobs. queued/running jobs are shown to
-- users as "processing"; the worker claims them with FOR UPDATE SKIP LOCKED
-- and every later change is fenced by the attempt number.
CREATE TABLE invoice_exports (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    requested_by BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    state TEXT NOT NULL DEFAULT 'queued',
    invoice_ids BIGINT[] NOT NULL,
    dedupe_key TEXT NOT NULL,
    file_name TEXT NOT NULL,
    stamp TIMESTAMP NOT NULL,
    size_bytes BIGINT,
    error_code TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    locked_until TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    CONSTRAINT invoice_exports_state_check
        CHECK (state IN ('queued', 'running', 'finished', 'failed')),
    CONSTRAINT invoice_exports_invoice_ids_check CHECK (cardinality(invoice_ids) > 0)
);

-- At most one in-flight job per owner, requester and selection: the basis of
-- idempotent export requests.
CREATE UNIQUE INDEX invoice_exports_in_flight_key
    ON invoice_exports (owner_id, requested_by, dedupe_key)
    WHERE state IN ('queued', 'running');

CREATE INDEX invoice_exports_requester_idx
    ON invoice_exports (owner_id, requested_by, created_at DESC, id DESC);

CREATE INDEX invoice_exports_pending_idx
    ON invoice_exports (id)
    WHERE state IN ('queued', 'running');

COMMENT ON COLUMN invoice_exports.dedupe_key IS 'md5 of the sorted, distinct invoice ids';
COMMENT ON COLUMN invoice_exports.stamp IS 'Wall-clock time that names the archive';
