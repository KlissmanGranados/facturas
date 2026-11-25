//! `BackupArchiver` that dumps the database with the `pg_dump` binary and
//! bundles the dump with the attachments into the backup archive.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use async_trait::async_trait;
use chrono::Utc;
use tokio::process::Command;

use crate::application::ports::{ArchiveSummary, BackupArchiver};
use crate::domain::error::{DomainResult, Failure};
use crate::infrastructure::postgres::MIGRATOR;

use super::archive;
use super::connection::{DumpConnection, InvalidDatabaseUrl};
use super::files::{create_private_file, dump_path_of};

/// How much of `pg_dump`'s stderr is kept in the backup's error.
const STDERR_MAX_CHARS: usize = 500;

pub struct PgDumpArchiver {
    pg_dump: PathBuf,
    connection: DumpConnection,
    attachments_dir: PathBuf,
}

impl PgDumpArchiver {
    pub fn new(
        pg_dump: PathBuf,
        database_url: &str,
        attachments_dir: PathBuf,
    ) -> Result<Self, InvalidDatabaseUrl> {
        Ok(Self {
            pg_dump,
            connection: DumpConnection::parse(database_url)?,
            attachments_dir,
        })
    }

    /// Highest migration this build applies, recorded in the manifest.
    fn schema_version() -> i64 {
        MIGRATOR
            .iter()
            .map(|migration| migration.version)
            .max()
            .unwrap_or(0)
    }

    async fn dump(&self, dump: &Path) -> DomainResult<()> {
        // Created private up front: pg_dump truncates it and keeps the mode.
        create_private_file(dump).map_err(Failure::internal)?;
        let mut command = Command::new(&self.pg_dump);
        // The connection travels in PG* variables: nothing secret on argv.
        command
            .arg("-Fc")
            .arg("--no-owner")
            .arg("--no-acl")
            .arg(format!("--file={}", dump.display()))
            .envs(self.connection.env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let output = command.output().await.map_err(|error| {
            Failure::internal(format!(
                "could not run pg_dump ({}): {error}",
                self.pg_dump.display()
            ))
        })?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(Failure::internal(format!(
            "pg_dump failed ({}): {}",
            output.status,
            self.scrub(stderr.trim())
        )))
    }

    /// Error text safe to store and show: no password, bounded length.
    fn scrub(&self, text: &str) -> String {
        let text = match self.connection.password.as_deref() {
            Some(password) => text.replace(password, "<redacted>"),
            None => text.to_string(),
        };
        text.chars().take(STDERR_MAX_CHARS).collect()
    }
}

#[async_trait]
impl BackupArchiver for PgDumpArchiver {
    async fn create(&self, destination: &Path) -> DomainResult<ArchiveSummary> {
        let dump = dump_path_of(destination);
        let result = async {
            self.dump(&dump).await?;
            let destination = destination.to_path_buf();
            let dump = dump.clone();
            let attachments = self.attachments_dir.clone();
            let written = tokio::task::spawn_blocking(move || {
                archive::write_archive(
                    &destination,
                    &dump,
                    &attachments,
                    Self::schema_version(),
                    Utc::now(),
                )
            })
            .await
            .map_err(Failure::internal)?
            .map_err(Failure::internal)?;
            Ok(ArchiveSummary {
                size_bytes: i64::try_from(written.size_bytes).map_err(Failure::internal)?,
                sha256: written.sha256,
            })
        }
        .await;
        // The raw dump is only an intermediate; a half-written archive is
        // useless. The worker also removes both through `remove_temp`.
        let _ = tokio::fs::remove_file(&dump).await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(destination).await;
        }
        result
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    use flate2::read::GzDecoder;

    use super::*;

    /// Writing an executable and running it right away races with forks in
    /// other test threads ("text file busy"), so the script tests take turns.
    static SCRIPTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("facturas-pgdump-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn script(&self, body: &str) -> PathBuf {
            let path = self.0.join("pg_dump");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A stand-in `pg_dump` that records its environment and arguments in
    /// the dump file it is asked to write.
    const RECORDING_SCRIPT: &str = r#"
for a in "$@"; do case "$a" in --file=*) out="${a#--file=}";; esac; done
printf 'env:%s@%s:%s/%s\nargv:%s\n' "$PGUSER:$PGPASSWORD" "$PGHOST" "$PGPORT" "$PGDATABASE" "$*" > "$out"
"#;

    #[tokio::test]
    async fn the_dump_runs_with_the_connection_in_the_environment_only() {
        let _turn = SCRIPTS.lock().await;
        let scratch = Scratch::new();
        let archiver = PgDumpArchiver::new(
            scratch.script(RECORDING_SCRIPT),
            "postgres://app:s3cret@db:6543/facturas",
            scratch.0.join("attachments"),
        )
        .unwrap();
        let destination = scratch.0.join(".backup-1.tmp");

        let summary = archiver.create(&destination).await.unwrap();

        let on_disk = std::fs::read(&destination).unwrap();
        assert_eq!(summary.size_bytes, on_disk.len() as i64);
        let mut reader = tar::Archive::new(GzDecoder::new(on_disk.as_slice()));
        let mut dump = String::new();
        for entry in reader.entries().unwrap() {
            let mut entry = entry.unwrap();
            if entry.path().unwrap().to_str() == Some("database.dump") {
                entry.read_to_string(&mut dump).unwrap();
            }
        }
        assert!(dump.contains("env:app:s3cret@db:6543/facturas"), "{dump}");
        let argv = dump.lines().find(|line| line.starts_with("argv:")).unwrap();
        assert!(argv.contains("-Fc --no-owner --no-acl --file="), "{argv}");
        assert!(
            !argv.contains("s3cret") && !argv.contains("postgres://"),
            "{argv}"
        );
        assert!(
            !dump_path_of(&destination).exists(),
            "the intermediate dump is removed"
        );
    }

