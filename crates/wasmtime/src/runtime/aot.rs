use std::sync::Arc;

use webrogue_aot_data::StaticCodeMemory;

use crate::runtime::{Runtime, run_component};

pub struct AotRuntime {
    base: Runtime,
}
impl AotRuntime {
    pub(crate) fn new(base: Runtime) -> Self {
        Self { base }
    }

    pub async fn run(self) -> anyhow::Result<()> {
        let mut config = webrogue_wasmtime_common::aot_config();

        config.with_custom_code_memory(Some(Arc::new(StaticCodeMemory {})));

        webrogue_gfx::shadow_blob::external_signal_handler_installed();
        let engine = wasmtime::Engine::new(&config)?;
        let component = webrogue_aot_data::component(&engine)?;

        run_component(self.base, engine, component).await
    }
}
