-- One outgoing-mail (SMTP) configuration per account. The password is stored
-- sealed (AES-256-GCM, the key that protects the 2FA secrets), never as text.
CREATE TABLE account_smtp (
    account_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    tls TEXT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    password_sealed BYTEA,
    from_email TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    CONSTRAINT account_smtp_port_check CHECK (port BETWEEN 1 AND 65535),
    CONSTRAINT account_smtp_tls_check CHECK (tls IN ('starttls', 'tls', 'none'))
);
