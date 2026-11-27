-- Banco de Venezuela syncs through bank-sync: its last-movements table
-- arrives as the BDV_ONLINE statement format from the 'bdv' provider.
ALTER TABLE statement_imports DROP CONSTRAINT statement_imports_format_check;
ALTER TABLE statement_imports
    ADD CONSTRAINT statement_imports_format_check
        CHECK (format IS NULL OR format IN ('BANESCO_TXT', 'BDV_PDF', 'BDV_ONLINE'));

ALTER TABLE bank_sync_configs DROP CONSTRAINT bank_sync_configs_provider_check;
ALTER TABLE bank_sync_configs
    ADD CONSTRAINT bank_sync_configs_provider_check CHECK (provider IN ('banesco', 'bdv'));
