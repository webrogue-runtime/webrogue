use std::{
    cmp::min,
    collections::{BTreeMap, HashMap},
    io::{Read, Seek},
};

use anyhow::Context as _;
use webrogue_common::RandomAccessReader;

use crate::{FOOTER_SIZE, FRAME_SIZE, FRAME_TABLE_ENTRY_SIZE, HEADER_SIZE, MAGIC, VERSION};

pub struct WRAPPReader {
    compressed_reader: CompressedReader,
    index_table: HashMap<String, (u64, u64)>,
}

fn read_u64_at(reader: &mut dyn RandomAccessReader, offset: u64) -> anyhow::Result<u64> {
    let mut buf = [0u8; 8];
    reader.seek(std::io::SeekFrom::Start(offset))?;
    reader.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

fn le_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap())
}

impl WRAPPReader {
    pub fn new(mut reader: Box<dyn RandomAccessReader>) -> anyhow::Result<Self> {
        let mut magic = [0u8; MAGIC.len()];
        let mut version: [u8; 4] = [0, 0, 0, 0];

        let file_size = reader
            .seek(std::io::SeekFrom::End(0))
            .context("Error while seeking to end of WRAPP file")?;
        reader
            .seek(std::io::SeekFrom::Start(0))
            .context("Error while seeking to read WRAPP magic number")?;
        reader
            .read_exact(&mut magic)
            .context("Error while reading WRAPP magic number")?;
        anyhow::ensure!(magic == *MAGIC, "WRAPP magic number mismatch");
        reader
            .read_exact(&mut version)
            .context("Error while reading WRAPP version")?;
        let version = u32::from_le_bytes(version);
        anyhow::ensure!(version == VERSION, "Unsupported WRAPP version: {}", version);

        anyhow::ensure!(
            file_size >= HEADER_SIZE + FOOTER_SIZE,
            "WRAPP file is too small"
        );

        let footer_offset = file_size - FOOTER_SIZE;
        let data_size = read_u64_at(&mut *reader, footer_offset)?;
        let frame_count = read_u64_at(&mut *reader, footer_offset + 8)?;

        let frame_table_size = frame_count
            .checked_mul(FRAME_TABLE_ENTRY_SIZE)
            .context("WRAPP frame table size overflow")?;
        let frame_table_offset = HEADER_SIZE
            .checked_add(data_size)
            .context("WRAPP section offset overflow")?;
        let expected_size = frame_table_offset
            .checked_add(frame_table_size)
            .and_then(|value| value.checked_add(FOOTER_SIZE))
            .context("WRAPP file size overflow")?;
        anyhow::ensure!(expected_size == file_size, "Invalid WRAPP file layout");

        let frame_count_usize =
            usize::try_from(frame_count).context("WRAPP frame table is too large")?;
        reader.seek(std::io::SeekFrom::Start(frame_table_offset))?;
        let mut frames = Vec::with_capacity(frame_count_usize);
        let mut expected_compressed_offset = 0u64;
        let mut decompressed_offset = 0u64;
        for _ in 0..frame_count_usize {
            let mut entry = [0u8; FRAME_TABLE_ENTRY_SIZE as usize];
            reader
                .read_exact(&mut entry)
                .context("Error while reading WRAPP frame table")?;
            let compressed_offset = le_u64(&entry[0..8]);
            let compressed_size = le_u64(&entry[8..16]);
            let decompressed_size = le_u64(&entry[16..24]);

            anyhow::ensure!(
                compressed_offset == expected_compressed_offset,
                "Non-contiguous WRAPP frame table"
            );
            let next_compressed_offset = compressed_offset
                .checked_add(compressed_size)
                .context("WRAPP frame compressed size overflow")?;
            anyhow::ensure!(
                next_compressed_offset <= data_size,
                "WRAPP frame is out of bounds"
            );
            anyhow::ensure!(
                decompressed_size > 0 && decompressed_size <= FRAME_SIZE as u64,
                "Invalid WRAPP frame decompressed size"
            );
            let compressed_size_usize =
                usize::try_from(compressed_size).context("WRAPP frame is too large")?;

            frames.push(Frame {
                compressed_offset,
                compressed_size: compressed_size_usize,
                decompressed_offset,
                uncompressed_size: decompressed_size as usize,
            });
            expected_compressed_offset = next_compressed_offset;
            decompressed_offset = decompressed_offset
                .checked_add(decompressed_size)
                .context("WRAPP logical size overflow")?;
        }
        anyhow::ensure!(
            expected_compressed_offset == data_size,
            "WRAPP data size mismatch"
        );
        anyhow::ensure!(decompressed_offset >= 16, "WRAPP index is missing");

        let mut compressed_reader =
            CompressedReader::new(reader, HEADER_SIZE, frames, decompressed_offset)?;
        let index_table_offset = compressed_reader.read_u64_at(compressed_reader.size - 16);
        let index_table_count = compressed_reader.read_u64_at(compressed_reader.size - 8);

        let mut index_table = HashMap::new();
        {
            let mut offset = index_table_offset;
            for _ in 0..index_table_count {
                anyhow::ensure!(
                    offset + 24 <= compressed_reader.size,
                    "OOB error while parsing index table"
                );
                let file_offset = compressed_reader.read_u64_at(offset);
                let file_size = compressed_reader.read_u64_at(offset + 8);
                let file_path_len = compressed_reader.read_u64_at(offset + 16);
                anyhow::ensure!(
                    offset + 24 + file_path_len <= compressed_reader.size,
                    "OOB error while parsing index table"
                );
                let mut file_path = vec![0u8; file_path_len as usize];
                compressed_reader.read_at_exact(&mut file_path, offset + 24);
                let Ok(file_path) = String::from_utf8(file_path) else {
                    anyhow::bail!("UTF-8 error while parsing index table")
                };
                anyhow::ensure!(
                    file_offset + file_size <= compressed_reader.size,
                    "OOB error while parsing index table entry for \"{}\"",
                    file_path
                );

                index_table.insert(file_path, (file_offset, file_size));
                offset += 24 + file_path_len;
            }
            debug_assert_eq!(offset + 16, compressed_reader.size);
        }

        Ok(Self {
            compressed_reader,
            index_table,
        })
    }

