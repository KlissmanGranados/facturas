-- Exchange-rate history: one row per fetched quote, global (not owned by a
-- user). The newest row of a pair is the suggested rate; older rows are kept
-- as history. A background job appends rows every few minutes.
CREATE TABLE exchange_rates (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    source TEXT NOT NULL,
    from_currency TEXT NOT NULL,
    to_currency TEXT NOT NULL,
    rate DOUBLE PRECISION NOT NULL,
    valid_on DATE,
    source_url TEXT NOT NULL,
    fetched_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT exchange_rates_source_check CHECK (source IN ('BCV', 'FRANKFURTER')),
    CONSTRAINT exchange_rates_rate_check CHECK (rate > 0)
);

COMMENT ON COLUMN exchange_rates.source IS 'Provider code: BCV or FRANKFURTER.';
COMMENT ON COLUMN exchange_rates.rate IS 'Units of to_currency per 1 from_currency.';
COMMENT ON COLUMN exchange_rates.valid_on IS 'Date the source says the rate is valid for, when it publishes one.';
COMMENT ON COLUMN exchange_rates.fetched_at IS 'When the backend fetched the rate.';

CREATE INDEX exchange_rates_pair_fetched_idx
    ON exchange_rates (from_currency, to_currency, fetched_at DESC);
