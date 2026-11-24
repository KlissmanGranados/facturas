//! Minimal streaming ZIP writer (PKWARE APPNOTE 6.3). Files are deflated
//! while they are read, in fixed-size chunks, and written straight to the
//! sink followed by a data descriptor, so memory use does not grow with the
//! archive. UTF-8 names, folder entries, no ZIP64: archives stay under
//! 4 GiB and 65 535 entries.

use std::io::{self, Read, Write};

use chrono::{Datelike, NaiveDateTime, Timelike};
use flate2::Compression;
use flate2::write::DeflateEncoder;

const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const DATA_DESCRIPTOR_SIGNATURE: u32 = 0x0807_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
const FLAG_UTF8_NAMES: u16 = 1 << 11;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;
const DIRECTORY_ATTRIBUTE: u32 = 0x10;
const DOS_EPOCH_YEAR: i32 = 1980;
const DOS_LAST_YEAR: i32 = 2107;
const FOLDER_SUFFIX: char = '/';
const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ZipError {
    #[error("the archive exceeds the 4 GiB or 65535-entry limit of plain ZIP")]
    TooLarge,
    #[error("duplicated entry name {0}")]
    DuplicatedName(String),
    #[error("i/o error while writing the archive: {0}")]
    Io(String),
}

impl From<io::Error> for ZipError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

struct CentralEntry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    compressed_size: u32,
    size: u32,
    offset: u32,
    external_attributes: u32,
}

/// Counts every byte written to the inner sink.
struct Counting<W> {
    inner: W,
    written: u64,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub struct ZipWriter<W: Write> {
    out: Counting<W>,
    entries: Vec<CentralEntry>,
    time: u16,
    date: u16,
}

fn narrow(value: u64) -> Result<u32, ZipError> {
    u32::try_from(value).map_err(|_| ZipError::TooLarge)
}

/// DOS time and date fields; out-of-range years are clamped.
fn dos_time_date(at: NaiveDateTime) -> (u16, u16) {
    let year = at.year().clamp(DOS_EPOCH_YEAR, DOS_LAST_YEAR);
    let field = |value: u32| u16::try_from(value).unwrap_or(0);
    let time = field(at.hour()) << 11 | field(at.minute()) << 5 | field(at.second() / 2);
    let date = u16::try_from(year - DOS_EPOCH_YEAR).unwrap_or(0) << 9
        | field(at.month()) << 5
        | field(at.day());
    (time, date)
}

impl<W: Write> ZipWriter<W> {
    /// Every entry gets `modified` as its timestamp.
    pub fn new(sink: W, modified: NaiveDateTime) -> Self {
        let (time, date) = dos_time_date(modified);
        Self {
            out: Counting {
                inner: sink,
                written: 0,
            },
            entries: Vec::new(),
            time,
            date,
        }
    }

    fn check_name(&self, name: &str) -> Result<u16, ZipError> {
        if self.entries.iter().any(|entry| entry.name == name) {
            return Err(ZipError::DuplicatedName(name.to_string()));
        }
        if self.entries.len() >= usize::from(u16::MAX) {
            return Err(ZipError::TooLarge);
        }
        u16::try_from(name.len()).map_err(|_| ZipError::TooLarge)
    }

    #[allow(clippy::too_many_arguments)]
    fn local_header(
        &mut self,
        name: &str,
        name_length: u16,
        flags: u16,
        method: u16,
        crc: u32,
        compressed_size: u32,
        size: u32,
    ) -> Result<(), ZipError> {
        let mut header = Vec::with_capacity(30 + name.len());
        header.extend_from_slice(&LOCAL_HEADER_SIGNATURE.to_le_bytes());
        header.extend_from_slice(&VERSION.to_le_bytes());
        header.extend_from_slice(&flags.to_le_bytes());
        header.extend_from_slice(&method.to_le_bytes());
        header.extend_from_slice(&self.time.to_le_bytes());
        header.extend_from_slice(&self.date.to_le_bytes());
        header.extend_from_slice(&crc.to_le_bytes());
        header.extend_from_slice(&compressed_size.to_le_bytes());
        header.extend_from_slice(&size.to_le_bytes());
        header.extend_from_slice(&name_length.to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes());
        header.extend_from_slice(name.as_bytes());
        self.out.write_all(&header)?;
        Ok(())
    }

    /// Adds an empty folder entry; `name` gets a trailing `/` if missing.
    pub fn add_folder(&mut self, name: &str) -> Result<(), ZipError> {
        let mut name = name.to_string();
        if !name.ends_with(FOLDER_SUFFIX) {
            name.push(FOLDER_SUFFIX);
        }
        let name_length = self.check_name(&name)?;
        let offset = narrow(self.out.written)?;
        self.local_header(&name, name_length, FLAG_UTF8_NAMES, METHOD_STORED, 0, 0, 0)?;
        self.entries.push(CentralEntry {
            name,
            flags: FLAG_UTF8_NAMES,
            method: METHOD_STORED,
            crc: 0,
            compressed_size: 0,
            size: 0,
            offset,
            external_attributes: DIRECTORY_ATTRIBUTE,
        });
        Ok(())
    }

