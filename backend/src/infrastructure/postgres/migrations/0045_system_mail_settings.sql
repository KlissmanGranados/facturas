-- The server's own outgoing mail (verification and 2FA codes, notices and
-- the invoice fallback), configured by an administrator instead of SMTP_*
-- environment variables. One row at most; the password stays sealed
-- (AES-256-GCM), never text. It is seeded once from the environment at
-- startup when the table is empty.
CREATE TABLE system_mail_settings (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    tls TEXT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    password_sealed BYTEA,
    from_email TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    updated_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT system_mail_settings_single_row CHECK (id),
    CONSTRAINT system_mail_settings_port_check CHECK (port BETWEEN 1 AND 65535),
    CONSTRAINT system_mail_settings_tls_check CHECK (tls IN ('starttls', 'tls', 'none'))
);
