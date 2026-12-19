use std::path::{Path, PathBuf};
#[cfg(feature = "aot")]
mod aot;
#[cfg(feature = "aot")]
pub use aot::*;
#[cfg(feature = "jit")]
mod jit;
#[cfg(feature = "jit")]
pub use jit::*;

use wasmtime::component::Component;
use wasmtime::error::Context;
use wasmtime_wasi::p3::bindings::Command;
use webrogue_common::GraphicsRequirements;
#[cfg(feature = "webgpu")]
use webrogue_gfx::webgpu::{
    Global as WGPUGlobal, InstanceDescriptor as WGPUInstanceDescriptor, WasiWebGpuOptions,
};
use webrogue_vfs::VFS;

use crate::state::State;
use crate::wasi_clocks::{self, WasiClocks};

pub struct Runtime {
    #[cfg(feature = "gfx")]
    gfx_system: Option<webrogue_gfx::System>,
    graphics_requirements: GraphicsRequirements,
    vfs: VFS,
    persistent_dir: PathBuf,
    #[cfg(feature = "debug")]
    debug_connection_factory: Option<webrogue_debugger::connection::BoxedConnectionFactory>,
    #[cfg(feature = "pulley")]
    pulley: bool,
}

impl Runtime {
    pub fn new(
        vfs: VFS,
        persistent_dir: &Path,
        graphics_requirements: GraphicsRequirements,
    ) -> Self {
        Runtime {
            #[cfg(feature = "gfx")]
            gfx_system: None,
            graphics_requirements,
            vfs,
            persistent_dir: persistent_dir.to_path_buf(),
            #[cfg(feature = "debug")]
            debug_connection_factory: None,
            #[cfg(feature = "pulley")]
            pulley: false,
        }
    }

    #[cfg(feature = "gfx")]
    pub fn use_gfx(mut self, gfx_system: webrogue_gfx::System) -> Self {
        self.gfx_system = Some(gfx_system);
        self
    }

    #[cfg(feature = "pulley")]
    pub fn use_pulley(mut self) -> Self {
        self.pulley = true;
        self
    }

    #[cfg(feature = "jit")]
    pub fn jit(self) -> jit::JitRuntime {
        jit::JitRuntime::new(self)
    }

    #[cfg(feature = "aot")]
    pub fn aot(self) -> aot::AotRuntime {
        aot::AotRuntime::new(self)
    }
}

#[cfg(feature = "pulley")]
fn apply_pulley_target(config: &mut wasmtime::Config) {
    config
        .target(cfg_select! {
            all(target_endian = "little", target_pointer_width = "32") => "pulley32",
            all(target_endian = "little", target_pointer_width = "64") => "pulley64",
            all(target_endian = "big", target_pointer_width = "32") => "pulley32be",
            all(target_endian = "big", target_pointer_width = "64") => "pulley64be",
        })
        .unwrap();
}

