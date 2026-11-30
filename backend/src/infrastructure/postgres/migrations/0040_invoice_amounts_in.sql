-- A note can fix its item prices in the base currency (rate_currency_code):
-- `base_unit_price` holds the price as written and `unit_price` the converted
-- one (round(base_unit_price * exchange_rate, 2)), recomputed on every edit.
-- Rows that existed before stay 'invoice' with no base price.
ALTER TABLE invoices
    ADD COLUMN amounts_in TEXT NOT NULL DEFAULT 'invoice'
        CHECK (amounts_in IN ('invoice', 'base'));

ALTER TABLE invoice_items
    ADD COLUMN base_unit_price DOUBLE PRECISION NULL;
