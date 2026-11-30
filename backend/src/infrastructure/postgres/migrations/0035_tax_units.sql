-- The Unidad Tributaria (U.T.) in bolivares, with history. Global (not per
-- owner) and append-only: SENIAT publishes no API, so an admin enters each
-- new value by hand. `valid_from` is unique: the value in force on a date is
-- the row with the greatest `valid_from` not after it.
CREATE TABLE tax_units (
    id BIGSERIAL PRIMARY KEY,
    valid_from DATE NOT NULL,
    value DOUBLE PRECISION NOT NULL,
    gazette_ref TEXT,
    source TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT tax_units_valid_from_key UNIQUE (valid_from),
    CONSTRAINT tax_units_value_check CHECK (value > 0),
    CONSTRAINT tax_units_gazette_ref_check CHECK (gazette_ref IS NULL OR char_length(gazette_ref) <= 200)
);

-- The 2023 start date is approximate: an admin can correct it by deleting the
-- row and entering it again with the exact date.
INSERT INTO tax_units (valid_from, value, gazette_ref, source) VALUES
    ('2023-01-01', 9, 'Providencia SNAT/2023 (Bs 9)', 'seed'),
    ('2025-06-02', 43, 'Gaceta Oficial 43.140, Providencia SNAT/2025/000048', 'seed');
