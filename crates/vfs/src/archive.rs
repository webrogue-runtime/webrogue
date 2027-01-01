use std::{
    fs::File,
    io::{Cursor, Read as _, Write},
    path::Path,
};

use webrogue_wrapp::writer::{WRAPPFileProvider, write_wrapp};

use crate::{
    CONFIG_VFS_PATH, DARK_WINDOW_ICON_VFS_PATH, LIGHT_WINDOW_ICON_VFS_PATH, MAIN_WASM_VFS_PATH,
    VFS, config::Config,
};

pub enum ArchiveWasmAction {
    Keep,
    Omit,
    #[allow(clippy::type_complexity)]
    Modify(Box<dyn Fn(Vec<u8>) -> anyhow::Result<Option<Vec<u8>>>>),
}

impl ArchiveWasmAction {
    fn apply(&self, wasm: Vec<u8>) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(match self {
            ArchiveWasmAction::Keep => Some(wasm),
            ArchiveWasmAction::Omit => None,
            ArchiveWasmAction::Modify(f) => (f)(wasm)?,
        })
    }
}

pub struct ArchiveOptions {
    pub wasm: ArchiveWasmAction,
}

enum ArchiveFile {
    Vfs(String),
    Memory(Vec<u8>),
}

struct ArchiveProvider<'a> {
    vfs: &'a VFS,
    files: Vec<(String, ArchiveFile)>,
}

impl WRAPPFileProvider for ArchiveProvider<'_> {
    fn visit_files(
        &self,
        visitor: &mut dyn FnMut(&str, &mut dyn std::io::Read) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for (path, file) in &self.files {
            match file {
                ArchiveFile::Memory(data) => {
                    let mut reader = Cursor::new(data.as_slice());
                    visitor(path, &mut reader)?;
                }
                ArchiveFile::Vfs(vfs_path) => {
                    let fd = self.vfs.open(vfs_path).map_err(|_| {
                        anyhow::anyhow!("VFS file \"{}\" is gone", vfs_path.as_str())
                    })?;
                    let mut reader = fd
                        .reader()
                        .map_err(|_| anyhow::anyhow!("Unable to open VFS file \"{}\"", vfs_path))?;
                    visitor(path, &mut reader)?;
                }
            }
        }
        Ok(())
    }
}

pub fn archive(vfs: &VFS, output: impl Write, options: ArchiveOptions) -> anyhow::Result<()> {
    let mut paths = vfs.list_all_files();
    // Keep archives reproducible: the underlying VFS may expose entries in hash
    // map order, which changes between processes.
    paths.sort_unstable();
    paths.dedup();

    let mut files = Vec::new();
    for path in paths {
        if path == MAIN_WASM_VFS_PATH {
            let mut wasm = Vec::new();
            vfs.open(&path)
                .map_err(|_| anyhow::anyhow!("VFS file \"{}\" is gone", path))?
                .reader()
                .map_err(|_| anyhow::anyhow!("Unable to create VFS reader"))?
                .read_to_end(&mut wasm)?;
            if let Some(wasm) = options.wasm.apply(wasm)? {
                files.push((path, ArchiveFile::Memory(wasm)));
            };
            continue;
        }

        // Just to uglify your JSON
        if path == CONFIG_VFS_PATH {
            let config: Config = serde_json::from_reader(
                vfs.open(&path)
                    .map_err(|_| anyhow::anyhow!("VFS file \"{}\" is gone", path))?
                    .reader()
                    .map_err(|_| anyhow::anyhow!("Unable to open VFS file \"{}\"", path))?,
            )?;
            files.push((path, ArchiveFile::Memory(serde_json::to_vec(&config)?)));
            continue;
        }

        if path == LIGHT_WINDOW_ICON_VFS_PATH || path == DARK_WINDOW_ICON_VFS_PATH {
            continue;
        }

        files.push((path.clone(), ArchiveFile::Vfs(path)));
    }

    for is_dark in [false, true] {
        if let Some(icon) = vfs.get_window_icon(is_dark) {
            let mut encoded_image = Vec::new();
            image::DynamicImage::ImageRgba8(icon)
                .write_to(Cursor::new(&mut encoded_image), image::ImageFormat::Bmp)?;
            files.push((
                if is_dark {
                    DARK_WINDOW_ICON_VFS_PATH.to_string()
                } else {
                    LIGHT_WINDOW_ICON_VFS_PATH.to_string()
                },
                ArchiveFile::Memory(encoded_image),
            ));
        }
    }

    let provider = ArchiveProvider { vfs, files };
    write_wrapp(output, &provider)
}

pub fn archive_to_file(
    vfs: &VFS,
    path: impl AsRef<Path>,
    options: ArchiveOptions,
) -> anyhow::Result<()> {
    let file = File::create(&path)?;
    let result = archive(vfs, file, options);
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}