    /// Adds a file held in memory.
    pub fn add_file(&mut self, name: &str, data: &[u8]) -> Result<(), ZipError> {
        let mut reader = data;
        self.add_stream(name, &mut reader)
    }

    /// Adds a file read to its end in chunks, deflating as it goes.
    pub fn add_stream(&mut self, name: &str, source: &mut dyn Read) -> Result<(), ZipError> {
        let name_length = self.check_name(name)?;
        let offset = narrow(self.out.written)?;
        let flags = FLAG_UTF8_NAMES | FLAG_DATA_DESCRIPTOR;
        self.local_header(name, name_length, flags, METHOD_DEFLATED, 0, 0, 0)?;
        let start = self.out.written;
        let mut hasher = crc32fast::Hasher::new();
        let mut size: u64 = 0;
        let mut encoder = DeflateEncoder::new(&mut self.out, Compression::default());
        let mut buffer = vec![0u8; CHUNK_BYTES];
        loop {
            let read = match source.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            hasher.update(&buffer[..read]);
            size += read as u64;
            encoder.write_all(&buffer[..read])?;
        }
        encoder.finish()?;
        let crc = hasher.finalize();
        let compressed_size = narrow(self.out.written - start)?;
        let size = narrow(size)?;
        let mut descriptor = Vec::with_capacity(16);
        descriptor.extend_from_slice(&DATA_DESCRIPTOR_SIGNATURE.to_le_bytes());
        descriptor.extend_from_slice(&crc.to_le_bytes());
        descriptor.extend_from_slice(&compressed_size.to_le_bytes());
        descriptor.extend_from_slice(&size.to_le_bytes());
        self.out.write_all(&descriptor)?;
        self.entries.push(CentralEntry {
            name: name.to_string(),
            flags,
            method: METHOD_DEFLATED,
            crc,
            compressed_size,
            size,
            offset,
            external_attributes: 0,
        });
        Ok(())
    }

    /// Writes the central directory and returns the sink with the total size.
    pub fn finish(mut self) -> Result<(W, u64), ZipError> {
        let directory_offset = narrow(self.out.written)?;
        let count = u16::try_from(self.entries.len()).map_err(|_| ZipError::TooLarge)?;
        let mut directory = Vec::new();
        for entry in &self.entries {
            directory.extend_from_slice(&CENTRAL_HEADER_SIGNATURE.to_le_bytes());
            directory.extend_from_slice(&VERSION.to_le_bytes());
            directory.extend_from_slice(&VERSION.to_le_bytes());
            directory.extend_from_slice(&entry.flags.to_le_bytes());
            directory.extend_from_slice(&entry.method.to_le_bytes());
            directory.extend_from_slice(&self.time.to_le_bytes());
            directory.extend_from_slice(&self.date.to_le_bytes());
            directory.extend_from_slice(&entry.crc.to_le_bytes());
            directory.extend_from_slice(&entry.compressed_size.to_le_bytes());
            directory.extend_from_slice(&entry.size.to_le_bytes());
            let name_length = u16::try_from(entry.name.len()).map_err(|_| ZipError::TooLarge)?;
            directory.extend_from_slice(&name_length.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&entry.external_attributes.to_le_bytes());
            directory.extend_from_slice(&entry.offset.to_le_bytes());
            directory.extend_from_slice(entry.name.as_bytes());
        }
        let directory_size = narrow(directory.len() as u64)?;
        narrow(u64::from(directory_offset) + u64::from(directory_size))?;
        directory.extend_from_slice(&END_OF_CENTRAL_DIRECTORY_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&count.to_le_bytes());
        directory.extend_from_slice(&count.to_le_bytes());
        directory.extend_from_slice(&directory_size.to_le_bytes());
        directory.extend_from_slice(&directory_offset.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        self.out.write_all(&directory)?;
        self.out.flush()?;
        Ok((self.out.inner, self.out.written))
    }
}

/// Test-only reader of archives written by [`ZipWriter`]: walks the central
/// directory and returns `(name, contents)` with CRCs and data descriptors
/// checked.
#[cfg(test)]
pub(crate) fn read_entries(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;

    let u16_at = |at: usize| u16::from_le_bytes([archive[at], archive[at + 1]]);
    let u32_at = |at: usize| {
        u32::from_le_bytes([
            archive[at],
            archive[at + 1],
            archive[at + 2],
            archive[at + 3],
        ])
    };
    let end = archive.len() - 22;
    assert_eq!(u32_at(end), END_OF_CENTRAL_DIRECTORY_SIGNATURE);
    let count = usize::from(u16_at(end + 10));
    let mut at = u32_at(end + 16) as usize;
    let mut entries = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(at), CENTRAL_HEADER_SIGNATURE);
        let flags = u16_at(at + 8);
        assert_ne!(flags & FLAG_UTF8_NAMES, 0);
        let method = u16_at(at + 10);
        let crc = u32_at(at + 16);
        let compressed = u32_at(at + 20) as usize;
        let size = u32_at(at + 24) as usize;
        let name_length = usize::from(u16_at(at + 28));
        let offset = u32_at(at + 42) as usize;
        let name = String::from_utf8(archive[at + 46..at + 46 + name_length].to_vec()).unwrap();
        assert_eq!(u32_at(offset), LOCAL_HEADER_SIGNATURE);
        assert_eq!(u16_at(offset + 6), flags);
        assert_eq!(usize::from(u16_at(offset + 26)), name_length);
        let start = offset + 30 + name_length;
        let payload = &archive[start..start + compressed];
        if flags & FLAG_DATA_DESCRIPTOR != 0 {
            let descriptor = start + compressed;
            assert_eq!(u32_at(descriptor), DATA_DESCRIPTOR_SIGNATURE);
            assert_eq!(u32_at(descriptor + 4), crc);
            assert_eq!(u32_at(descriptor + 8) as usize, compressed);
            assert_eq!(u32_at(descriptor + 12) as usize, size);
        }
        let data = match method {
            METHOD_STORED => payload.to_vec(),
            METHOD_DEFLATED => {
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(payload)
                    .read_to_end(&mut out)
                    .unwrap();
                out
            }
            other => panic!("unexpected method {other}"),
        };
        assert_eq!(data.len(), size, "{name}");
        assert_eq!(crc32fast::hash(&data), crc, "{name}");
        entries.push((name, data));
        at += 46 + name_length;
    }
    entries
}

