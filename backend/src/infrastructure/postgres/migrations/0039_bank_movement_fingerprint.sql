-- The movement fingerprint no longer includes the running balance: the bank
-- lists a day's movements in a different order depending on when the export
-- is pulled, so each row's balance changed and the same movement was stored
-- again by a later import. The key becomes
-- sha256(booked_on|reference|amount_cents|occurrence), where occurrence is the
-- 0-based position of the row among the rows of its own import that share
-- (booked_on, reference, amount_cents), in line_no order. The Rust function
-- `ParsedStatement::fingerprints` computes the same text.

-- Rows already stored: position inside their import, and whether an earlier
-- import (lower id) of the same account already holds that occurrence (it
-- holds it when it has more rows of the group than this position). Same-import
-- repeats are real, separate movements and are never duplicates.
CREATE TEMP TABLE bank_movement_dedup ON COMMIT DROP AS
WITH ranked AS (
    SELECT id, bank_account_id, import_id, booked_on, reference, amount_cents,
           row_number() OVER (
               PARTITION BY bank_account_id, booked_on, reference, amount_cents, import_id
               ORDER BY line_no, id
           ) - 1 AS occurrence
    FROM bank_movements
),
per_import AS (
    SELECT bank_account_id, booked_on, reference, amount_cents, import_id, count(*) AS rows_in_import
    FROM bank_movements
    GROUP BY bank_account_id, booked_on, reference, amount_cents, import_id
),
earlier AS (
    SELECT bank_account_id, booked_on, reference, amount_cents, import_id,
           COALESCE(max(rows_in_import) OVER (
               PARTITION BY bank_account_id, booked_on, reference, amount_cents
               ORDER BY import_id
               ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
           ), 0) AS earlier_rows
    FROM per_import
)
SELECT ranked.id, ranked.import_id, ranked.occurrence,
       ranked.occurrence < earlier.earlier_rows AS is_duplicate
FROM ranked
JOIN earlier USING (bank_account_id, booked_on, reference, amount_cents, import_id);

-- A duplicate that was reconciled cannot be dropped silently: stop and let a
-- person decide.
DO $$
DECLARE
    blocked BIGINT;
BEGIN
    SELECT count(*) INTO blocked
    FROM bank_movement_dedup d
    JOIN bank_movements m ON m.id = d.id
    WHERE d.is_duplicate
      AND (m.reconciliation_status <> 'UNMATCHED'
           OR EXISTS (SELECT 1 FROM invoice_bank_links l WHERE l.bank_movement_id = m.id));
    IF blocked > 0 THEN
        RAISE EXCEPTION 'migration 0039: % duplicated bank movement(s) are matched or linked to an invoice; resolve them by hand before migrating', blocked;
    END IF;
END $$;

-- Keep the counters of the affected imports truthful: a deleted row was
-- counted as inserted and is now a duplicate of an earlier import's row.
UPDATE statement_imports si
SET rows_inserted = si.rows_inserted - d.removed,
    rows_duplicated = si.rows_duplicated + d.removed
FROM (
    SELECT import_id, count(*)::int AS removed
    FROM bank_movement_dedup
    WHERE is_duplicate
    GROUP BY import_id
) d
WHERE si.id = d.import_id;

DELETE FROM bank_movements m
USING bank_movement_dedup d
WHERE d.id = m.id AND d.is_duplicate;

-- Two steps: an old fingerprint (balance 0 or 1 in place of the occurrence)
-- can equal another row's new one, which the UNIQUE constraint would reject
-- mid-statement.
UPDATE bank_movements SET fingerprint = 'migrating-' || id::text;

UPDATE bank_movements m
SET fingerprint = encode(sha256(convert_to(
        to_char(m.booked_on, 'YYYY-MM-DD') || '|' || m.reference || '|' || m.amount_cents::text
            || '|' || d.occurrence::text,
        'UTF8')), 'hex')
FROM bank_movement_dedup d
WHERE d.id = m.id;

COMMENT ON COLUMN bank_movements.fingerprint IS 'sha256 of booked_on|reference|amount_cents|occurrence (0-based position among the identical rows of its import); makes overlapping imports idempotent.';
