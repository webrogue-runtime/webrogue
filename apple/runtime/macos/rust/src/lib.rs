use std::path::PathBuf;

fn main(wrapp_path: String, persistent_path: String) -> anyhow::Result<()> {
    let vfs = webrogue_vfs::VFS::build_from_path(&wrapp_path)?;
    let vulkan_rendering_requirement = if webrogue_gfx::IS_VULKAN_ENABLED {
        vfs.config().vulkan_rendering_requirement().to_bool_option()
    } else {
        Some(false)
    };
    let persistent_path = PathBuf::from(persistent_path);
    let graphics_requirements = webrogue_wasmtime::GraphicsRequirements {
        gfx: true,
        webgpu: true,
        vulkan: webrogue_gfx::IS_VULKAN_ENABLED,
        software_rendering: true,
    };

    webrogue_gfx_winit::SimpleWinitBuilder::with_default_event_loop()?.run(
        move |gfx_system| {
            webrogue_wasmtime::block_on_default_executor(async move {
                #[cfg(feature = "runner")]
                return webrogue_wasmtime::Runtime::new(
                    vfs,
                    &persistent_path,
                    graphics_requirements,
                )
                .use_gfx(gfx_system)
                .aot()
                .run()
                .await;
                #[cfg(feature = "runtime")]
                return webrogue_wasmtime::Runtime::new(
                    vfs,
                    &persistent_path,
                    graphics_requirements,
                )
                .use_gfx(gfx_system)
                .jit()
                .run()
                .await;
                #[cfg(all(not(feature = "runner"), not(feature = "runtime")))]
                {
                    let _ = gfx_system;
                    let _ = vfs;
                    let _ = persistent_path;
                    let _ = graphics_requirements;
                    Ok(())
                }
            })
        },
        vulkan_rendering_requirement,
    )?
}

#[allow(clippy::missing_safety_doc)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn webrogue_macos_main(wrapp_path: *const i8, persistent_path: *const i8) {
    let wrapp_path = unsafe { std::ffi::CStr::from_ptr(wrapp_path as *const _) }
        .to_str()
        .unwrap()
        .to_owned();

    let persistent_path = unsafe { std::ffi::CStr::from_ptr(persistent_path as *const _) }
        .to_str()
        .unwrap()
        .to_owned();

    match main(wrapp_path, persistent_path) {
        Ok(_) => {}
        Err(e) => println!("{}", e),
    };
}
