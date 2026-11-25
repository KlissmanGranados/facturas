//! The backup archive: a gzip-compressed tar holding `database.dump`, the
//! files of the attachments directory under `attachments/` and, last,
//! `manifest.json` with the size and sha256 of every other entry. The
//! archive's own size and sha256 are computed while it is written.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};
use flate2::Compression;
use flate2::write::GzEncoder;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const FORMAT_VERSION: u32 = 1;
pub const DUMP_ENTRY: &str = "database.dump";
pub const MANIFEST_ENTRY: &str = "manifest.json";
pub const ATTACHMENTS_DIR: &str = "attachments";
const ENTRY_MODE: u32 = 0o644;
const WRITE_BUFFER_BYTES: usize = 256 * 1024;

#[derive(Debug, Serialize)]
pub struct Manifest {
    pub format_version: u32,
    /// Highest migration applied to the dumped database.
    pub schema_version: i64,
    pub created_at: String,
    pub entries: Vec<ManifestEntry>,
}

#[derive(Debug, Serialize)]
pub struct ManifestEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// Size and lowercase hex sha256 of everything that went through.
struct HashingWriter<W> {
    inner: W,
    hasher: Sha256,
    written: u64,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            written: 0,
        }
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let count = self.inner.write(buf)?;
        self.hasher.update(&buf[..count]);
        self.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Hashes what is read, so an entry's checksum comes from the same bytes
/// that went into the archive.
struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    read: u64,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buf)?;
        self.hasher.update(&buf[..count]);
        self.read += count as u64;
        Ok(count)
    }
}

pub struct WrittenArchive {
    pub size_bytes: u64,
    pub sha256: String,
    pub manifest: Manifest,
}

