#[cfg(feature = "cache")]
use std::path::{Path, PathBuf};

use crate::{Runtime, runtime::run_component};

pub struct JitRuntime {
    base: Runtime,
    #[cfg(feature = "cache")]
    jit_cache_config: Option<PathBuf>,
    jit_profile: JitProfile,
    is_panic_allowed: bool,
}

impl JitRuntime {
    pub(crate) fn new(base: Runtime) -> Self {
        Self {
            base,
            #[cfg(feature = "cache")]
            jit_cache_config: None,
            jit_profile: JitProfile::FastCompilation,
            is_panic_allowed: false,
        }
    }

    pub fn jit_profile(&mut self, value: JitProfile) -> &mut Self {
        self.jit_profile = value;
        self
    }

    #[cfg(feature = "cache")]
    pub fn jit_cache_config(&mut self, value: &Path) -> &mut Self {
        self.jit_cache_config = Some(value.to_path_buf());
        self
    }

    /// Allows guest panics to unwind out of the Wasm execution instead of
    /// aborting the process.
    ///
    /// # Safety
    ///
    /// Enabling this disables epoch-based interruption, and guest panics are
    /// allowed to unwind across the Wasm boundary. The caller must ensure the
    /// panic is caught where unwinding is sound and that the runtime is not
    /// reused after such an unwind.
    pub unsafe fn allow_panic(&mut self) -> &mut Self {
        self.is_panic_allowed = true;
        self
    }

    #[cfg(feature = "debug")]
    pub fn debug_connection_factory(
        &mut self,
        value: webrogue_debugger::connection::BoxedConnectionFactory,
    ) -> &mut Self {
        self.base.debug_connection_factory = Some(value);
        self
    }

    pub async fn run(self) -> anyhow::Result<()> {
        use std::io::Read as _;

        use wasmtime::Inlining;
        use webrogue_vfs::MAIN_WASM_VFS_PATH;

        let mut config = webrogue_wasmtime_common::base_config();

        #[cfg(feature = "pulley")]
        if self.base.pulley {
            crate::runtime::apply_pulley_target(&mut config);
        }

        config
            .wasm_backtrace_details(wasmtime::WasmBacktraceDetails::Enable)
            .debug_info(false);

        #[cfg(feature = "cache")]
        if let Some(cache_config) = self.jit_cache_config {
            let cache_config = if cache_config.is_absolute() {
                cache_config
            } else {
                std::path::absolute(cache_config)?
            };
            std::fs::create_dir_all(&cache_config)?;
            let mut cache = wasmtime::CacheConfig::new();
            cache.with_directory(&cache_config);
            config.cache(Some(wasmtime::Cache::new(cache)?));
            // TODO config.enable_incremental_compilation(cache_store)
        }
        #[cfg(feature = "debug")]
        if self.base.debug_connection_factory.is_some() {
            anyhow::ensure!(matches!(&self.jit_profile, JitProfile::Debug))
        }
        let strategy;
        match &self.jit_profile {
            #[cfg(feature = "debug")]
            JitProfile::Debug => {
                strategy = wasmtime::Strategy::Cranelift;
                config
                    .cranelift_opt_level(wasmtime::OptLevel::None)
                    .guest_debug(true)
                    .cranelift_regalloc_algorithm(wasmtime::RegallocAlgorithm::SinglePass)
                    .compiler_inlining(Inlining::No)
                    .max_wasm_stack(2 * 1024 * 1024)
                    .async_stack_size(4 * 1024 * 1024);
            }
            JitProfile::FastExecution => {
                strategy = wasmtime::Strategy::Cranelift;
                config
                    .cranelift_opt_level(wasmtime::OptLevel::Speed)
                    .cranelift_regalloc_algorithm(wasmtime::RegallocAlgorithm::Backtracking)
                    .compiler_inlining(Inlining::Intrinsics)
                    .signals_based_traps(true);
                #[cfg(feature = "gfx")]
                webrogue_gfx::shadow_blob::external_signal_handler_installed();
            }
            JitProfile::FastCompilation => {
                strategy = wasmtime::Strategy::Winch;
                config
                    .cranelift_opt_level(wasmtime::OptLevel::Speed)
                    .cranelift_regalloc_algorithm(wasmtime::RegallocAlgorithm::SinglePass)
                    .compiler_inlining(Inlining::Intrinsics)
                    .signals_based_traps(true);
                #[cfg(feature = "gfx")]
                webrogue_gfx::shadow_blob::external_signal_handler_installed();
            }
        };

        #[cfg(feature = "pulley")]
        let strategy = if self.base.pulley {
            wasmtime::Strategy::Cranelift
        } else {
            strategy
        };
        config.strategy(strategy);

        let enable_epoch_interruption = !self.is_panic_allowed || {
            #[cfg(feature = "debug")]
            {
                matches!(self.jit_profile, JitProfile::Debug)
            }
            #[cfg(not(feature = "debug"))]
            false
        };
        config.epoch_interruption(enable_epoch_interruption);
        let engine = wasmtime::Engine::new(&config)?;
        let mut component = Vec::new();
        self.base
            .vfs
            .open(MAIN_WASM_VFS_PATH)
            .map_err(|_| anyhow::anyhow!("Unable to open WASM binary in VFS"))?
            .reader()
            .map_err(|_| anyhow::anyhow!("Unable to read WASM binary in VFS"))?
            .read_to_end(&mut component)?;
        if matches!(self.jit_profile, JitProfile::FastExecution) {
            let dir = tempfile::tempdir()?;
            let tmp1 = dir.path().join("in.wasm");
            let tmp2 = dir.path().join("out.wasm");
            component =
                webrogue_wasm_processing::optimize(&component, &tmp1, &tmp2)?.unwrap_or(component);
        }
        let component = webrogue_wasm_processing::compose(component)?;
        webrogue_wasm_processing::validate(
            &component,
            self.base.vfs.config().any_rendering_requirement(),
        )?;
        let component = wasmtime::component::Component::from_binary(&engine, &component)?;
        run_component(self.base, engine, component).await
    }
}

pub enum JitProfile {
    #[cfg(feature = "debug")]
    Debug,
    FastExecution,
    FastCompilation,
}
