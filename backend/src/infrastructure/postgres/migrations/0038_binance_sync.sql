-- Binance account sync: a Binance account is a pseudo bank (code 9901) whose
-- USDT movements are read through its read-only API by the 'binance'
-- provider and imported as the BINANCE_API statement format.
ALTER TABLE statement_imports DROP CONSTRAINT statement_imports_format_check;
ALTER TABLE statement_imports
    ADD CONSTRAINT statement_imports_format_check
        CHECK (format IS NULL OR format IN ('BANESCO_TXT', 'BDV_PDF', 'BDV_ONLINE', 'BINANCE_API'));

ALTER TABLE bank_sync_configs DROP CONSTRAINT bank_sync_configs_provider_check;
ALTER TABLE bank_sync_configs
    ADD CONSTRAINT bank_sync_configs_provider_check
        CHECK (provider IN ('banesco', 'bdv', 'binance'));
