-- Outlook.com / Hotmail personal mailboxes no longer accept passwords for SMTP:
-- they are connected with Microsoft OAuth2 (device code flow). The refresh and
-- access tokens are stored sealed (AES-256-GCM, the key that protects the 2FA
-- secrets), never as text. Existing rows keep authenticating with a password.
ALTER TABLE account_smtp
    ADD COLUMN auth_method TEXT NOT NULL DEFAULT 'password',
    ADD COLUMN oauth_refresh_sealed BYTEA,
    ADD COLUMN oauth_access_sealed BYTEA,
    ADD COLUMN oauth_access_expires_at TIMESTAMPTZ,
    ADD COLUMN oauth_email TEXT,
    ADD COLUMN oauth_status TEXT,
    ADD CONSTRAINT account_smtp_auth_method_check CHECK (auth_method IN ('password', 'microsoft')),
    ADD CONSTRAINT account_smtp_oauth_status_check CHECK (
        oauth_status IS NULL OR oauth_status IN ('connected', 'reconnect_required')
    );

-- A device code authorization in progress. The device code is a secret that
-- redeems the user's grant, so it is sealed like the tokens.
CREATE TABLE smtp_oauth_sessions (
    id TEXT PRIMARY KEY,
    account_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    user_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    device_code_sealed BYTEA NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    interval_seconds INTEGER NOT NULL,
    next_poll_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX smtp_oauth_sessions_account_idx ON smtp_oauth_sessions (account_id);
