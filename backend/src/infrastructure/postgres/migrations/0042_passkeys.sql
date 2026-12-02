-- WebAuthn passkeys of an account and the short-lived challenge state of the
-- ceremonies that create or use them.
CREATE TABLE user_passkeys (
    id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id      BIGINT      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id BYTEA     NOT NULL,
    -- The serialized webauthn-rs credential (public key, counter, flags).
    passkey      JSONB       NOT NULL,
    name         TEXT        NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ,
    CONSTRAINT user_passkeys_credential_key UNIQUE (credential_id)
);

CREATE INDEX user_passkeys_user_idx ON user_passkeys (user_id);

-- One row per started ceremony; consumed (deleted) on first use. `user_id` is
-- null for the usernameless sign-in, where the account is not known yet.
CREATE TABLE webauthn_challenges (
    id         UUID PRIMARY KEY,
    user_id    BIGINT      REFERENCES users (id) ON DELETE CASCADE,
    kind       TEXT        NOT NULL,
    state      JSONB       NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT webauthn_challenges_kind_check CHECK (kind IN ('registration', 'authentication'))
);

CREATE INDEX webauthn_challenges_expires_idx ON webauthn_challenges (expires_at);
