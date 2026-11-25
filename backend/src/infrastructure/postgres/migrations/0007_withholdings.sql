-- Withholdings (retenciones): a per-account catalog and a per-invoice
-- snapshot, mirroring taxes and invoice_taxes. A withholding is a percentage
-- of the invoice subtotal or of its taxes total that reduces the amount due.
-- Only adds tables; existing invoices have no withholdings.
CREATE TABLE withholdings (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    rate DOUBLE PRECISION NOT NULL,
    base TEXT NOT NULL DEFAULT 'subtotal',
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    CONSTRAINT withholdings_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT withholdings_rate_check CHECK (rate >= 0 AND rate <= 100),
    CONSTRAINT withholdings_base_check CHECK (base IN ('subtotal', 'taxes'))
);

CREATE UNIQUE INDEX withholdings_name_key ON withholdings (owner_id, lower(name));

CREATE TABLE invoice_withholdings (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_id BIGINT NOT NULL,
    withholding_id BIGINT,
    name TEXT NOT NULL,
    rate DOUBLE PRECISION NOT NULL,
    base TEXT NOT NULL DEFAULT 'subtotal',
    CONSTRAINT invoice_withholdings_base_check CHECK (base IN ('subtotal', 'taxes')),
    CONSTRAINT invoice_withholdings_invoice_fkey FOREIGN KEY (invoice_id, owner_id)
        REFERENCES invoices (id, owner_id) ON DELETE CASCADE,
    CONSTRAINT invoice_withholdings_withholding_fkey FOREIGN KEY (withholding_id, owner_id)
        REFERENCES withholdings (id, owner_id) ON DELETE SET NULL (withholding_id)
);

CREATE INDEX invoice_withholdings_invoice_idx ON invoice_withholdings (invoice_id);
CREATE INDEX invoice_withholdings_withholding_idx ON invoice_withholdings (withholding_id);
