-- Whether a note's email carries its PDF besides the attachments marked
-- `send_by_email`. Existing notes and templates keep sending it.
ALTER TABLE invoices
    ADD COLUMN attach_pdf BOOLEAN NOT NULL DEFAULT true;

ALTER TABLE recurring_invoices
    ADD COLUMN attach_pdf BOOLEAN NOT NULL DEFAULT true;
