-- An account can keep several email templates (subject and body with
-- {{variables}}). Exactly one per account is the default, used when neither
-- the send nor the recurring template picks one.
CREATE TABLE mail_templates (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    subject TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX mail_templates_account_idx ON mail_templates (account_id);
-- At most one default per account.
CREATE UNIQUE INDEX mail_templates_one_default_idx ON mail_templates (account_id) WHERE is_default;

-- Deleting a template that a recurring template uses is refused by the
-- service; SET NULL is only the safety net.
ALTER TABLE recurring_invoices
    ADD COLUMN mail_template_id BIGINT NULL REFERENCES mail_templates (id) ON DELETE SET NULL;
CREATE INDEX recurring_invoices_mail_template_idx ON recurring_invoices (mail_template_id)
    WHERE mail_template_id IS NOT NULL;

-- The template an invoice was emailed with (NULL: the built-in generic text).
ALTER TABLE invoices
    ADD COLUMN emailed_template_id BIGINT NULL REFERENCES mail_templates (id) ON DELETE SET NULL;
