-- Which rounding rule computes the amounts of an invoice (domain/money.rs).
-- No amount is stored: every subtotal, tax, withholding, total and converted
-- figure is recomputed from the lines on each read, so the rule has to be
-- remembered per invoice.
--   1  the original rule, (value * 100).round() / 100 on the binary double
--   2  the same with an exact decimal half cent rounded away from zero
-- Every invoice that exists now is 1 and keeps showing exactly what it shows
-- today. The application stores 2 on every create and every edit.
--
-- Safe on a live table: PostgreSQL 11+ adds a column with a constant default
-- without rewriting the table (the default is kept in the catalog and read for
-- the existing rows), so this takes the table lock only for an instant and
-- writes a single catalog row; it runs in one transaction with no backfill.
--
-- Rows written by the previous release during a deploy omit the column and get
-- the default 1, which is the rounding that release computes with.
ALTER TABLE invoices
    ADD COLUMN amounts_version SMALLINT NOT NULL DEFAULT 1;

-- Only 1 and 2 exist: a stored value the code does not know would make that
-- invoice unreadable. NOT VALID adds the check without scanning the table
-- (a plain CHECK would read every row while holding an exclusive lock); every
-- existing row is 1 by construction, so there is nothing to validate, and new
-- and updated rows are checked. A version 3 needs a migration that widens it.
ALTER TABLE invoices
    ADD CONSTRAINT invoices_amounts_version_check CHECK (amounts_version IN (1, 2)) NOT VALID;
