-- An account can have several outgoing-mail senders (the former single
-- `account_smtp` row generalised). Secrets stay sealed (AES-256-GCM), never
-- text. Exactly one sender per account is the default.
CREATE TABLE mail_senders (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    tls TEXT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    password_sealed BYTEA,
    from_email TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    auth_method TEXT NOT NULL DEFAULT 'password',
    oauth_refresh_sealed BYTEA,
    oauth_access_sealed BYTEA,
    oauth_access_expires_at TIMESTAMPTZ,
    oauth_email TEXT,
    oauth_status TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT mail_senders_port_check CHECK (port BETWEEN 1 AND 65535),
    CONSTRAINT mail_senders_tls_check CHECK (tls IN ('starttls', 'tls', 'none')),
    CONSTRAINT mail_senders_auth_method_check CHECK (auth_method IN ('password', 'microsoft')),
    CONSTRAINT mail_senders_oauth_status_check CHECK (
        oauth_status IS NULL OR oauth_status IN ('connected', 'reconnect_required')
    )
);

CREATE INDEX mail_senders_account_idx ON mail_senders (account_id);
-- At most one default per account.
CREATE UNIQUE INDEX mail_senders_one_default_idx ON mail_senders (account_id) WHERE is_default;

-- Every existing configuration becomes the account's default sender, bytes
-- and flags untouched (sealed password and tokens included), so nothing has
-- to be typed or reconnected again. `account_smtp` stays in place, unused.
INSERT INTO mail_senders (
    account_id, name, is_default, host, port, tls, username, password_sealed, from_email,
    from_name, enabled, auth_method, oauth_refresh_sealed, oauth_access_sealed,
    oauth_access_expires_at, oauth_email, oauth_status
)
SELECT account_id, 'Principal', TRUE, host, port, tls, username, password_sealed, from_email,
       from_name, enabled, auth_method, oauth_refresh_sealed, oauth_access_sealed,
       oauth_access_expires_at, oauth_email, oauth_status
FROM account_smtp
ORDER BY account_id;

-- Device code sessions are transient: pending ones are discarded and the new
-- ones belong to a sender.
DELETE FROM smtp_oauth_sessions;
ALTER TABLE smtp_oauth_sessions
    ADD COLUMN sender_id BIGINT NOT NULL REFERENCES mail_senders (id) ON DELETE CASCADE;
CREATE INDEX smtp_oauth_sessions_sender_idx ON smtp_oauth_sessions (sender_id);

-- Deleting a sender that a template uses is refused by the service; SET NULL
-- is only the safety net.
ALTER TABLE recurring_invoices
    ADD COLUMN sender_id BIGINT NULL REFERENCES mail_senders (id) ON DELETE SET NULL;
CREATE INDEX recurring_invoices_sender_idx ON recurring_invoices (sender_id) WHERE sender_id IS NOT NULL;

ALTER TABLE invoices
    ADD COLUMN emailed_sender_id BIGINT NULL REFERENCES mail_senders (id) ON DELETE SET NULL;