fn hex(digest: impl AsRef<[u8]>) -> String {
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn append_file<W: Write>(
    builder: &mut tar::Builder<W>,
    entry_path: &str,
    file: File,
    created_at: DateTime<Utc>,
    entries: &mut Vec<ManifestEntry>,
) -> io::Result<()> {
    let size = file.metadata()?.len();
    let mut header = file_header(size, created_at);
    let mut reader = HashingReader {
        inner: file,
        hasher: Sha256::new(),
        read: 0,
    };
    // tar fails when the file ends before `size` bytes, so a file that
    // shrank while being copied fails the whole archive instead of
    // producing a truncated entry.
    builder.append_data(&mut header, entry_path, &mut reader)?;
    if reader.read != size {
        return Err(io::Error::other(format!(
            "{entry_path} changed while it was being archived"
        )));
    }
    entries.push(ManifestEntry {
        path: entry_path.to_string(),
        size,
        sha256: hex(reader.hasher.finalize()),
    });
    Ok(())
}

fn file_header(size: u64, created_at: DateTime<Utc>) -> tar::Header {
    let mut header = tar::Header::new_gnu();
    header.set_size(size);
    header.set_mode(ENTRY_MODE);
    header.set_mtime(u64::try_from(created_at.timestamp()).unwrap_or(0));
    header.set_entry_type(tar::EntryType::Regular);
    header
}

/// Regular files below `dir`, sorted, as paths relative to it. Symlinks and
/// other special files are skipped; a missing directory has no files.
fn collect_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let entries = match std::fs::read_dir(dir.join(&relative)) {
            Ok(entries) => entries,
            Err(error)
                if error.kind() == io::ErrorKind::NotFound && relative.as_os_str().is_empty() =>
            {
                return Ok(files);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = relative.join(entry.file_name());
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn entry_name(relative: &Path) -> String {
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    format!("{ATTACHMENTS_DIR}/{}", parts.join("/"))
}

/// Writes the archive to `destination` (created, flushed and synced).
/// Blocking: run it on a blocking thread.
pub fn write_archive(
    destination: &Path,
    dump: &Path,
    attachments_dir: &Path,
    schema_version: i64,
    created_at: DateTime<Utc>,
) -> io::Result<WrittenArchive> {
    let file = super::files::create_private_file(destination)?;
    let sink = HashingWriter::new(BufWriter::with_capacity(WRITE_BUFFER_BYTES, file));
    let mut builder = tar::Builder::new(GzEncoder::new(sink, Compression::default()));
    let mut entries = Vec::new();

    append_file(
        &mut builder,
        DUMP_ENTRY,
        File::open(dump)?,
        created_at,
        &mut entries,
    )?;
    for relative in collect_files(attachments_dir)? {
        let file = match File::open(attachments_dir.join(&relative)) {
            Ok(file) => file,
            // Deleted since the directory was listed.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        append_file(
            &mut builder,
            &entry_name(&relative),
            file,
            created_at,
            &mut entries,
        )?;
    }

    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        schema_version,
        created_at: created_at.to_rfc3339_opts(SecondsFormat::Secs, true),
        entries,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?;
    let mut header = file_header(manifest_json.len() as u64, created_at);
    builder.append_data(&mut header, MANIFEST_ENTRY, manifest_json.as_slice())?;

    let mut sink = builder.into_inner()?.finish()?;
    sink.flush()?;
    let HashingWriter {
        inner,
        hasher,
        written,
    } = sink;
    let file = inner.into_inner().map_err(|error| error.into_error())?;
    file.sync_all()?;
    Ok(WrittenArchive {
        size_bytes: written,
        sha256: hex(hasher.finalize()),
        manifest,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::TimeZone;
    use flate2::read::GzDecoder;

    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("facturas-archive-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sha(bytes: &[u8]) -> String {
        hex(Sha256::digest(bytes))
    }

    fn read_entries(archive: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut reader = tar::Archive::new(GzDecoder::new(File::open(archive).unwrap()));
        reader
            .entries()
            .unwrap()
            .map(|entry| {
                let mut entry = entry.unwrap();
                let name = entry.path().unwrap().to_string_lossy().into_owned();
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                (name, bytes)
            })
            .collect()
    }

    #[test]
    fn archive_holds_the_dump_the_attachments_and_a_manifest_with_checksums() {
        let scratch = Scratch::new();
        let dump = scratch.0.join("dump");
        std::fs::write(&dump, b"PGDMP fake dump").unwrap();
        let attachments = scratch.0.join("attachments-src");
        std::fs::create_dir_all(attachments.join("nested")).unwrap();
        std::fs::write(attachments.join("a.pdf"), b"first").unwrap();
        std::fs::write(attachments.join("nested/b.png"), b"second").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", attachments.join("link")).unwrap();
        let destination = scratch.0.join("out.tar.gz");
        let created_at = Utc.with_ymd_and_hms(2026, 3, 1, 6, 0, 0).unwrap();

        let written = write_archive(&destination, &dump, &attachments, 13, created_at).unwrap();

        let entries = read_entries(&destination);
        assert_eq!(
            entries.keys().map(String::as_str).collect::<Vec<_>>(),
            vec![
                "attachments/a.pdf",
                "attachments/nested/b.png",
                "database.dump",
                "manifest.json"
            ]
        );
        assert_eq!(entries["database.dump"], b"PGDMP fake dump");
        assert_eq!(entries["attachments/nested/b.png"], b"second");

        let manifest: serde_json::Value =
            serde_json::from_slice(&entries["manifest.json"]).unwrap();
        assert_eq!(manifest["format_version"], 1);
        assert_eq!(manifest["schema_version"], 13);
        assert_eq!(manifest["created_at"], "2026-03-01T06:00:00Z");
        let listed = manifest["entries"].as_array().unwrap();
        assert_eq!(listed.len(), 3, "the manifest lists every entry but itself");
        for entry in listed {
            let path = entry["path"].as_str().unwrap();
            assert_eq!(entry["size"], entries[path].len());
            assert_eq!(entry["sha256"], sha(&entries[path]).as_str(), "{path}");
        }

        let on_disk = std::fs::read(&destination).unwrap();
        assert_eq!(written.size_bytes, on_disk.len() as u64);
        assert_eq!(written.sha256, sha(&on_disk));
        assert_eq!(written.manifest.entries.len(), 3);
    }

    #[test]
    fn a_missing_attachments_directory_still_produces_a_valid_archive() {
        let scratch = Scratch::new();
        let dump = scratch.0.join("dump");
        std::fs::write(&dump, b"x").unwrap();
        let destination = scratch.0.join("out.tar.gz");
        write_archive(&destination, &dump, &scratch.0.join("nope"), 13, Utc::now()).unwrap();
        let entries = read_entries(&destination);
        assert_eq!(
            entries.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["database.dump", "manifest.json"]
        );
    }

    #[test]
    fn a_missing_dump_fails_instead_of_writing_an_archive_without_a_database() {
        let scratch = Scratch::new();
        let result = write_archive(
            &scratch.0.join("out.tar.gz"),
            &scratch.0.join("missing"),
            &scratch.0,
            13,
            Utc::now(),
        );
        assert!(result.is_err());
    }
}
