-- System administration: a pure admin (role = 'admin') only manages the
-- system; a normal user may additionally be granted administration rights.
ALTER TABLE users
    ADD COLUMN admin_granted BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN disabled_at TIMESTAMPTZ NULL,
    ADD COLUMN must_change_password BOOLEAN NOT NULL DEFAULT false;

-- Existing admins keep their login and data as normal users with admin rights.
UPDATE users SET role = 'user', admin_granted = true WHERE role = 'admin';