/// Builds an archive in memory (tests and small nested archives).
pub fn in_memory(
    modified: NaiveDateTime,
    build: impl FnOnce(&mut ZipWriter<Vec<u8>>) -> Result<(), ZipError>,
) -> Result<Vec<u8>, ZipError> {
    let mut zip = ZipWriter::new(Vec::new(), modified);
    build(&mut zip)?;
    Ok(zip.finish()?.0)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn at() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap()
    }

    /// Yields its data in small, uneven pieces, like a file read.
    struct Trickle {
        data: Vec<u8>,
        at: usize,
    }

    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = buf.len().min(7).min(self.data.len() - self.at);
            buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    #[test]
    fn round_trips_streamed_in_memory_and_folder_entries() {
        let repetitive = "recibo ".repeat(20_000);
        let mut streamed = Trickle {
            data: repetitive.as_bytes().to_vec(),
            at: 0,
        };
        let archive = in_memory(at(), |zip| {
            zip.add_folder("000001_20-11-2026_Empresa-anonima")?;
            zip.add_stream("000001_20-11-2026_Empresa-anonima/notas.txt", &mut streamed)?;
            zip.add_file("año/ñ.bin", &[0, 1, 2])?;
            zip.add_file("vacío.txt", b"")
        })
        .unwrap();
        let entries = read_entries(&archive);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "000001_20-11-2026_Empresa-anonima/",
                "000001_20-11-2026_Empresa-anonima/notas.txt",
                "año/ñ.bin",
                "vacío.txt"
            ]
        );
        assert_eq!(entries[1].1, repetitive.as_bytes());
        assert_eq!(entries[2].1, [0, 1, 2]);
        assert!(entries[3].1.is_empty());
        assert!(archive.len() < repetitive.len() / 10, "text was deflated");
    }

    #[test]
    fn finish_reports_the_bytes_written_to_the_sink() {
        let mut zip = ZipWriter::new(Vec::new(), at());
        zip.add_file("a.txt", b"hello").unwrap();
        let (bytes, written) = zip.finish().unwrap();
        assert_eq!(bytes.len() as u64, written);
    }

    #[test]
    fn rejects_duplicated_names_and_reports_read_errors() {
        let mut zip = ZipWriter::new(Vec::new(), at());
        zip.add_file("a.txt", b"a").unwrap();
        assert_eq!(
            zip.add_file("a.txt", b"b"),
            Err(ZipError::DuplicatedName("a.txt".into()))
        );
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("disk gone"))
            }
        }
        assert!(matches!(
            zip.add_stream("b.txt", &mut Broken),
            Err(ZipError::Io(message)) if message.contains("disk gone")
        ));
    }

    #[test]
    fn encodes_dos_timestamps() {
        let (time, date) = dos_time_date(at());
        assert_eq!(time, 15 << 11 | 30 << 5);
        assert_eq!(date, (2026 - 1980) << 9 | 11 << 5 | 20);
        let old = NaiveDate::from_ymd_opt(1970, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        assert_eq!(dos_time_date(old).1, 1 << 5 | 1);
    }
}