    pub fn open(&mut self, path: &str) -> Option<WRAPPReaderFile> {
        let (offset, size) = self.index_table.get(path)?;

        Some(WRAPPReaderFile {
            offset: *offset,
            size: *size,
        })
    }

    pub fn read_at(&mut self, buf: &mut [u8], offset: u64, file: &WRAPPReaderFile) -> usize {
        let available = file.size as i64 - offset as i64;
        if available < 0 {
            return 0;
        }
        let available = min(available, u32::MAX as i64) as usize;
        let available = min(available, buf.len());
        self.compressed_reader
            .read_at_exact(&mut buf[..available], file.offset + offset);
        available
    }

    pub fn list_all_files(&self) -> Vec<String> {
        self.index_table.keys().cloned().collect()
    }
}

#[derive(Clone)]
pub struct WRAPPReaderFile {
    offset: u64,
    size: u64,
}

impl WRAPPReaderFile {
    pub fn size(&self) -> u64 {
        self.size
    }
}

struct Frame {
    compressed_offset: u64,
    compressed_size: usize,
    decompressed_offset: u64,
    uncompressed_size: usize,
}

struct CompressedReader {
    reader: Box<dyn RandomAccessReader>,
    data_offset: u64,
    frame_decoder: ruzstd::decoding::FrameDecoder,
    frames: Vec<Frame>,
    cache: BTreeMap<usize, (Vec<u8>, u64)>, // <index, (data, epoch)>
    cache_size: usize,
    cache_epoch: u64,
    size: u64,
}

