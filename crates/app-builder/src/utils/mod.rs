use std::{
    fs::File,
    num::NonZeroUsize,
    ops::Add,
    path::{Path, PathBuf},
    time::Duration,
};

use webrogue_common::GraphicsRequirements;
use webrogue_vfs::VFS;
use webrogue_wasm_processing::analyze_with_vulkan_requirement;

pub fn copy_dir_recursive(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<()> {
    std::fs::create_dir_all(&dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_recursive(entry.path(), dst.as_ref().join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), dst.as_ref().join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub fn lock_build_dir(build_dir: Option<&Path>, prefix: &str) -> anyhow::Result<(File, PathBuf)> {
    let build_dirs = if let Some(build_dir) = build_dir {
        vec![build_dir.to_path_buf()]
    } else {
        let parallelism =
            std::thread::available_parallelism().unwrap_or(NonZeroUsize::new(1).unwrap());
        let projects_dir = webrogue_common::cli_dir(true).join("projects");
        (0..parallelism.get())
            .map(|i| projects_dir.join(format!("{}_{}", prefix, i)))
            .collect()
    };

    let mut sleep_interval = Duration::ZERO;

    loop {
        for build_dir in &build_dirs {
            let project_dir = build_dir.join("project");
            if !project_dir.exists() {
                std::fs::create_dir_all(&project_dir)?;
            }
            let gitignore_path = build_dir.join(".gitignore");
            if !gitignore_path.exists() {
                std::fs::write(gitignore_path, "*\n")?;
            }
            let wrlock_path = build_dir.join(".wrlock");
            let wrlock_file = File::create(&wrlock_path)?;

            if wrlock_file.try_lock().is_ok() {
                return Ok((wrlock_file, project_dir));
            }
            if build_dirs.len() == 1 {
                wrlock_file.lock()?;
                return Ok((wrlock_file, project_dir));
            }
        }

        sleep_interval = sleep_interval.add(Duration::from_secs(1));

        std::thread::sleep(sleep_interval);
    }
}

pub fn process_wasm(
    vfs: &VFS,
    vulkan_supported: bool,
) -> anyhow::Result<(Vec<u8>, GraphicsRequirements, Option<bool>)> {
    let mut component = webrogue_object_compiler::extract_unprocessed_wasm(vfs)?;

    if !vfs.is_wrapp() {
        let tmp_file_1 = tempfile::NamedTempFile::new()?;
        let tmp_file_2 = tempfile::NamedTempFile::new()?;
        component = webrogue_wasm_processing::optimize(
            &component,
            tmp_file_1.path(),
            tmp_file_2.path(),
        )?
        .unwrap_or_else(|| {
            webrogue_cli_goodies::warning(
                "optimization is skipped because `wasm-opt` feature is disabled at compile time",
            );
            component
        });
    }

    let component = webrogue_wasm_processing::compose(component)?;

    let (graphics_requirements, vulkan_requirement) = analyze_with_vulkan_requirement(
        &component,
        vfs.config().vulkan_rendering_requirement().to_bool_option(),
        vulkan_supported,
    )?;
    Ok((component, graphics_requirements, vulkan_requirement))
}
