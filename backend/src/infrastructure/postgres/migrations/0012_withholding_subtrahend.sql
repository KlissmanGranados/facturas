-- Optional subtrahend (sustraendo) of a withholding with its own currency
-- (code and symbol, both required when a subtrahend is present). Stored as
-- DOUBLE PRECISION like every other money and rate column; NULL means none.
-- Only adds nullable columns; existing rows are untouched.
ALTER TABLE withholdings
    ADD COLUMN subtrahend DOUBLE PRECISION NULL
        CONSTRAINT withholdings_subtrahend_check CHECK (subtrahend >= 0),
    ADD COLUMN subtrahend_currency_code TEXT NULL,
    ADD COLUMN subtrahend_currency_symbol TEXT NULL,
    ADD CONSTRAINT withholdings_subtrahend_currency_check CHECK (
        subtrahend IS NULL
        OR (subtrahend_currency_code IS NOT NULL AND subtrahend_currency_symbol IS NOT NULL)
    );

ALTER TABLE invoice_withholdings
    ADD COLUMN subtrahend DOUBLE PRECISION NULL
        CONSTRAINT invoice_withholdings_subtrahend_check CHECK (subtrahend >= 0),
    ADD COLUMN subtrahend_currency_code TEXT NULL,
    ADD COLUMN subtrahend_currency_symbol TEXT NULL,
    ADD CONSTRAINT invoice_withholdings_subtrahend_currency_check CHECK (
        subtrahend IS NULL
        OR (subtrahend_currency_code IS NOT NULL AND subtrahend_currency_symbol IS NOT NULL)
    );
