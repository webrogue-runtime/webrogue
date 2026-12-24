mod reader;
pub use reader::*;

#[cfg(feature = "write")]
pub mod writer;
#[cfg(feature = "write")]
pub use writer::*;

mod magic;
pub use magic::*;

const MAGIC: &[u8; 6] = b"WRAPP\0";
const VERSION: u32 = 1;
const HEADER_SIZE: u64 = MAGIC.len() as u64 + 4;
const FRAME_TABLE_ENTRY_SIZE: u64 = 24;
const FOOTER_SIZE: u64 = 16;
const FRAME_SIZE: usize = 256 * 1024;

#[cfg(all(test, feature = "write"))]
mod tests {
    use std::io::{Cursor, Read};

    use crate::{
        FRAME_SIZE, WRAPPReader,
        writer::{WRAPPFileProvider, write_wrapp},
    };

    struct MemoryFiles(Vec<(String, Vec<u8>)>);

    impl WRAPPFileProvider for MemoryFiles {
        fn visit_files(
            &self,
            visitor: &mut dyn FnMut(&str, &mut dyn Read) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            for (path, data) in &self.0 {
                let mut reader = Cursor::new(data.as_slice());
                visitor(path, &mut reader)?;
            }
            Ok(())
        }
    }

    #[test]
    fn round_trip_with_multiple_frames() {
        let mut files = Vec::new();
        for file_index in 0..32 {
            let mut data = Vec::new();
            for line in 0..256 {
                data.extend_from_slice(
                    format!(
                        "sample file {file_index} line {line}: the quick brown fox jumps over the lazy dog\n"
                    )
                    .as_bytes(),
                );
            }
            files.push((format!("dir/file-{file_index:02}.txt"), data));
        }
        let large: Vec<u8> = (0..FRAME_SIZE * 2 + 12345)
            .map(|index| (index % 251) as u8)
            .collect();
        files.push(("large.bin".to_string(), large));

        let mut wrapp = Vec::new();
        write_wrapp(&mut wrapp, &MemoryFiles(files.clone())).unwrap();

        let mut reader = WRAPPReader::new(Box::new(Cursor::new(wrapp))).unwrap();
        for (path, expected) in files {
            let file = reader.open(&path).unwrap();
            assert_eq!(file.size(), expected.len() as u64);
            let mut actual = vec![0u8; expected.len()];
            let mut offset = 0;
            while offset < actual.len() {
                let read = reader.read_at(&mut actual[offset..], offset as u64, &file);
                assert!(read > 0);
                offset += read;
            }
            assert_eq!(actual, expected);
        }
    }
}
