CREATE TABLE users (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username TEXT NOT NULL,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT users_username_key UNIQUE (username),
    CONSTRAINT users_role_check CHECK (role IN ('admin', 'user'))
);

CREATE TABLE account_grants (
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    reader_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT account_grants_pair_key UNIQUE (owner_id, reader_id),
    CONSTRAINT account_grants_not_self_check CHECK (owner_id <> reader_id)
);

CREATE INDEX account_grants_reader_idx ON account_grants (reader_id);

CREATE TABLE settings (
    owner_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    currency_code TEXT NOT NULL,
    currency_symbol TEXT NOT NULL,
    theme TEXT NOT NULL,
    locale TEXT NOT NULL,
    issuer_name TEXT NOT NULL DEFAULT '',
    issuer_document TEXT NOT NULL DEFAULT '',
    issuer_address TEXT NOT NULL DEFAULT '',
    issuer_phone TEXT NOT NULL DEFAULT '',
    issuer_email TEXT NOT NULL DEFAULT '',
    CONSTRAINT settings_theme_check CHECK (theme IN ('dark', 'light')),
    CONSTRAINT settings_locale_check CHECK (locale IN ('es', 'en'))
);

CREATE TABLE clients (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    document_type TEXT NOT NULL,
    document_number TEXT NOT NULL,
    email TEXT NOT NULL DEFAULT '',
    phone TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    city TEXT NOT NULL DEFAULT '',
    CONSTRAINT clients_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT clients_document_key UNIQUE (owner_id, document_type, document_number)
);

CREATE TABLE taxes (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    rate DOUBLE PRECISION NOT NULL,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    CONSTRAINT taxes_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT taxes_rate_check CHECK (rate >= 0 AND rate <= 100)
);

CREATE UNIQUE INDEX taxes_name_key ON taxes (owner_id, lower(name));

CREATE TABLE invoices (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_number TEXT NOT NULL,
    date DATE NOT NULL,
    client_id BIGINT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    currency_code TEXT NOT NULL,
    currency_symbol TEXT NOT NULL,
    exchange_rate DOUBLE PRECISION NOT NULL,
    rate_currency_code TEXT NOT NULL,
    rate_currency_symbol TEXT NOT NULL,
    CONSTRAINT invoices_id_owner_key UNIQUE (id, owner_id),
    CONSTRAINT invoices_number_key UNIQUE (owner_id, invoice_number),
    CONSTRAINT invoices_client_fkey FOREIGN KEY (client_id, owner_id)
        REFERENCES clients (id, owner_id) ON DELETE RESTRICT,
    CONSTRAINT invoices_exchange_rate_check CHECK (exchange_rate > 0)
);

CREATE INDEX invoices_owner_date_idx ON invoices (owner_id, date DESC, id DESC);
CREATE INDEX invoices_client_idx ON invoices (client_id);

CREATE TABLE invoice_items (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_id BIGINT NOT NULL,
    description TEXT NOT NULL,
    quantity DOUBLE PRECISION NOT NULL,
    unit_price DOUBLE PRECISION NOT NULL,
    CONSTRAINT invoice_items_invoice_fkey FOREIGN KEY (invoice_id, owner_id)
        REFERENCES invoices (id, owner_id) ON DELETE CASCADE
);

CREATE INDEX invoice_items_invoice_idx ON invoice_items (invoice_id);

CREATE TABLE invoice_taxes (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_id BIGINT NOT NULL,
    tax_id BIGINT,
    name TEXT NOT NULL,
    rate DOUBLE PRECISION NOT NULL,
    CONSTRAINT invoice_taxes_invoice_fkey FOREIGN KEY (invoice_id, owner_id)
        REFERENCES invoices (id, owner_id) ON DELETE CASCADE,
    CONSTRAINT invoice_taxes_tax_fkey FOREIGN KEY (tax_id, owner_id)
        REFERENCES taxes (id, owner_id) ON DELETE SET NULL (tax_id)
);

CREATE INDEX invoice_taxes_invoice_idx ON invoice_taxes (invoice_id);
CREATE INDEX invoice_taxes_tax_idx ON invoice_taxes (tax_id);

CREATE TABLE invoice_attachments (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_id BIGINT NOT NULL,
    file_name TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL,
    stored_name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT invoice_attachments_stored_name_key UNIQUE (stored_name),
    CONSTRAINT invoice_attachments_invoice_fkey FOREIGN KEY (invoice_id, owner_id)
        REFERENCES invoices (id, owner_id) ON DELETE CASCADE
);

CREATE INDEX invoice_attachments_invoice_idx ON invoice_attachments (invoice_id);
