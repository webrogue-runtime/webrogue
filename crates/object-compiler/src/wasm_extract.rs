use webrogue_vfs::{MAIN_WASM_VFS_PATH, VFS};

pub fn extract_wasm(wrapp_file_path: &std::path::Path) -> anyhow::Result<Vec<u8>> {
    let vfs = VFS::build_from_path(wrapp_file_path)?;

    let component = vfs
        .read_as_vec(MAIN_WASM_VFS_PATH)
        .map_err(|_| anyhow::anyhow!("Unable to read WebAssembly code"))?;
    let component = webrogue_wasm_processing::compose(component)?;
    Ok(component)
}
