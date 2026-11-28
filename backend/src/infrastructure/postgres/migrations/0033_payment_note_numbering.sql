-- Payment notes (received invoices) are numbered by the server, like
-- collection notes, from their own per-account sequence. The number the
-- supplier printed moves to `supplier_reference`, which stays unique per
-- account and supplier (what the hand-typed number used to be).
ALTER TABLE invoices ADD COLUMN supplier_reference TEXT;

-- Dropped before the renumbering so no transient state can collide with it.
DROP INDEX invoices_received_number_key;

UPDATE invoices
SET supplier_reference = COALESCE(NULLIF(btrim(invoice_number), ''), 'S/N')
WHERE direction = 'received';

-- Existing payment notes are renumbered per account, oldest first.
WITH numbered AS (
    SELECT id, row_number() OVER (PARTITION BY owner_id ORDER BY date, id) AS position
    FROM invoices
    WHERE direction = 'received'
)
UPDATE invoices
SET invoice_number = CASE
        WHEN numbered.position < 1000000 THEN lpad(numbered.position::text, 6, '0')
        ELSE numbered.position::text
    END
FROM numbered
WHERE invoices.id = numbered.id;

ALTER TABLE invoices
    ADD CONSTRAINT invoices_supplier_reference_check CHECK (
        (direction = 'issued' AND supplier_reference IS NULL)
        OR (direction = 'received' AND supplier_reference IS NOT NULL AND btrim(supplier_reference) <> '')
    );

CREATE UNIQUE INDEX invoices_received_reference_key
    ON invoices (owner_id, client_id, supplier_reference)
    WHERE direction = 'received';

CREATE UNIQUE INDEX invoices_received_number_key
    ON invoices (owner_id, invoice_number)
    WHERE direction = 'received';

COMMENT ON COLUMN invoices.supplier_reference IS 'Payment notes only: the supplier''s own invoice number, unique per account and supplier.';

-- One counter per account, direction and kind. Payment notes use the fiscal
-- counter of their own direction.
ALTER TABLE invoice_number_sequences
    ADD COLUMN direction TEXT NOT NULL DEFAULT 'issued',
    ADD CONSTRAINT invoice_number_sequences_direction_check CHECK (direction IN ('issued', 'received'));

ALTER TABLE invoice_number_sequences DROP CONSTRAINT invoice_number_sequences_pkey;
ALTER TABLE invoice_number_sequences ADD PRIMARY KEY (owner_id, direction, fiscal);

INSERT INTO invoice_number_sequences (owner_id, direction, fiscal, last_value)
SELECT owner_id, 'received', true, count(*)
FROM invoices
WHERE direction = 'received'
GROUP BY owner_id;
