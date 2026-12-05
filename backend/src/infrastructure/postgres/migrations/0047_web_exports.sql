-- Extend the durable export queue to user-facing web CSV and PDF outputs.
-- Existing jobs retain the ZIP default; movement selections use movement_ids and filters store criteria.
ALTER TABLE invoice_exports
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'invoice_zip',
    ADD COLUMN movement_ids BIGINT[] NOT NULL DEFAULT '{}',
    ADD COLUMN movement_filter TEXT,
    ADD COLUMN record_count BIGINT NOT NULL DEFAULT 0;

UPDATE invoice_exports SET record_count = cardinality(invoice_ids);

ALTER TABLE invoice_exports
    DROP CONSTRAINT invoice_exports_invoice_ids_check,
    ADD CONSTRAINT invoice_exports_kind_check
        CHECK (kind IN ('invoice_zip', 'invoice_csv', 'invoice_pdf', 'movement_csv')),
    ADD CONSTRAINT invoice_exports_record_count_check CHECK (record_count >= 0),
    ADD CONSTRAINT invoice_exports_selection_check
        CHECK (
            (
                kind = 'movement_csv'
                AND cardinality(invoice_ids) = 0
                AND (
                    (cardinality(movement_ids) > 0 AND movement_filter IS NULL)
                    OR (cardinality(movement_ids) = 0 AND movement_filter IS NOT NULL)
                )
            )
            OR (
                kind IN ('invoice_zip', 'invoice_csv', 'invoice_pdf')
                AND cardinality(invoice_ids) > 0
                AND cardinality(movement_ids) = 0
                AND movement_filter IS NULL
            )
        );

COMMENT ON COLUMN invoice_exports.kind IS 'Output format for the queued export job.';
COMMENT ON COLUMN invoice_exports.movement_ids IS 'Bank movements selected for a web CSV export.';
COMMENT ON COLUMN invoice_exports.movement_filter IS 'Validated movement filter for worker-paged CSV exports.';
COMMENT ON COLUMN invoice_exports.record_count IS 'Number of records written to the completed export.';