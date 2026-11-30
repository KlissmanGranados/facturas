-- Withholdings on one specific tax. A catalog withholding may point to a
-- catalog tax (`base_tax_id`, cleared when that tax is deleted, which leaves
-- the withholding unusable until edited). Documents never use that id: each
-- invoice tax line gets a document-local `key` and a withholding line points
-- to it through `base_tax_key`, so the snapshot survives any catalog change.
ALTER TABLE withholdings DROP CONSTRAINT withholdings_base_check;
ALTER TABLE withholdings
    ADD COLUMN base_tax_id BIGINT,
    ADD CONSTRAINT withholdings_base_check CHECK (base IN ('subtotal', 'taxes', 'tax')),
    ADD CONSTRAINT withholdings_base_tax_check CHECK (base_tax_id IS NULL OR base = 'tax'),
    ADD CONSTRAINT withholdings_base_tax_fkey FOREIGN KEY (base_tax_id, owner_id)
        REFERENCES taxes (id, owner_id) ON DELETE SET NULL (base_tax_id);

CREATE INDEX withholdings_base_tax_idx ON withholdings (base_tax_id);

ALTER TABLE invoice_taxes ADD COLUMN key TEXT;

-- Existing lines get t1, t2... by position within their invoice.
UPDATE invoice_taxes AS tax
SET key = 't' || numbered.position
FROM (
    SELECT id, row_number() OVER (PARTITION BY invoice_id ORDER BY id) AS position
    FROM invoice_taxes
) AS numbered
WHERE numbered.id = tax.id;

ALTER TABLE invoice_taxes
    ALTER COLUMN key SET NOT NULL,
    ADD CONSTRAINT invoice_taxes_key_key UNIQUE (invoice_id, key);

ALTER TABLE invoice_withholdings DROP CONSTRAINT invoice_withholdings_base_check;
ALTER TABLE invoice_withholdings
    ADD COLUMN base_tax_key TEXT,
    ADD CONSTRAINT invoice_withholdings_base_check CHECK (base IN ('subtotal', 'taxes', 'tax')),
    ADD CONSTRAINT invoice_withholdings_base_tax_check CHECK ((base = 'tax') = (base_tax_key IS NOT NULL));
