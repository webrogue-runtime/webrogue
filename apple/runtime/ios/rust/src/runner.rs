use std::{path::PathBuf, str::FromStr};

fn main(wrapp_path: String, persistent_path: String) -> anyhow::Result<()> {
    let vfs = webrogue_vfs::VFS::build_from_path(&PathBuf::from_str(&wrapp_path)?)?;
    let persistent_dir = PathBuf::from_str(&persistent_path)?;
    let config = vfs.config();
    let vulkan_rendering_requirement = if webrogue_gfx::IS_VULKAN_ENABLED {
        config.vulkan_rendering_requirement().to_bool_option()
    } else {
        Some(false)
    };

    webrogue_gfx_winit::SimpleWinitBuilder::with_default_event_loop()?.run(
        move |gfx_system| {
            webrogue_wasmtime::block_on_default_executor(
                webrogue_wasmtime::Runtime::new(
                    vfs,
                    &persistent_dir,
                    webrogue_wasmtime::GraphicsRequirements {
                        gfx: true,
                        webgpu: true,
                        vulkan: webrogue_gfx::IS_VULKAN_ENABLED,
                        software_rendering: true,
                    },
                )
                .use_gfx(gfx_system)
                .aot()
                .run(),
            )
        },
        vulkan_rendering_requirement,
    )?
}

#[allow(clippy::missing_safety_doc)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn webrogue_ios_rs_main_runner(
    wrapp_path: *const i8,
    persistent_path: *const i8,
) -> *const std::ffi::c_char {
    let wrapp_path = unsafe { std::ffi::CStr::from_ptr(wrapp_path as *const _) }
        .to_str()
        .unwrap()
        .to_owned();

    let persistent_path = unsafe { std::ffi::CStr::from_ptr(persistent_path as *const _) }
        .to_str()
        .unwrap()
        .to_owned();

    let error = match main(wrapp_path, persistent_path) {
        Ok(_) => std::ffi::CString::from_str(
            "Webrogue application finished it's execution. It must not happen on ios.",
        )
        .unwrap(),
        Err(e) => {
            eprintln!("webrogue iOS runner failed: {e:#}");
            std::ffi::CString::from_str(&format!("{}", e)).unwrap()
        }
    };
    let error = Box::new(error);

    let result = error.as_ptr();
    Box::leak(error);
    result
}