async fn run_component(
    runtime: Runtime,
    engine: wasmtime::Engine,
    component: Component,
) -> anyhow::Result<()> {
    let wrapp_config = runtime.vfs.config();
    let mut linker = wasmtime::component::Linker::new(&engine);
    wasmtime_wasi::p3::add_to_linker(&mut linker)?;
    wasi_clocks::add_to_linker(&mut linker)?;
    webrogue_vfs::add_to_linker(&mut linker)?;
    if runtime.graphics_requirements.gfx {
        #[cfg(feature = "gfx")]
        if runtime.gfx_system.is_some() {
            webrogue_gfx::add_to_linker(&mut linker, runtime.graphics_requirements.webgpu)?;
        } else {
            anyhow::bail!("Graphics support is required but runtime.gfx_system is not supplied")
        }
        #[cfg(not(feature = "gfx"))]
        anyhow::bail!("Graphics support is required but disabled at compile time")
    }

    let mut wasi_ctx_builder = wasmtime_wasi::WasiCtx::builder();

    wasi_ctx_builder
        .inherit_stdout()
        .inherit_stderr()
        .allow_tcp(true)
        .allow_udp(true)
        .allow_ip_name_lookup(true)
        .inherit_network();

    for persistent in wrapp_config
        .filesystem
        .clone()
        .map_or_else(Vec::new, |config| config.persistent.unwrap_or_default())
    {
        let host_path = runtime.persistent_dir.join(&persistent.name);
        if !host_path.exists() {
            std::fs::create_dir_all(&host_path).with_context(|| {
                anyhow::anyhow!(
                    "Unable to create persistent directory for \"{}\" to mount at \"{}\"",
                    persistent.name,
                    persistent.mapped_path
                )
            })?;
        }
        wasi_ctx_builder
            .preopened_dir(
                host_path,
                format!("/{}", persistent.mapped_path),
                wasmtime_wasi::FsPerms::ReadWrite,
            )
            .with_context(|| {
                anyhow::anyhow!(
                    "Unable mount persistent directory \"{}\" at path \"{}\"",
                    persistent.name,
                    persistent.mapped_path
                )
            })?;
    }

    // wasi_ctx_builder.virt_preopened_dir(
    //     Arc::new(
    //         runtime
    //             .vfs
    //             .open(RESOURCES_ROOT_VFS_PATH)
    //             .map_err(|_| anyhow::anyhow!("An error occurred while opening VFS root"))?,
    //     ),
    //     "/",
    // )?;

    if let Some(env) = &wrapp_config.env {
        for env in env {
            wasi_ctx_builder.env(env.0, env.1);
        }
    }

    if let Some(args) = &wrapp_config.args {
        for arg in args {
            wasi_ctx_builder.arg(arg);
        }
    }

    #[cfg(feature = "webgpu")]
    let (webgpu_instance, webgpu_options, webgpu_poll_notifier) =
        if runtime.graphics_requirements.webgpu {
            let webgpu_instance = std::sync::Arc::new(WGPUGlobal::new(
                "webrogue",
                WGPUInstanceDescriptor::new_without_display_handle_from_env(),
                None,
            ));
            (
                Some(webgpu_instance.clone()),
                Some(WasiWebGpuOptions::default()),
                Some(
                    webrogue_gfx::webgpu::spawn_poll_devices_thread(
                        webgpu_instance,
                        webrogue_gfx::webgpu::PollDevicesConfig {
                            interval: std::time::Duration::from_nanos(10000),
                        },
                    )?
                    .0,
                ),
            )
        } else {
            (None, None, None)
        };

    let state = State {
        #[cfg(feature = "gfx")]
        gfx: runtime.gfx_system,
        wasi_ctx: wasi_ctx_builder.build(),
        resource_table: wasmtime_wasi::ResourceTable::new(),
        vfs: runtime.vfs.clone(),
        wasi_clocks: WasiClocks::new(),
        #[cfg(feature = "webgpu")]
        webgpu_instance,
        #[cfg(feature = "webgpu")]
        webgpu_options,
        #[cfg(feature = "webgpu")]
        webgpu_poll_notifier,
    };
    let mut store = wasmtime::Store::new(&engine, state);

    #[cfg(feature = "gfx")]
    if runtime.graphics_requirements.vulkan {
        #[cfg(not(target_os = "windows"))]
        unsafe {
            use wasmtime::unix::StoreExt;

            store.set_signal_handler(move |signum, siginfo, _| {
                let Some(addr) = webrogue_gfx::shadow_blob::get_segfault_addr(signum, siginfo)
                else {
                    return false;
                };
                webrogue_gfx::shadow_blob::handle_segfault(addr)
            });
        }
        #[cfg(target_os = "windows")]
        unsafe {
            use wasmtime::windows::StoreExt;

            store.set_signal_handler(move |exception_info| {
                let Some(addr) = webrogue_gfx::shadow_blob::get_segfault_addr(exception_info)
                else {
                    return false;
                };
                webrogue_gfx::shadow_blob::handle_segfault(addr)
            });
        }
    }

    #[cfg(feature = "debug")]
    let is_debug = runtime.debug_connection_factory.is_some();

    async fn run_with_command(
        store: &mut wasmtime::Store<State>,
        command: Command,
        #[cfg(feature = "debug")] is_debug: bool,
    ) -> anyhow::Result<()> {
        #[cfg(feature = "debug")]
        if is_debug {
            store.edit_breakpoints(|breakpoints| breakpoints.single_step(true))?;
            // if let Some(mut breakpoints) = store.edit_breakpoints() {
            //     breakpoints.single_step(true)?;
            // }
        }
        // Not works b738a89287bb78e51c06ac9624014bbda3c1429f
        // Works 3e0ee3fbfdd88d06c3f8c169168fe0d3b0c0096d

        let program_result = store
            .run_concurrent(async |accessor| command.wasi_cli_run().call_run(accessor).await)
            .await??;
        let _ = program_result;
        anyhow::Ok(())
    }

    #[cfg(feature = "debug")]
    if let Some(debug_connection_factory) = runtime.debug_connection_factory {
        store.set_epoch_deadline(1);
        let command = Command::instantiate_async(&mut store, &component, &linker)
            .await
            .context("Unable to instantiate command")?;
        store.set_epoch_deadline(1);
        webrogue_debugger::debug(store, debug_connection_factory, move |store| {
            Box::pin(run_with_command(store, command, is_debug))
        })
        .await?;
    } else {
        let command = Command::instantiate_async(&mut store, &component, &linker)
            .await
            .context("Unable to instantiate command")?;
        run_with_command(&mut store, command, is_debug).await?;
    };
    #[cfg(not(feature = "debug"))]
    {
        let command = Command::instantiate_async(&mut store, &component, &linker)
            .await
            .context("Unable to instantiate command")?;
        run_with_command(&mut store, command).await?;
    }
    Ok(())
}
