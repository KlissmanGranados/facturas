-- Claim held while an invoice email is being sent, so two concurrent sends
-- of the same invoice cannot both deliver it. NULL: no send in progress; a
-- claim that lapsed (the sender died) no longer blocks.
ALTER TABLE invoices
    ADD COLUMN email_sending_until TIMESTAMPTZ NULL;
