use webrogue_vfs::{MAIN_WASM_VFS_PATH, VFS};

pub fn extract_wasm(vfs: &VFS) -> anyhow::Result<Vec<u8>> {
    let component = vfs
        .read_as_vec(MAIN_WASM_VFS_PATH)
        .map_err(|_| anyhow::anyhow!("Unable to read WebAssembly code"))?;
    let component = webrogue_wasm_processing::compose(component)?;
    Ok(component)
}
