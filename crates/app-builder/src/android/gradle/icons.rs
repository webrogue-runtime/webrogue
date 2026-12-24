use std::path::Path;

use webrogue_cli_goodies::{SpinnerType, step};
use webrogue_vfs::VFS;

pub fn build(
    build_dir: &Path,
    vfs: &VFS,
    old_stamp: Option<&webrogue_icons::IconsData>,
) -> anyhow::Result<webrogue_icons::IconsData> {
    let new_stamp = webrogue_icons::IconsData::from_vfs(vfs)?;
    if old_stamp != Some(&new_stamp) {
        step("Generating icons".to_owned(), SpinnerType::Resize, |_| {
            webrogue_icons::android::generate_icons(build_dir, &new_stamp)
        })?;
    }
    Ok(new_stamp)
}
