#[cfg(windows)]
#[unsafe(no_mangle)]
extern "C" fn webrogue_aot_windows() {
    use std::io::{Read, Seek};
    use webrogue_common::RangeReader;
    use windows::{
        Win32::{
            System::Console::GetConsoleWindow,
            UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
        },
        core::PCWSTR,
    };

    let result = (|| {
        let mut current_file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let file_size = current_file.seek(std::io::SeekFrom::End(0)).unwrap();
        let mut wrapp_size_bytes = [0u8; 8];
        current_file.seek(std::io::SeekFrom::End(-8)).unwrap();
        current_file.read_exact(&mut wrapp_size_bytes).unwrap();
        let wrapp_size = u64::from_le_bytes(wrapp_size_bytes);

        let vfs = webrogue_vfs::VFS::build_from_wrapp_blob(Box::new(RangeReader::new(
            current_file,
            file_size - wrapp_size - 8,
            wrapp_size,
        )))?;

        let config = vfs.config().clone();

        let persistent_path = webrogue_common::aot_persistent_dir_path(None, &config.id);

        run(vfs, config, persistent_path)?;

        anyhow::Ok(())
    })();

    if let Err(error) = result {
        if unsafe { GetConsoleWindow() }.is_invalid() {
            let mut title = "Error".encode_utf16().collect::<Vec<_>>();
            title.push(0);
            let mut message = format!("{:#}", error)
                .to_string()
                .trim()
                .encode_utf16()
                .collect::<Vec<_>>();

            message.push(0);

            unsafe {
                MessageBoxW(
                    None,
                    PCWSTR(message.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_ICONERROR,
                )
            };
        } else {
            eprintln!("{:#}", error);
        }
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "C" fn webrogue_aot_linux() {
    let result = || -> anyhow::Result<()> {
        use std::{io::Seek, os::unix::fs::FileExt};

        use webrogue_common::RangeReader;

        let mut current_file = std::fs::File::open(std::env::current_exe()?)?;
        let file_size = current_file.seek(std::io::SeekFrom::End(0))?;
        let mut wrapp_size_bytes = [0u8; 8];
        current_file.read_exact_at(&mut wrapp_size_bytes, file_size - 8)?;
        let wrapp_size = u64::from_le_bytes(wrapp_size_bytes);

        let vfs = webrogue_vfs::VFS::build_from_wrapp_blob(Box::new(RangeReader::new(
            current_file,
            file_size - wrapp_size - 8,
            wrapp_size,
        )))?;

        let config = vfs.config().clone();

        let persistent_path = webrogue_common::aot_persistent_dir_path(None, &config.id);

        run(vfs, config, persistent_path)?;

        Ok(())
    }();
    if let Err(err) = result {
        eprintln!("{err:?}");
        std::process::exit(1);
    }
}

#[cfg(any(target_os = "linux", windows))]
fn run(
    vfs: webrogue_vfs::VFS,
    config: webrogue_vfs::config::Config,
    persistent_path: std::path::PathBuf,
) -> Result<(), anyhow::Error> {
    if config.any_rendering_requirement() {
        #[cfg(feature = "gfx")]
        webrogue_gfx_winit::SimpleWinitBuilder::with_default_event_loop()?
            .with_window_icons(webrogue_gfx_winit::WindowIcons {
                light: vfs.get_window_icon(false),
                dark: vfs.get_window_icon(true),
            })
            .run(
                move |gfx_system| {
                    webrogue_wasmtime::block_on_default_executor(
                        webrogue_wasmtime::Runtime::new(vfs, &persistent_path)
                            .use_gfx(gfx_system)
                            .aot()
                            .run(),
                    )
                },
                config.vulkan_rendering_requirement().to_bool_option(),
            )??;

        #[cfg(not(feature = "gfx"))]
        unreachable!("Rendering is requested in config but disabled at compile time")
    } else {
        webrogue_wasmtime::block_on_default_executor(
            webrogue_wasmtime::Runtime::new(vfs, &persistent_path)
                .aot()
                .run(),
        )?;
    }

    Ok(())
}

#[cfg(all(not(feature = "gfx"), feature = "vulkan"))]
compile_error!("\"vulkan\" feature enabled without \"gfx\"");
