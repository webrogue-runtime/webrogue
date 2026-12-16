use anyhow::Context;
use clap::Args;
use std::{path::PathBuf, thread, time::Duration};
use webrogue_common::GraphicsRequirements;
use webrogue_vfs::{MAIN_WASM_VFS_PATH, VFS};
use webrogue_wasm_processing::validate;

#[derive(Args, Debug, Clone)]
pub struct RunCommand {
    /// Path to WRAPP file or webrogue.json config
    path: PathBuf,
    /// Path to cache config. See https://docs.wasmtime.dev/cli-cache.html
    #[arg(long, value_name = "PATH")]
    cache: Option<PathBuf>,
    /// GDB port. Specifying this option enables guest debugging
    #[arg(long, value_name = "PORT")]
    gdb_port: Option<u16>,
    /// Enable the simulated surface lifecycle, using this interval in seconds.
    #[arg(long, value_name = "SECONDS")]
    surface_lifecycle_simulator: Option<u64>,
    /// Replace mouse events with touch events
    #[arg(long)]
    simulate_touch: bool,
    #[arg(long)]
    optimized: bool,
}

impl RunCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        let cache = self.cache.clone();

        let vfs = VFS::build_from_path(&self.path).with_context(|| {
            anyhow::anyhow!(
                "Unable to build VFS for path \"{}\"",
                self.path.as_os_str().to_string_lossy()
            )
        })?;

        let config = vfs.config().clone();

        let gdb_port = self.gdb_port;
        let optimized = self.optimized;

        let wasm = vfs
            .read_as_vec(MAIN_WASM_VFS_PATH)
            .map_err(|_| anyhow::anyhow!("WASM code is missing"))?;

        let graphics_requirements = validate(
            &wasm,
            config.vulkan_rendering_requirement().to_bool_option(),
            true,
        )?;

        if graphics_requirements.gfx {
            let vulkan_rendering_requirement =
                config.vulkan_rendering_requirement().to_bool_option();

            if self.surface_lifecycle_simulator == Some(0) {
                anyhow::bail!("surface lifecycle simulator interval must be at least one second");
            }

            let mut gfx_builder =
                webrogue_gfx_winit::SimpleWinitBuilder::with_default_event_loop()?
                    .with_simulate_touch(self.simulate_touch)
                    .with_window_icons(webrogue_gfx_winit::WindowIcons {
                        light: vfs.get_window_icon(false),
                        dark: vfs.get_window_icon(true),
                    });

            if let Some(interval_secs) = self.surface_lifecycle_simulator {
                let interval = Duration::from_secs(interval_secs);
                gfx_builder = gfx_builder.with_proxy_callback(move |proxy| {
                    let weak_proxy = proxy.downgrade();
                    drop(proxy);
                    thread::Builder::new()
                        .name("surface-lifecycle-simulator".to_owned())
                        .spawn(move || {
                            loop {
                                thread::sleep(interval);
                                let Some(proxy) = weak_proxy.upgrade() else {
                                    break;
                                };
                                proxy.simulate_destroy_surfaces();
                                drop(proxy);

                                thread::sleep(interval);
                                let Some(proxy) = weak_proxy.upgrade() else {
                                    break;
                                };
                                proxy.simulate_can_create_surfaces();
                                drop(proxy);
                            }
                        })
                        .expect("failed to spawn surface lifecycle simulator");
                });
            }

            gfx_builder.run(
                move |gfx_system| -> anyhow::Result<()> {
                    run_real(
                        cache,
                        vfs,
                        config,
                        gdb_port,
                        optimized,
                        Some(gfx_system),
                        graphics_requirements,
                    )
                },
                vulkan_rendering_requirement,
            )??;
        } else {
            run_real(
                cache,
                vfs,
                config,
                gdb_port,
                optimized,
                None,
                graphics_requirements,
            )?;
        }

        Ok(())
    }
}

fn run_real(
    cache: Option<PathBuf>,
    vfs: VFS,
    config: webrogue_vfs::config::Config,
    gdb_port: Option<u16>,
    optimized: bool,
    gfx_system: Option<webrogue_gfx::System>,
    graphics_requirements: GraphicsRequirements,
) -> Result<(), anyhow::Error> {
    webrogue_wasmtime::block_on_default_executor(async {
        let persistent_path = webrogue_common::wrapp_persistent_dir_path(
            &webrogue_common::persistent_dir(true),
            &config.id,
        );

        let mut runtime =
            webrogue_wasmtime::Runtime::new(vfs, &persistent_path, graphics_requirements);
        if let Some(gfx_system) = gfx_system {
            runtime = runtime.use_gfx(gfx_system);
        }

        let mut runtime = runtime.jit();
        if let Some(cache) = cache.as_ref() {
            runtime.jit_cache_config(cache);
        }
        unsafe {
            // Let it crash. It's just a CLI utility
            runtime.allow_panic();
        }
        if let Some(gdb_port) = gdb_port {
            runtime
                .debug_connection_factory(
                    webrogue_wasmtime::debugger::connection::tokio_tcp_connection(gdb_port),
                )
                .jit_profile(webrogue_wasmtime::JitProfile::Debug);
        }
        if optimized {
            anyhow::ensure!(gdb_port.is_none(), "Can't debug with optimizations");
            runtime.jit_profile(webrogue_wasmtime::JitProfile::FastExecution);
        }

        runtime.run().await
    })
}
