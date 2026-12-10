use webrogue_vfs::{MAIN_WASM_VFS_PATH, VFS};

pub fn extract_unprocessed_wasm(vfs: &VFS) -> anyhow::Result<Vec<u8>> {
    vfs.read_as_vec(MAIN_WASM_VFS_PATH)
        .map_err(|_| anyhow::anyhow!("Unable to read WebAssembly code"))
}

pub fn extract_composed_wasm(vfs: &VFS) -> anyhow::Result<Vec<u8>> {
    let component = extract_unprocessed_wasm(vfs)?;
    let component = webrogue_wasm_processing::compose(component)?;
    Ok(component)
}
