mod event_sink;
pub mod events;
mod interface;
#[cfg(feature = "vulkan")]
mod vulkan_entry;
#[cfg(feature = "wasmtime")]
mod wasmtime;

pub use event_sink::{EventSink, EventStream};
pub use interface::{AbstractSystem, AbstractWindow, SurfaceKind, System, Window};
#[cfg(feature = "vulkan")]
pub use vulkan_entry::load_vulkan_entry;
#[cfg(feature = "wasmtime")]
pub use wasmtime::{GFXCtxView, GFXView, add_to_linker};

#[cfg(all(feature = "wasmtime", feature = "vulkan"))]
pub mod shadow_blob {
    pub use webrogue_virgl::shadow_blob::{
        external_signal_handler_installed, get_segfault_addr, handle_segfault,
    };
}

#[cfg(all(feature = "wasmtime", not(feature = "vulkan")))]
pub mod shadow_blob {
    pub fn external_signal_handler_installed() {}

    pub fn handle_segfault(_segfault_addr: *const ()) -> bool {
        false
    }

    /// # Safety
    ///
    /// This stub does not dereference any pointers and always returns `None`.
    #[cfg(not(target_os = "windows"))]
    pub unsafe fn get_segfault_addr<Signum, Siginfo>(
        _signum: Signum,
        _siginfo: Siginfo,
    ) -> Option<*const ()> {
        None
    }

    /// # Safety
    ///
    /// This stub does not dereference any pointers and always returns `None`.
    #[cfg(target_os = "windows")]
    pub unsafe fn get_segfault_addr<ExceptionInfo>(
        _exception_info: ExceptionInfo,
    ) -> Option<*const ()> {
        None
    }
}

pub const IS_VULKAN_ENABLED: bool = cfg!(feature = "vulkan");

#[cfg(feature = "vulkan")]
pub mod virgl {
    pub use webrogue_virgl::{ContextContainer, Renderer, SystemProxy};
}

#[cfg(feature = "webgpu")]
pub mod webgpu {
    pub use wasi_webgpu_wasmtime::{
        MpscPollNotifier, PollDevicesConfig, WasiWebGpuCtx, WasiWebGpuCtxView, WasiWebGpuOptions,
        spawn_poll_devices_thread,
    };
    pub use wgpu_core::instance::Instance;
    pub use wgpu_types::InstanceDescriptor;
}
