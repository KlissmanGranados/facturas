-- Where the client's invoices are emailed; separate from the contact `email`.
-- Empty means "not set". Existing rows keep their data and get the empty default.
ALTER TABLE clients ADD COLUMN billing_email TEXT NOT NULL DEFAULT '';
