-- Bank-movement sync automation: one row of global admin settings, the
-- cycles an admin or the scheduler starts, the per-bank-account provider
-- configuration (credentials sealed), one run per (cycle, configuration)
-- and the append-only history of every attempt of every run.
CREATE TABLE bank_sync_settings (
    id SMALLINT PRIMARY KEY DEFAULT 1,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    frequency TEXT NOT NULL DEFAULT 'daily',
    weekday TEXT,
    day_of_month INTEGER,
    run_time TEXT NOT NULL DEFAULT '06:00',
    timezone TEXT NOT NULL DEFAULT 'America/Caracas',
    lookback_days INTEGER NOT NULL DEFAULT 3,
    max_retries INTEGER NOT NULL DEFAULT 2,
    retry_delay_minutes INTEGER NOT NULL DEFAULT 15,
    suspend_after_failures INTEGER NOT NULL DEFAULT 3,
    next_run_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT bank_sync_settings_single_row CHECK (id = 1),
    CONSTRAINT bank_sync_settings_frequency_check
        CHECK (frequency IN ('daily', 'weekly', 'monthly')),
    CONSTRAINT bank_sync_settings_weekday_check
        CHECK (weekday IS NULL OR weekday IN
            ('monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday')),
    CONSTRAINT bank_sync_settings_day_of_month_check
        CHECK (day_of_month IS NULL OR day_of_month BETWEEN 1 AND 28),
    CONSTRAINT bank_sync_settings_lookback_check CHECK (lookback_days BETWEEN 1 AND 31),
    CONSTRAINT bank_sync_settings_retries_check CHECK (max_retries BETWEEN 0 AND 5),
    CONSTRAINT bank_sync_settings_retry_delay_check
        CHECK (retry_delay_minutes BETWEEN 1 AND 1440),
    CONSTRAINT bank_sync_settings_suspend_check
        CHECK (suspend_after_failures BETWEEN 0 AND 20)
);

INSERT INTO bank_sync_settings (id) VALUES (1);

COMMENT ON COLUMN bank_sync_settings.run_time IS 'Local wall-clock time of the scheduled cycle, HH:MM';
COMMENT ON COLUMN bank_sync_settings.next_run_at IS 'NULL while scheduled cycles are disabled';
COMMENT ON COLUMN bank_sync_settings.suspend_after_failures IS '0 = never suspend an account after consecutive failed runs';

CREATE TABLE bank_sync_cycles (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    trigger TEXT NOT NULL,
    triggered_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    runs_total INTEGER NOT NULL DEFAULT 0,
    runs_succeeded INTEGER NOT NULL DEFAULT 0,
    runs_failed INTEGER NOT NULL DEFAULT 0,
    CONSTRAINT bank_sync_cycles_trigger_check CHECK (trigger IN ('scheduled', 'manual')),
    CONSTRAINT bank_sync_cycles_status_check
        CHECK (status IN ('queued', 'running', 'completed'))
);

-- At most one queued or running cycle, so concurrent manual triggers and the
-- scheduler cannot both start one.
CREATE UNIQUE INDEX bank_sync_cycles_active_key
    ON bank_sync_cycles ((TRUE))
    WHERE status IN ('queued', 'running');

CREATE INDEX bank_sync_cycles_history_idx ON bank_sync_cycles (created_at DESC, id DESC);

CREATE TABLE bank_sync_configs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bank_account_id BIGINT NOT NULL,
    provider TEXT NOT NULL,
    credentials_sealed BYTEA NOT NULL,
    account_suffix TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    disabled_reason TEXT,
    disabled_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT bank_sync_configs_account_key UNIQUE (bank_account_id),
    CONSTRAINT bank_sync_configs_account_fkey FOREIGN KEY (bank_account_id, owner_id)
        REFERENCES bank_accounts (id, owner_id) ON DELETE CASCADE,
    CONSTRAINT bank_sync_configs_provider_check CHECK (provider IN ('banesco')),
    CONSTRAINT bank_sync_configs_failures_check CHECK (consecutive_failures >= 0),
    CONSTRAINT bank_sync_configs_reason_check
        CHECK (disabled_reason IS NULL OR disabled_reason IN ('login_rejected', 'suspended_after_failures'))
);

COMMENT ON COLUMN bank_sync_configs.credentials_sealed IS 'JSON credentials sealed with the server SecretSealer; never returned by the API.';
COMMENT ON COLUMN bank_sync_configs.account_suffix IS 'Trailing digits of the bank account number used to pick the account at the bank.';
COMMENT ON COLUMN bank_sync_configs.disabled_reason IS 'Why the automation was switched off automatically; NULL when enabled or switched off by the client.';

CREATE INDEX bank_sync_configs_owner_idx ON bank_sync_configs (owner_id);

CREATE TABLE bank_sync_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    cycle_id BIGINT NOT NULL REFERENCES bank_sync_cycles (id) ON DELETE CASCADE,
    config_id BIGINT NOT NULL,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bank_account_id BIGINT NOT NULL,
    attempt INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'queued',
    attempt_started_at TIMESTAMPTZ,
    next_attempt_at TIMESTAMPTZ,
    period_from DATE,
    period_to DATE,
    rows_total INTEGER NOT NULL DEFAULT 0,
    rows_inserted INTEGER NOT NULL DEFAULT 0,
    rows_duplicated INTEGER NOT NULL DEFAULT 0,
    statement_import_id BIGINT,
    error_code TEXT,
    error_detail TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    CONSTRAINT bank_sync_runs_cycle_config_key UNIQUE (cycle_id, config_id),
    CONSTRAINT bank_sync_runs_config_fkey FOREIGN KEY (config_id)
        REFERENCES bank_sync_configs (id) ON DELETE RESTRICT,
    CONSTRAINT bank_sync_runs_account_fkey FOREIGN KEY (bank_account_id, owner_id)
        REFERENCES bank_accounts (id, owner_id) ON DELETE RESTRICT,
    CONSTRAINT bank_sync_runs_import_fkey FOREIGN KEY (statement_import_id, owner_id)
        REFERENCES statement_imports (id, owner_id),
    CONSTRAINT bank_sync_runs_attempt_check CHECK (attempt >= 1),
    CONSTRAINT bank_sync_runs_status_check
        CHECK (status IN ('queued', 'running', 'retry_scheduled', 'succeeded', 'failed'))
);

CREATE INDEX bank_sync_runs_account_idx ON bank_sync_runs (bank_account_id, created_at DESC, id);
CREATE INDEX bank_sync_runs_owner_idx ON bank_sync_runs (owner_id);
CREATE INDEX bank_sync_runs_retry_idx ON bank_sync_runs (next_attempt_at) WHERE status = 'retry_scheduled';
CREATE INDEX bank_sync_runs_running_idx ON bank_sync_runs (attempt_started_at) WHERE status = 'running';

COMMENT ON COLUMN bank_sync_runs.attempt IS 'Current attempt, 1-based; the backend applies a result only for (id, attempt) while running.';
COMMENT ON COLUMN bank_sync_runs.error_code IS 'Provider failure code (e.g. LOGIN_REJECTED) of the latest failed attempt.';

CREATE TABLE bank_sync_run_attempts (
    run_id UUID NOT NULL REFERENCES bank_sync_runs (id) ON DELETE CASCADE,
    attempt INTEGER NOT NULL,
    status TEXT NOT NULL,
    error_code TEXT,
    error_detail TEXT,
    started_at TIMESTAMPTZ NOT NULL,
    finished_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (run_id, attempt),
    CONSTRAINT bank_sync_run_attempts_status_check CHECK (status IN ('succeeded', 'failed'))
);
