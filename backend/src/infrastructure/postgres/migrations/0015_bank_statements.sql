-- Bank statements: the owner's bank accounts, the uploaded statement files
-- (one row per import attempt) and the movements read from them. Money is
-- stored as signed BIGINT cents of the account currency: credits are
-- positive, debits negative.
CREATE TABLE bank_accounts (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bank_code TEXT NOT NULL,
    alias TEXT NOT NULL,
    account_mask TEXT NOT NULL DEFAULT '',
    currency_code TEXT NOT NULL DEFAULT 'VES',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT bank_accounts_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT bank_accounts_bank_code_check CHECK (bank_code ~ '^[0-9]{4}$')
);

COMMENT ON COLUMN bank_accounts.bank_code IS 'Four-digit bank code (SUDEBAN), e.g. 0134 Banesco.';
COMMENT ON COLUMN bank_accounts.account_mask IS 'Masked account number shown to the user, never the full number.';

CREATE INDEX bank_accounts_owner_idx ON bank_accounts (owner_id);

CREATE TABLE statement_imports (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bank_account_id BIGINT NOT NULL,
    format TEXT,
    file_name TEXT NOT NULL,
    file_sha256 TEXT NOT NULL,
    storage_key TEXT,
    status TEXT NOT NULL,
    period_from DATE,
    period_to DATE,
    opening_balance_cents BIGINT,
    closing_balance_cents BIGINT,
    rows_total INTEGER NOT NULL DEFAULT 0,
    rows_inserted INTEGER NOT NULL DEFAULT 0,
    rows_duplicated INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,
    error_line INTEGER,
    uploaded_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    uploaded_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT statement_imports_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT statement_imports_bank_account_fkey FOREIGN KEY (bank_account_id, owner_id)
        REFERENCES bank_accounts (id, owner_id) ON DELETE RESTRICT,
    CONSTRAINT statement_imports_status_check CHECK (status IN ('COMPLETED', 'FAILED')),
    CONSTRAINT statement_imports_format_check CHECK (format IS NULL OR format IN ('BANESCO_TXT', 'BDV_PDF'))
);

COMMENT ON COLUMN statement_imports.file_sha256 IS 'Lowercase hex sha256 of the uploaded bytes.';
COMMENT ON COLUMN statement_imports.storage_key IS 'Name of the original file in the file storage; NULL when the import failed.';
COMMENT ON COLUMN statement_imports.error_code IS 'Error code of a FAILED import; its movements were not stored.';
COMMENT ON COLUMN statement_imports.error_line IS 'Line of the file that made a FAILED import fail, when known.';

-- Only a completed import blocks re-uploading the same bytes: a file that
-- failed to parse can be uploaded again once the parser is fixed.
CREATE UNIQUE INDEX statement_imports_file_key
    ON statement_imports (bank_account_id, file_sha256) WHERE status = 'COMPLETED';
CREATE INDEX statement_imports_account_idx ON statement_imports (bank_account_id, uploaded_at DESC);

CREATE TABLE bank_movements (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bank_account_id BIGINT NOT NULL,
    import_id BIGINT NOT NULL,
    booked_on DATE NOT NULL,
    reference TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    amount_cents BIGINT NOT NULL,
    balance_cents BIGINT,
    bank_tx_code TEXT,
    line_no INTEGER NOT NULL,
    raw_line TEXT NOT NULL DEFAULT '',
    fingerprint TEXT NOT NULL,
    reconciliation_status TEXT NOT NULL DEFAULT 'UNMATCHED',
    CONSTRAINT bank_movements_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT bank_movements_account_fkey FOREIGN KEY (bank_account_id, owner_id)
        REFERENCES bank_accounts (id, owner_id) ON DELETE RESTRICT,
    CONSTRAINT bank_movements_import_fkey FOREIGN KEY (import_id, owner_id)
        REFERENCES statement_imports (id, owner_id) ON DELETE CASCADE,
    CONSTRAINT bank_movements_fingerprint_key UNIQUE (bank_account_id, fingerprint),
    CONSTRAINT bank_movements_status_check CHECK (reconciliation_status IN ('UNMATCHED', 'MATCHED', 'IGNORED'))
);

COMMENT ON COLUMN bank_movements.amount_cents IS 'Signed cents of the account currency: credit > 0, debit < 0.';
COMMENT ON COLUMN bank_movements.balance_cents IS 'Running balance after the movement, when the statement carries it.';
COMMENT ON COLUMN bank_movements.reference IS 'Bank reference. Not unique: a payment and its commission may share one.';
COMMENT ON COLUMN bank_movements.bank_tx_code IS 'Bank transaction type code (e.g. NC/ND), when the statement carries it.';
COMMENT ON COLUMN bank_movements.fingerprint IS 'sha256 of booked_on|reference|amount_cents|balance_cents; makes overlapping imports idempotent.';
COMMENT ON COLUMN bank_movements.raw_line IS 'The statement line the movement was read from.';

CREATE INDEX bank_movements_status_idx
    ON bank_movements (owner_id, reconciliation_status, booked_on DESC);
CREATE INDEX bank_movements_reference_idx
    ON bank_movements (owner_id, reference text_pattern_ops);
CREATE INDEX bank_movements_import_idx ON bank_movements (import_id);
