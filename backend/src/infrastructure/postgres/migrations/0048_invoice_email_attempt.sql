-- When the last attempt to email an invoice started. Set by the statement
-- that claims the send; cleared by the statement that stores a definite
-- outcome (sent, or refused by the mail server) and by the release of an
-- attempt that never reached the server. Left set when the message may have
-- left without its outcome being stored (the process died, the store was
-- unreachable, the delivery timed out): an invoice with `emailed_at` NULL,
-- this column set and no live `email_sending_until` is "unconfirmed" and
-- is not sent again without the user's confirmation.
--
-- Additive: one nullable column, no default, no backfill, no index (no query
-- filters on it; every read is by invoice id). Existing rows read NULL, which
-- means "no unconfirmed attempt". Code that predates this column never reads
-- or writes it.
ALTER TABLE invoices
    ADD COLUMN email_attempt_started_at TIMESTAMPTZ NULL;
