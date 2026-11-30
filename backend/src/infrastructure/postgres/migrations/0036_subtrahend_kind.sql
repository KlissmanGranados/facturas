-- How a withholding's subtrahend is obtained: none, a fixed amount, or the
-- U.T. (tax unit) times the rate times a factor (the ISLR formula, factor
-- 83.3334 by default). A catalog row keeps the kind and the factor; a document
-- line snapshots them together with the U.T. it was computed with, while
-- `subtrahend` keeps the resulting bolivar amount, so amounts and conversion
-- work unchanged.
ALTER TABLE withholdings
    ADD COLUMN subtrahend_kind TEXT NOT NULL DEFAULT 'none',
    ADD COLUMN subtrahend_factor DOUBLE PRECISION;

-- A stored subtrahend was a fixed one; anything else has none.
UPDATE withholdings SET subtrahend_kind = 'fixed' WHERE subtrahend IS NOT NULL;

ALTER TABLE withholdings
    ADD CONSTRAINT withholdings_subtrahend_kind_check
        CHECK (subtrahend_kind IN ('none', 'fixed', 'tax_unit_factor')),
    ADD CONSTRAINT withholdings_subtrahend_factor_check
        CHECK ((subtrahend_kind = 'tax_unit_factor') = (subtrahend_factor IS NOT NULL)
            AND (subtrahend_factor IS NULL OR subtrahend_factor > 0));

ALTER TABLE invoice_withholdings
    ADD COLUMN subtrahend_kind TEXT NOT NULL DEFAULT 'none',
    ADD COLUMN subtrahend_factor DOUBLE PRECISION,
    ADD COLUMN tax_unit_value DOUBLE PRECISION;

UPDATE invoice_withholdings SET subtrahend_kind = 'fixed' WHERE subtrahend IS NOT NULL;

ALTER TABLE invoice_withholdings
    ADD CONSTRAINT invoice_withholdings_subtrahend_kind_check
        CHECK (subtrahend_kind IN ('none', 'fixed', 'tax_unit_factor')),
    ADD CONSTRAINT invoice_withholdings_subtrahend_factor_check
        CHECK ((subtrahend_kind = 'tax_unit_factor') = (subtrahend_factor IS NOT NULL)
            AND (subtrahend_factor IS NULL OR subtrahend_factor > 0)),
    -- A template-saved line may have no U.T. yet, but a stored document line
    -- always carries the one it was computed with.
    ADD CONSTRAINT invoice_withholdings_tax_unit_check
        CHECK ((subtrahend_kind = 'tax_unit_factor') = (tax_unit_value IS NOT NULL)
            AND (tax_unit_value IS NULL OR tax_unit_value > 0));
