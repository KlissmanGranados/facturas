-- Server backups: one row of global settings and the history/queue of
-- backups. A scheduled run inserts its row already running; a manual one is
-- queued as pending. Both hold a lease, so a crashed worker's backup can be
-- failed by the next one.
CREATE TABLE backup_settings (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    frequency TEXT NOT NULL DEFAULT 'daily',
    weekday TEXT,
    day_of_month INTEGER,
    run_time TEXT NOT NULL DEFAULT '02:00',
    timezone TEXT NOT NULL DEFAULT 'America/Caracas',
    retention INTEGER NOT NULL DEFAULT 7,
    next_run_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT backup_settings_single_row CHECK (id),
    CONSTRAINT backup_settings_frequency_check
        CHECK (frequency IN ('daily', 'weekly', 'monthly')),
    CONSTRAINT backup_settings_weekday_check
        CHECK (weekday IS NULL OR weekday IN
            ('monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday')),
    CONSTRAINT backup_settings_day_of_month_check
        CHECK (day_of_month IS NULL OR day_of_month BETWEEN 1 AND 28),
    CONSTRAINT backup_settings_retention_check CHECK (retention BETWEEN 1 AND 365)
);

INSERT INTO backup_settings (id) VALUES (TRUE);

CREATE TABLE backups (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    file_name TEXT,
    size_bytes BIGINT,
    sha256 TEXT,
    error TEXT,
    created_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    lease_until TIMESTAMPTZ,
    CONSTRAINT backups_kind_check CHECK (kind IN ('manual', 'scheduled')),
    CONSTRAINT backups_status_check
        CHECK (status IN ('pending', 'running', 'succeeded', 'failed'))
);

-- At most one pending or running backup, so concurrent triggers (manual or
-- scheduled, from any instance) cannot both be queued.
CREATE UNIQUE INDEX backups_active_key
    ON backups ((TRUE))
    WHERE status IN ('pending', 'running');

CREATE INDEX backups_history_idx ON backups (created_at DESC, id DESC);

COMMENT ON COLUMN backup_settings.run_time IS 'Local wall-clock time of the scheduled run, HH:MM';
COMMENT ON COLUMN backup_settings.next_run_at IS 'NULL while scheduled backups are disabled';
