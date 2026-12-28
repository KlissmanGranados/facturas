-- Pockets: savings the owner builds up over time. A pocket holds deposits
-- and withdrawals in one currency; its balance is always their sum, never a
-- stored figure. A movement may be backed by one bank movement and carry
-- receipt files.
CREATE TABLE pockets (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    currency_code TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pockets_id_owner_key UNIQUE (id, owner_id)
);

CREATE INDEX pockets_owner_idx ON pockets (owner_id);

-- Deleting a pocket that has movements is refused (NO ACTION), and so is
-- deleting a bank movement that backs one. A bank movement backs either one
-- pocket movement (UNIQUE) or one invoice (invoice_bank_links): both writers
-- lock the bank_movements row and require it to be UNMATCHED.
CREATE TABLE pocket_movements (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    pocket_id BIGINT NOT NULL,
    booked_on DATE NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    amount_cents BIGINT NOT NULL,
    bank_movement_id BIGINT,
    created_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pocket_movements_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT pocket_movements_pocket_fkey FOREIGN KEY (pocket_id, owner_id)
        REFERENCES pockets (id, owner_id),
    CONSTRAINT pocket_movements_bank_movement_fkey FOREIGN KEY (bank_movement_id, owner_id)
        REFERENCES bank_movements (id, owner_id),
    CONSTRAINT pocket_movements_bank_movement_key UNIQUE (bank_movement_id),
    CONSTRAINT pocket_movements_amount_check CHECK (amount_cents <> 0)
);

COMMENT ON COLUMN pocket_movements.amount_cents IS 'Signed cents of the pocket currency: deposit > 0, withdrawal < 0.';
COMMENT ON COLUMN pocket_movements.bank_movement_id IS 'Bank movement that backs it, if any; unique, so it is never used twice.';

CREATE INDEX pocket_movements_pocket_idx
    ON pocket_movements (pocket_id, booked_on DESC, id DESC);

CREATE TABLE pocket_movement_attachments (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    pocket_movement_id BIGINT NOT NULL,
    file_name TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL,
    stored_name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pocket_movement_attachments_stored_name_key UNIQUE (stored_name),
    CONSTRAINT pocket_movement_attachments_movement_fkey FOREIGN KEY (pocket_movement_id, owner_id)
        REFERENCES pocket_movements (id, owner_id) ON DELETE CASCADE
);

CREATE INDEX pocket_movement_attachments_movement_idx
    ON pocket_movement_attachments (pocket_movement_id);
