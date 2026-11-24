-- Exchange rates were stored as rate-currency units per 1 invoice-currency unit
-- (1 VES = 0.0274 USD). From now on they are invoice-currency units per 1
-- rate-currency unit (1 USD = 36.50 VES). Inverting every stored rate keeps
-- each converted total unchanged; rate 1 (same currency) stays 1.
UPDATE invoices SET exchange_rate = 1.0 / exchange_rate;

COMMENT ON COLUMN invoices.exchange_rate IS
    'Units of the invoice currency per 1 unit of the rate currency (1 USD = 36.50 VES).';