impl CompressedReader {
    fn new(
        reader: Box<dyn RandomAccessReader>,
        data_offset: u64,
        frames: Vec<Frame>,
        size: u64,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            reader,
            data_offset,
            frame_decoder: ruzstd::decoding::FrameDecoder::new(),
            frames,
            cache: BTreeMap::new(),
            cache_size: 0,
            cache_epoch: 0,
            size,
        })
    }

    fn with_frame<T>(&mut self, frame_index: usize, f: impl FnOnce(&[u8]) -> T) -> T {
        const CACHE_SIZE_THRESHOLD: usize = 4 * 1024 * 1024;

        self.cache_epoch += 1;
        if let Some((frame_data, frame_epoch)) = self.cache.get_mut(&frame_index) {
            *frame_epoch = self.cache_epoch;
            f(frame_data)
        } else {
            let frame_data = self.decompress_frame(frame_index);
            let result = f(&frame_data);
            self.cache_size += frame_data.len();
            self.cache
                .insert(frame_index, (frame_data, self.cache_epoch));

            if self.cache_size > CACHE_SIZE_THRESHOLD
                && self.cache.len() > 1
                && let Some((frame_to_remove, _)) =
                    self.cache.iter().min_by_key(|(_, (_, epoch))| *epoch)
            {
                let frame_to_remove = *frame_to_remove;
                let (frame, _) = self.cache.remove(&frame_to_remove).unwrap();
                self.cache_size -= frame.len();
            }

            result
        }
    }

    fn decompress_frame(&mut self, frame_index: usize) -> Vec<u8> {
        let (compressed_offset, compressed_size, decompressed_size) = {
            let frame = &self.frames[frame_index];
            (
                frame.compressed_offset,
                frame.compressed_size,
                frame.uncompressed_size,
            )
        };

        let mut compressed = vec![0u8; compressed_size];
        self.reader
            .seek(std::io::SeekFrom::Start(
                self.data_offset + compressed_offset,
            ))
            .expect("unable to seek to WRAPP frame");
        self.reader
            .read_exact(&mut compressed)
            .expect("unable to read WRAPP frame");

        let mut source = compressed.as_slice();
        self.frame_decoder
            .reset(&mut source)
            .expect("unable to initialize zstd frame decoder");
        self.frame_decoder
            .decode_blocks(&mut source, ruzstd::decoding::BlockDecodingStrategy::All)
            .expect("unable to decode WRAPP frame");
        assert!(
            self.frame_decoder.is_finished(),
            "WRAPP frame was not fully decoded"
        );
        let frame_data = self
            .frame_decoder
            .collect()
            .expect("unable to collect decoded WRAPP frame");
        assert_eq!(
            frame_data.len(),
            decompressed_size,
            "WRAPP frame decompressed to unexpected size"
        );
        frame_data
    }

    fn read_at(&mut self, buf: &mut [u8], offset: u64) -> usize {
        if offset >= self.size {
            return 0;
        }
        let available = min(self.size - offset, buf.len() as u64) as usize;
        if available == 0 {
            return 0;
        }

        let frame_index = self.frames.partition_point(|frame| {
            frame.decompressed_offset + frame.uncompressed_size as u64 <= offset
        });
        let frame = &self.frames[frame_index];
        let relative_offset = (offset - frame.decompressed_offset) as usize;
        self.with_frame(frame_index, |frame| {
            let data = &frame[relative_offset..];
            let to_read = min(data.len(), available);
            buf[..to_read].copy_from_slice(&data[..to_read]);
            to_read
        })
    }

    fn read_at_exact(&mut self, buf: &mut [u8], offset: u64) {
        let mut read = 0;
        while read < buf.len() {
            let frame_read = self.read_at(&mut buf[read..], offset + (read as u64));
            assert!(frame_read > 0, "WRAPP read past end of logical stream");
            read += frame_read;
        }
        debug_assert_eq!(read, buf.len())
    }

    fn read_u64_at(&mut self, offset: u64) -> u64 {
        let mut buf = [0u8; 8];
        self.read_at_exact(&mut buf, offset);
        u64::from_le_bytes(buf)
    }
}
