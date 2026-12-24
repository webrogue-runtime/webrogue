use std::{
    cmp::min,
    collections::BTreeMap,
    io::{Read, Write},
};

use crate::{FOOTER_SIZE, FRAME_SIZE, HEADER_SIZE, MAGIC, VERSION};

const COMPRESSION_LEVEL: i32 = 5;

pub trait WRAPPFileProvider {
    fn visit_files(
        &self,
        visitor: &mut dyn FnMut(&str, &mut dyn Read) -> anyhow::Result<()>,
    ) -> anyhow::Result<()>;
}

struct FrameEntry {
    compressed_offset: u64,
    compressed_size: u64,
    decompressed_size: u64,
}

struct FrameStreamWriter<W: Write> {
    writer: W,
    cctx: zstd_safe::CCtx<'static>,
    frames: Vec<FrameEntry>,
    buffer: Vec<u8>,
    compressed_size: u64,
    logical_size: u64,
}

impl<W: Write> FrameStreamWriter<W> {
    fn new(writer: W) -> Self {
        Self {
            writer,
            cctx: zstd_safe::CCtx::default(),
            frames: Vec::new(),
            buffer: Vec::with_capacity(FRAME_SIZE),
            compressed_size: 0,
            logical_size: 0,
        }
    }

    fn logical_size(&self) -> u64 {
        self.logical_size
    }

    fn write(&mut self, mut data: &[u8]) -> anyhow::Result<()> {
        while !data.is_empty() {
            let remaining = FRAME_SIZE - self.buffer.len();
            let take = min(remaining, data.len());
            self.buffer.extend_from_slice(&data[..take]);
            data = &data[take..];
            self.logical_size += take as u64;
            if self.buffer.len() == FRAME_SIZE {
                self.flush_frame()?;
            }
        }
        Ok(())
    }

    fn write_u64(&mut self, num: u64) -> anyhow::Result<()> {
        self.write(&num.to_le_bytes())
    }

    fn flush_frame(&mut self) -> anyhow::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }

        let mut compressed = Vec::with_capacity(zstd_safe::compress_bound(self.buffer.len()));
        let compressed_size = self
            .cctx
            .compress(&mut compressed, &self.buffer, COMPRESSION_LEVEL)
            .map_err(|code| {
                anyhow::anyhow!(
                    "zstd compression failed: {}",
                    zstd_safe::get_error_name(code)
                )
            })?;
        compressed.truncate(compressed_size);

        let compressed_offset = self.compressed_size;
        let compressed_size = compressed.len() as u64;
        let decompressed_size = self.buffer.len() as u64;

        self.writer.write_all(&compressed)?;
        self.frames.push(FrameEntry {
            compressed_offset,
            compressed_size,
            decompressed_size,
        });
        self.compressed_size += compressed_size;
        self.buffer.clear();

        Ok(())
    }

    fn finish(mut self) -> anyhow::Result<(W, Vec<FrameEntry>, u64)> {
        self.flush_frame()?;
        Ok((self.writer, self.frames, self.compressed_size))
    }
}

pub fn write_wrapp<W: Write>(mut writer: W, files: &impl WRAPPFileProvider) -> anyhow::Result<()> {
    writer.write_all(MAGIC)?;
    writer.write_all(&VERSION.to_le_bytes())?;

    let mut stream = FrameStreamWriter::new(writer);
    let mut file_index = BTreeMap::new();

    files.visit_files(&mut |path, file| {
        anyhow::ensure!(!file_index.contains_key(path));

        let mut read_buffer = [0u8; 4096];
        let offset = stream.logical_size();
        let mut file_size = 0u64;
        loop {
            let len = file.read(&mut read_buffer)?;
            if len == 0 {
                break;
            }
            stream.write(&read_buffer[..len])?;
            file_size += len as u64;
        }
        file_index.insert(path.to_string(), (offset, file_size));
        Ok(())
    })?;

    let index_table_offset = stream.logical_size();
    let mut index_table_count = 0u64;
    for (path, (offset, size)) in &file_index {
        stream.write_u64(*offset)?;
        stream.write_u64(*size)?;
        let path_bytes = path.as_bytes();
        stream.write_u64(path_bytes.len() as u64)?;
        stream.write(path_bytes)?;
        index_table_count += 1;
    }
    stream.write_u64(index_table_offset)?;
    stream.write_u64(index_table_count)?;

    let (mut writer, frames, data_size) = stream.finish()?;

    for frame in &frames {
        writer.write_all(&frame.compressed_offset.to_le_bytes())?;
        writer.write_all(&frame.compressed_size.to_le_bytes())?;
        writer.write_all(&frame.decompressed_size.to_le_bytes())?;
    }

    writer.write_all(&data_size.to_le_bytes())?;
    writer.write_all(&(frames.len() as u64).to_le_bytes())?;
    debug_assert_eq!(2 * std::mem::size_of::<u64>() as u64, FOOTER_SIZE);

    Ok(())
}
