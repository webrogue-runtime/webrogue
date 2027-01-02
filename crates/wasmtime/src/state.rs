use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};
#[cfg(feature = "webgpu")]
use webrogue_gfx::webgpu::{
    Instance as WGPUInstance, WasiWebGpuCtx, WasiWebGpuCtxView, WasiWebGpuOptions,
};
#[cfg(feature = "gfx")]
use webrogue_gfx::{GFXCtxView, GFXView};
use webrogue_vfs::{VFS, VFSCtxView, VFSView};

use crate::wasi_clocks::{WasiClocks, WasiClocksCtxView, WasiClocksView};

pub struct State {
    pub wasi_ctx: WasiCtx,
    #[cfg(feature = "gfx")]
    pub gfx: Option<webrogue_gfx::System>,
    pub resource_table: ResourceTable,
    pub vfs: VFS,
    pub wasi_clocks: WasiClocks,
    #[cfg(feature = "webgpu")]
    pub webgpu_instance: Option<std::sync::Arc<WGPUInstance>>,
    #[cfg(feature = "webgpu")]
    pub webgpu_options: Option<WasiWebGpuOptions>,
    #[cfg(feature = "webgpu")]
    pub webgpu_poll_notifier: Option<webrogue_gfx::webgpu::MpscPollNotifier>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi_ctx,
            table: &mut self.resource_table,
        }
    }
}

#[cfg(feature = "gfx")]
impl GFXView for State {
    fn gfx_ctx(&mut self) -> GFXCtxView<'_> {
        GFXCtxView {
            ctx: self.gfx.as_mut().expect("gfx must be Some"),
            table: &mut self.resource_table,
        }
    }
}

#[cfg(feature = "webgpu")]
impl WasiWebGpuCtxView for State {
    fn webgpu_ctx(&mut self) -> WasiWebGpuCtx<'_> {
        WasiWebGpuCtx {
            instance: self
                .webgpu_instance
                .as_mut()
                .expect("webgpu_instance must be Some"),
            table: &mut self.resource_table,
            options: self
                .webgpu_options
                .as_mut()
                .expect("webgpu_options must be Some"),
            poll_notifier: self
                .webgpu_poll_notifier
                .as_mut()
                .expect("webgpu_poll_notifier must be Some"),
        }
    }
}

impl VFSView for State {
    fn gfx_ctx(&mut self) -> VFSCtxView<'_> {
        VFSCtxView {
            ctx: &mut self.vfs,
            table: &mut self.resource_table,
        }
    }
}

impl WasiClocksView for State {
    fn gfx_ctx(&mut self) -> WasiClocksCtxView<'_> {
        WasiClocksCtxView {
            ctx: &mut self.wasi_clocks,
        }
    }
}
