//! ZIP/APK assembly with Android-compatible alignment and AGP-style headers.
//!
//! This is a small custom writer rather than a generic ZIP library so the
//! container can match the Android Gradle Plugin's `zipflinger` output:
//!
//! * fixed local/central header versions and Unix attributes,
//! * zero-filled local extra fields for alignment,
//! * no data descriptors,
//! * a fixed DOS timestamp supplied by the caller.
//!
//! Entries are written straight to the output. Data can either live in memory
//! or in a seekable temporary file, so large entries (such as the stripped
//! WRAPP) are streamed instead of being loaded into RAM.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

use anyhow::ensure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Stored,
    Deflated,
}

/// Source of the uncompressed bytes for a ZIP entry.
pub enum Data {
    Bytes(Vec<u8>),
    File(File),
}

impl From<Vec<u8>> for Data {
    fn from(data: Vec<u8>) -> Self {
        Self::Bytes(data)
    }
}

impl From<File> for Data {
    fn from(file: File) -> Self {
        Self::File(file)
    }
}

/// A DOS timestamp as stored in a ZIP entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTime {
    date: u16,
    time: u16,
}

impl DateTime {
    pub fn from_date_and_time(
        year: u16,
        month: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
    ) -> Option<Self> {
        if !(1980..=2107).contains(&year)
            || !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        Some(Self {
            date: ((year - 1980) << 9) | (month << 5) | day,
            time: (hour << 11) | (minute << 5) | (second / 2),
        })
    }
}

pub struct Entry {
    pub name: String,
    pub data: Data,
    pub method: Method,
    pub alignment: u16,
    pub modified: Option<DateTime>,
    pub compression_level: Option<u32>,
    /// AGP gives entries it adds itself Unix `0644` metadata. Entries that come
    /// from aapt2 (`AndroidManifest.xml`, `res/*`, `resources.arsc`) carry zero
    /// metadata instead.
    pub unix_metadata: bool,
}

impl Entry {
    pub fn new(
        name: impl Into<String>,
        data: impl Into<Data>,
        method: Method,
        alignment: u16,
    ) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
            method,
            alignment,
            modified: None,
            compression_level: None,
            unix_metadata: true,
        }
    }

    /// Sets the DOS timestamp stored for this entry.
    pub fn modified(mut self, modified: DateTime) -> Self {
        self.modified = Some(modified);
        self
    }

    /// Overrides the deflate compression level for this entry.
    pub fn compression_level(mut self, level: u32) -> Self {
        self.compression_level = Some(level);
        self
    }

    /// Marks this entry as coming from aapt2 rather than AGP itself.
    pub fn aapt2(mut self) -> Self {
        self.unix_metadata = false;
        self
    }
}

struct Record {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    time: u16,
    date: u16,
    local_header_offset: u32,
    unix_metadata: bool,
}

/// Builds a ZIP archive in memory. Convenience wrapper around [`build_to`].
pub fn build(entries: &mut [Entry]) -> anyhow::Result<Vec<u8>> {
    let mut output = std::io::Cursor::new(Vec::new());
    build_to(entries, &mut output)?;
    Ok(output.into_inner())
}

