-- USDT support. Currency codes are stored as TEXT everywhere (invoices,
-- settings, bank accounts, withholding subtrahend currency, exchange_rates)
-- with no length constraint, so a 4-letter code needs no column change. The
-- only constraint to widen is the exchange_rates source list, which gains
-- Binance P2P (the USDT/VES source).
ALTER TABLE exchange_rates DROP CONSTRAINT exchange_rates_source_check;
ALTER TABLE exchange_rates
    ADD CONSTRAINT exchange_rates_source_check
    CHECK (source IN ('BCV', 'FRANKFURTER', 'BINANCE_P2P'));

COMMENT ON COLUMN exchange_rates.source IS 'Provider code: BCV, FRANKFURTER or BINANCE_P2P.';

-- Snapshot of where an invoice's exchange rate came from, when the client
-- says so; NULL for a rate typed by hand or a same-currency note.
ALTER TABLE invoices
    ADD COLUMN exchange_rate_source TEXT NULL,
    ADD CONSTRAINT invoices_exchange_rate_source_check
        CHECK (exchange_rate_source IS NULL
               OR exchange_rate_source IN ('bcv', 'frankfurter', 'binance_p2p'));

COMMENT ON COLUMN invoices.exchange_rate_source IS
    'Rate source code (bcv, frankfurter, binance_p2p) the exchange rate was suggested from; NULL when entered by hand.';
