-- Optional subtrahend (sustraendo) of a withholding, always in VES. Stored as
-- DOUBLE PRECISION like every other money and rate column; NULL means none.
-- Only adds nullable columns; existing rows are untouched.
ALTER TABLE withholdings
    ADD COLUMN subtrahend DOUBLE PRECISION NULL
        CONSTRAINT withholdings_subtrahend_check CHECK (subtrahend >= 0);

ALTER TABLE invoice_withholdings
    ADD COLUMN subtrahend DOUBLE PRECISION NULL
        CONSTRAINT invoice_withholdings_subtrahend_check CHECK (subtrahend >= 0);