/// Streams a ZIP archive into a seekable writer.
///
/// Local headers are written with placeholders and patched once the entry data
/// has been streamed, so entry sources (such as large files) only need to be
/// read once and never have to be fully buffered.
pub fn build_to<W: Write + Seek>(entries: &mut [Entry], output: &mut W) -> anyhow::Result<()> {
    ensure!(entries.len() <= u16::MAX as usize, "too many ZIP entries");

    let default_timestamp =
        DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).expect("valid DOS timestamp");
    let mut records = Vec::with_capacity(entries.len());

    for entry in entries.iter_mut() {
        let timestamp = entry.modified.unwrap_or(default_timestamp);
        let name = entry.name.as_bytes().to_vec();
        ensure!(
            name.len() <= u16::MAX as usize,
            "ZIP entry name is too long"
        );

        let alignment = u64::from(entry.alignment.max(1));
        let local_header_offset = output.stream_position()?;
        ensure!(
            local_header_offset <= u32::MAX as u64,
            "ZIP archive is too large"
        );
        let extra_len = if alignment > 1 {
            let offset = local_header_offset + 30 + name.len() as u64;
            (alignment - (offset % alignment)) % alignment
        } else {
            0
        };
        ensure!(extra_len <= u16::MAX as u64, "ZIP extra field is too large");

        let (method, method_id) = match entry.method {
            Method::Stored => (None, 0u16),
            Method::Deflated => (Some(entry.compression_level.unwrap_or(9)), 8u16),
        };

        output.write_all(&0x0403_4b50u32.to_le_bytes())?;
        output.write_all(&0u16.to_le_bytes())?; // version needed
        output.write_all(&0u16.to_le_bytes())?; // flags
        output.write_all(&method_id.to_le_bytes())?;
        output.write_all(&timestamp.time.to_le_bytes())?;
        output.write_all(&timestamp.date.to_le_bytes())?;
        let header_crc_offset = output.stream_position()?;
        output.write_all(&[0u8; 12])?; // CRC and sizes, patched below
        output.write_all(&(name.len() as u16).to_le_bytes())?;
        output.write_all(&(extra_len as u16).to_le_bytes())?;
        output.write_all(&name)?;
        write_zeros(output, extra_len)?;

        let (crc, uncompressed_size, compressed_size) =
            write_entry_data(&mut entry.data, method, output)?;
        ensure!(
            compressed_size <= u32::MAX as u64 && uncompressed_size <= u32::MAX as u64,
            "ZIP entry is too large"
        );

        let end = output.stream_position()?;
        output.seek(SeekFrom::Start(header_crc_offset))?;
        output.write_all(&crc.to_le_bytes())?;
        output.write_all(&(compressed_size as u32).to_le_bytes())?;
        output.write_all(&(uncompressed_size as u32).to_le_bytes())?;
        output.seek(SeekFrom::Start(end))?;

        records.push(Record {
            name,
            method: method_id,
            crc,
            compressed_size: compressed_size as u32,
            uncompressed_size: uncompressed_size as u32,
            time: timestamp.time,
            date: timestamp.date,
            local_header_offset: local_header_offset as u32,
            unix_metadata: entry.unix_metadata,
        });
    }

    let central_directory_offset = output.stream_position()?;
    for record in &records {
        output.write_all(&0x0201_4b50u32.to_le_bytes())?;
        output.write_all(&(if record.unix_metadata { 0x0300u16 } else { 0 }).to_le_bytes())?;
        output.write_all(&0u16.to_le_bytes())?; // version needed
        output.write_all(&0u16.to_le_bytes())?; // flags
        output.write_all(&record.method.to_le_bytes())?;
        output.write_all(&record.time.to_le_bytes())?;
        output.write_all(&record.date.to_le_bytes())?;
        output.write_all(&record.crc.to_le_bytes())?;
        output.write_all(&record.compressed_size.to_le_bytes())?;
        output.write_all(&record.uncompressed_size.to_le_bytes())?;
        output.write_all(&(record.name.len() as u16).to_le_bytes())?;
        output.write_all(&0u16.to_le_bytes())?; // extra
        output.write_all(&0u16.to_le_bytes())?; // comment
        output.write_all(&0u16.to_le_bytes())?; // disk
        output.write_all(&0u16.to_le_bytes())?; // internal attributes
        output.write_all(
            &(if record.unix_metadata {
                0x81a4_0000u32
            } else {
                0
            })
            .to_le_bytes(),
        )?;
        output.write_all(&record.local_header_offset.to_le_bytes())?;
        output.write_all(&record.name)?;
    }

    let central_directory_size = output.stream_position()? - central_directory_offset;
    ensure!(
        central_directory_offset <= u32::MAX as u64 && central_directory_size <= u32::MAX as u64,
        "ZIP central directory is too large"
    );

    output.write_all(&0x0605_4b50u32.to_le_bytes())?;
    output.write_all(&0u16.to_le_bytes())?; // disk
    output.write_all(&0u16.to_le_bytes())?; // central directory disk
    output.write_all(&(records.len() as u16).to_le_bytes())?;
    output.write_all(&(records.len() as u16).to_le_bytes())?;
    output.write_all(&(central_directory_size as u32).to_le_bytes())?;
    output.write_all(&(central_directory_offset as u32).to_le_bytes())?;
    output.write_all(&0u16.to_le_bytes())?; // comment length
    output.flush()?;

    Ok(())
}

/// Streams one entry body and returns `(crc, uncompressed size, compressed size)`.
fn write_entry_data<W: Write>(
    data: &mut Data,
    compression_level: Option<u32>,
    output: &mut W,
) -> anyhow::Result<(u32, u64, u64)> {
    match (data, compression_level) {
        (Data::Bytes(bytes), None) => {
            output.write_all(bytes)?;
            Ok((
                crc32fast::hash(bytes),
                bytes.len() as u64,
                bytes.len() as u64,
            ))
        }
        (Data::Bytes(bytes), Some(level)) => {
            let crc = crc32fast::hash(bytes);
            let mut counter = CountingWriter::new(output);
            {
                let mut encoder = flate2::write::DeflateEncoder::new(
                    &mut counter,
                    flate2::Compression::new(level),
                );
                encoder.write_all(bytes)?;
                encoder.finish()?;
            }
            Ok((crc, bytes.len() as u64, counter.count))
        }
        (Data::File(file), None) => {
            let mut hasher = crc32fast::Hasher::new();
            let mut size = 0u64;
            file.seek(SeekFrom::Start(0))?;
            copy_and_hash(file, output, &mut hasher, &mut size)?;
            Ok((hasher.finalize(), size, size))
        }
        (Data::File(file), Some(level)) => {
            let mut hasher = crc32fast::Hasher::new();
            let mut size = 0u64;
            let mut counter = CountingWriter::new(output);
            {
                let mut encoder = flate2::write::DeflateEncoder::new(
                    &mut counter,
                    flate2::Compression::new(level),
                );
                file.seek(SeekFrom::Start(0))?;
                copy_and_hash(file, &mut encoder, &mut hasher, &mut size)?;
                encoder.finish()?;
            }
            Ok((hasher.finalize(), size, counter.count))
        }
    }
}

fn copy_and_hash<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    hasher: &mut crc32fast::Hasher,
    size: &mut u64,
) -> std::io::Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        hasher.update(&buffer[..read]);
        writer.write_all(&buffer[..read])?;
        *size += read as u64;
    }
}

fn write_zeros<W: Write>(output: &mut W, mut count: u64) -> std::io::Result<()> {
    let zeros = [0u8; 64];
    while count > 0 {
        let chunk = count.min(zeros.len() as u64) as usize;
        output.write_all(&zeros[..chunk])?;
        count -= chunk as u64;
    }
    Ok(())
}

struct CountingWriter<'a, W: Write> {
    inner: &'a mut W,
    count: u64,
}

impl<'a, W: Write> CountingWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self { inner, count: 0 }
    }
}

impl<W: Write> Write for CountingWriter<'_, W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(data)?;
        self.count += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
