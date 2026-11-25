# Server backups

An admin can schedule backups, trigger one on demand, and list, download and delete them from the **Backups** view (web and desktop) or the API (`docs/api/backups/`). Backups are stored only on the server, in `BACKUPS_DIR`. Restoring is done from the command line (see below); there is no restore endpoint or button.

## What a backup contains

Each backup is one gzip-compressed tar file named `backup-<UTC timestamp>-<id>.tar.gz`:

| Entry | Content |
| --- | --- |
| `database.dump` | `pg_dump -Fc --no-owner --no-acl` of the whole database (custom format, restored with `pg_restore`). |
| `attachments/...` | Every file of `ATTACHMENTS_DIR`, keeping its relative path. Symlinks are skipped. |
| `manifest.json` | `format_version` (1), `schema_version` (newest migration the dump was taken with), `created_at`, and `entries`: `path`, `size` and `sha256` of every other entry. It is the last entry of the archive. |

Exports (`EXPORTS_DIR`) are not included: they are temporary and can be generated again.

The archive is written to `BACKUPS_DIR/.backup-<id>.tmp` and renamed to its final name only when complete, so a file with a final name is always whole. The size and sha256 of the archive are stored with the backup and shown in the history.

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `BACKUPS_DIR` | `./storage/backups` (`/data/backups` in Docker) | Directory where backups are stored. Created at startup. Mount a volume on it. |
| `BACKUP_TIMEOUT_MINUTES` | `120` | Longest one backup may run. After it, `pg_dump` is killed, the backup is marked failed (`backup timed out after N minutes`) and its temporary files are removed, so a hung dump cannot block later backups. Must be a positive integer. |
| `PG_DUMP_PATH` | `pg_dump` (`/usr/lib/postgresql/17/bin/pg_dump` in Docker) | The `pg_dump` binary. A bare name is looked up on the `PATH`. Its major version must be at least the server's: `pg_dump` refuses a newer server. |

The database connection is read from `DATABASE_URL` and handed to `pg_dump` through `PGHOST`, `PGPORT`, `PGUSER`, `PGPASSWORD`, `PGDATABASE` and `PGSSLMODE`, so the password never appears on a command line or in logs.

The Docker image installs `postgresql-client-17` from the PostgreSQL (PGDG) repository, because Debian bookworm only ships version 15. `docker-compose.yml` mounts a named volume `backups` on `/data/backups`. When running without Docker, install a matching `postgresql-client` and set `PG_DUMP_PATH` if it is not on the `PATH`.

## Scheduling

The schedule is global and is edited by an admin:

- **Enabled** (default off). While off, nothing runs on a schedule and nothing is rotated. Existing backups are untouched and a running backup finishes normally. Manual backups work whether scheduling is on or off.
- **Frequency**: `daily`; `weekly` on a weekday (`monday`..`sunday`); `monthly` on a day 1..28 (so every month has it).
- **Time**: local `HH:MM` in an IANA **time zone** (default `America/Caracas`). A time that does not exist on a daylight-saving day runs at the next valid instant.
- **Retention**: how many scheduled backups to keep, 1..365 (default 7).

The next run (`next_run_at`) is stored in the database. The backend checks at least every minute and starts a backup when it is due; afterwards the next run is computed from the current time. If the server was down across several slots, it runs **one** catch-up backup, not one per missed slot. Enabling scheduling, or changing when it runs while enabled, computes the next run from now (times before that are not caught up).

Only one backup is pending or running at any time, across all backend instances (a PostgreSQL lease, like the export queue). A running backup renews its lease while it works; if the process dies, another instance fails the stale backup after the lease (one hour without renewal) expires and removes its temporary file.

## Rotation

After a **successful scheduled** backup, only the `retention` newest successful scheduled backups are kept. Older scheduled backups (file and history row) are deleted, as are failed scheduled rows older than the oldest one kept. A failed backup deletes nothing. Manual backups are never rotated: only an admin deletes them. Rotation does nothing while scheduling is disabled.

## Restoring from the command line

Restoring replaces the database and the attachments with the backup's content. Practice it on a copy first, and restore with a `pg_restore` at least as new as the server (the `db` container of the compose file already is).

The steps below use the compose file of this repository; with a plain installation, run the same commands against your own PostgreSQL and attachments directory.

1. **Stop the backend** so nothing writes while restoring:

   ```bash
   docker compose stop backend web
   ```

2. **Get the archive and unpack it.** Download it from the Backups view, or copy it out of the volume (works with the container stopped):

   ```bash
   docker compose cp backend:/data/backups/backup-20261121T153000Z-12.tar.gz .
   mkdir restore
   tar -xzf backup-20261121T153000Z-12.tar.gz -C restore
   ```

3. **Verify the checksums** listed in the manifest (needs `jq`):

   ```bash
   cd restore
   jq -r '.entries[] | "\(.sha256)  \(.path)"' manifest.json | sha256sum -c -
   jq '{format_version, schema_version, created_at}' manifest.json
   cd ..
   ```

   Every line must say `OK`. The archive's own sha256 is also shown in the history; compare it with `sha256sum backup-...tar.gz` to detect a damaged copy before unpacking. Do not restore into a backend older than `schema_version`: it would not know the migrations the dump already has.

4. **Restore the database** (the `db` service must be running; the `--clean --if-exists` options drop the existing objects first):

   ```bash
   docker compose up -d db
   docker compose exec -T db pg_restore --clean --if-exists --no-owner \
     -U "${POSTGRES_USER:-facturas}" -d "${POSTGRES_DB:-facturas}" < restore/database.dump
   ```

   Against another server: `pg_restore --clean --if-exists --no-owner -d "postgres://user:password@host:5432/facturas" restore/database.dump`.

5. **Copy the attachments back** into the attachments volume. Emptying it first gives exactly the state of the backup; skip that line to keep files that are newer than the backup:

   ```bash
   docker compose run --rm --no-deps --entrypoint sh \
     -v "$PWD/restore/attachments:/restore:ro" backend \
     -c 'rm -rf /data/attachments/* && cp -a /restore/. /data/attachments/'
   ```

   The files must stay owned by the backend user (uid 10001), which the command above guarantees because it runs as that user.

6. **Start the backend** again. It applies any migration newer than the backup on startup:

   ```bash
   docker compose up -d backend web
   ```

   Remove the `restore/` directory when done: it holds a full copy of the data.

## Operational notes

- Backups sit on the same host as the database. For disaster recovery, copy the `backups` volume (or the downloaded archives) to another machine; the application has no remote destination on purpose.
- A failed backup stays in the history with its error (for example `pg_dump` not found, or an authentication failure, with secrets removed). Check `PG_DUMP_PATH` and the backend logs first.
- Backups contain personal and financial data and password hashes: archives and the intermediate dump are created readable by the owner only (mode `0600`) and `BACKUPS_DIR` is created with `0700` when the app creates it (an existing directory keeps its permissions). Protect `BACKUPS_DIR` and downloaded files like the database itself.