    #[tokio::test]
    async fn the_dump_and_the_archive_are_readable_by_the_owner_only() {
        let _turn = SCRIPTS.lock().await;
        let scratch = Scratch::new();
        let archiver = PgDumpArchiver::new(
            scratch.script(
                r#"for a in "$@"; do case "$a" in --file=*) out="${a#--file=}";; esac; done
stat -c %a "$out" > "$out.mode"; echo data > "$out""#,
            ),
            "postgres://app@db/facturas",
            scratch.0.join("attachments"),
        )
        .unwrap();
        let destination = scratch.0.join(".backup-4.tmp");

        archiver.create(&destination).await.unwrap();

        let mode = std::fs::metadata(&destination)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "archive mode {mode:o}");
        let mut mode_file = dump_path_of(&destination).into_os_string();
        mode_file.push(".mode");
        let dump_mode = std::fs::read_to_string(mode_file).unwrap();
        assert_eq!(dump_mode.trim(), "600");
    }

    #[tokio::test]
    async fn a_failing_pg_dump_reports_its_scrubbed_stderr_and_leaves_no_files() {
        let _turn = SCRIPTS.lock().await;
        let scratch = Scratch::new();
        let archiver = PgDumpArchiver::new(
            scratch.script(
                "echo \"pg_dump: error: password authentication failed for s3cret\" >&2; exit 1",
            ),
            "postgres://app:s3cret@db/facturas",
            scratch.0.join("attachments"),
        )
        .unwrap();
        let destination = scratch.0.join(".backup-2.tmp");

        let failure = archiver.create(&destination).await.unwrap_err();

        let detail = failure.detail.unwrap();
        assert!(detail.contains("authentication failed"), "{detail}");
        assert!(!detail.contains("s3cret"), "{detail}");
        assert!(!destination.exists());
        assert!(!dump_path_of(&destination).exists());
    }

    #[tokio::test]
    async fn a_missing_pg_dump_binary_is_reported() {
        let scratch = Scratch::new();
        let archiver = PgDumpArchiver::new(
            scratch.0.join("no-such-binary"),
            "postgres://u@h/d",
            scratch.0.join("attachments"),
        )
        .unwrap();
        let failure = archiver
            .create(&scratch.0.join(".backup-3.tmp"))
            .await
            .unwrap_err();
        assert!(failure.detail.unwrap().contains("could not run pg_dump"));
    }

    #[test]
    fn the_manifest_schema_version_is_the_newest_migration() {
        let newest = std::fs::read_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/infrastructure/postgres/migrations"
        ))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.split('_').next()?.parse::<i64>().ok()
        })
        .max()
        .unwrap();
        assert_eq!(PgDumpArchiver::schema_version(), newest);
    }

    /// Runs only where a real `pg_dump` and a database are available:
    /// `TEST_DATABASE_URL` plus `PG_DUMP_PATH` (or `pg_dump` on the PATH).
    #[tokio::test]
    async fn a_real_pg_dump_produces_a_restorable_archive() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("skipping pg_dump integration test: TEST_DATABASE_URL is not set");
            return;
        };
        let binary = std::env::var("PG_DUMP_PATH").unwrap_or_else(|_| "pg_dump".into());
        if std::process::Command::new(&binary)
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipping pg_dump integration test: {binary} is not available");
            return;
        }
        let scratch = Scratch::new();
        let attachments = scratch.0.join("attachments");
        std::fs::create_dir_all(&attachments).unwrap();
        std::fs::write(attachments.join("receipt.txt"), b"hello").unwrap();
        let archiver = PgDumpArchiver::new(PathBuf::from(binary), &url, attachments).unwrap();
        let destination = scratch.0.join(".backup-4.tmp");

        let summary = archiver.create(&destination).await.unwrap();

        let mut reader =
            tar::Archive::new(GzDecoder::new(std::fs::File::open(&destination).unwrap()));
        let mut dump_head = Vec::new();
        let mut names = Vec::new();
        for entry in reader.entries().unwrap() {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_string_lossy().into_owned();
            if name == "database.dump" {
                let mut head = [0u8; 5];
                entry.read_exact(&mut head).unwrap();
                dump_head = head.to_vec();
            }
            names.push(name);
        }
        assert_eq!(dump_head, b"PGDMP", "custom-format dump magic");
        assert!(
            names.contains(&"attachments/receipt.txt".to_string()),
            "{names:?}"
        );
        assert!(names.contains(&"manifest.json".to_string()));
        assert!(summary.size_bytes > 0);
    }
}
