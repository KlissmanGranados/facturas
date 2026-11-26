-- Extra recipients of the invoice emails a template generates. Plain TEXT[]
-- (sqlx binds Vec<String> to it natively; the template JSONB document stays
-- the invoice content). Never NULL: no recipients is the empty array.
ALTER TABLE recurring_invoices
    ADD COLUMN cc TEXT[] NOT NULL DEFAULT '{}',
    ADD COLUMN bcc TEXT[] NOT NULL DEFAULT '{}';
