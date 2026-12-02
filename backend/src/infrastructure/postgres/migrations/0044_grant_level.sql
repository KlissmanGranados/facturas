-- A grant is either read-only or full (everything the owner can do).
-- Existing grants stay read-only.
ALTER TABLE account_grants
    ADD COLUMN level TEXT NOT NULL DEFAULT 'read'
    CONSTRAINT account_grants_level_check CHECK (level IN ('read', 'full'));
