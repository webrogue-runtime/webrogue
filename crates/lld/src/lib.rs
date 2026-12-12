use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Context as _;
use wasmtime::{Engine, component::Linker};
use wasmtime_wasi::{I32Exit, ResourceTable, WasiCtx, WasiView, p3::bindings::Command};

webrogue_aot_data::define_webrogue_aot_component!(WEBROGUE_LLD_AOT);

pub struct State {
    pub wasi_ctx: WasiCtx,
    pub resource_table: ResourceTable,
}

impl WasiView for State {
    fn ctx(&mut self) -> wasmtime_wasi::WasiCtxView<'_> {
        wasmtime_wasi::WasiCtxView {
            ctx: &mut self.wasi_ctx,
            table: &mut self.resource_table,
        }
    }
}

fn run_lld(args: Vec<String>, input_files: Vec<(InputFile, String)>) -> anyhow::Result<Vec<u8>> {
    let mut config = webrogue_wasmtime_common::aot_config();

    config.with_custom_code_memory(Some(Arc::new(webrogue_aot_data::StaticCodeMemory {})));

    let engine = Engine::new(&config)?;
    let component = embedded_aot_component(&engine)?;

    let mut linker = Linker::<State>::new(&engine);
    wasmtime_wasi::p3::add_to_linker(&mut linker)?;

    let mut wasi_ctx_builder = wasmtime_wasi::WasiCtx::builder();
    wasi_ctx_builder.args(&args);

    wasi_ctx_builder.inherit_stdout().inherit_stderr();

    let in_dir = tempfile::tempdir()?;
    for (file, name) in input_files {
        let mapped_path = in_dir.path().join(name);
        match file {
            InputFile::Path(path) => {
                std::fs::copy(path, mapped_path)?;
            }
            InputFile::Vec(content) => {
                std::fs::write(mapped_path, content)?;
            }
        };
    }
    wasi_ctx_builder.preopened_dir(in_dir.path(), "/input", wasmtime_wasi::FsPerms::ReadOnly)?;

    let out_dir = tempfile::tempdir()?;
    wasi_ctx_builder.preopened_dir(out_dir.path(), "/output", wasmtime_wasi::FsPerms::ReadWrite)?;

    let state = State {
        wasi_ctx: wasi_ctx_builder.build(),
        resource_table: ResourceTable::new(),
    };

    let mut store = wasmtime::Store::new(&engine, state);

    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let command = Command::instantiate_async(&mut store, &component, &linker)
                .await
                .map_err(|err| anyhow::anyhow!(err))
                .context("Unable to instantiate command")?;

            let ret = store
                .run_concurrent(async |accessor| command.wasi_cli_run().call_run(accessor).await)
                .await;

            if let Err(err) = ret {
                match err.downcast::<I32Exit>() {
                    Ok(exit_err) => {
                        if exit_err.0 == 0 {
                            anyhow::Ok(())
                        } else {
                            Err(exit_err.into())
                        }
                    }
                    Err(err) => Err(err.into()),
                }
            } else {
                let _ = ret??;
                anyhow::Ok(())
            }
        })
        .context("LLD invocation failed")?;

    drop(in_dir);
    let output_file_content =
        std::fs::read(out_dir.path().join("output")).context("LLD output file is missing")?;
    drop(out_dir);

    anyhow::Ok(output_file_content)
}

enum InputFile {
    Path(PathBuf),
    Vec(Vec<u8>),
}

pub struct LLD {
    args: Vec<String>,
    input_files: Vec<(InputFile, String)>,
}

impl LLD {
    pub fn new(argv0: &str) -> Self {
        LLD {
            args: vec![argv0.to_string()],
            input_files: vec![],
        }
    }

    pub fn arg(mut self, arg: impl AsRef<str>) -> Self {
        self.args.push(arg.as_ref().to_string());
        self
    }

    pub fn input_file(mut self, path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let filename = path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Path error: {}", path.display()))?
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Path error: {}", path.display()))?
            .to_string();
        self = self.arg(format!("/input/{filename}"));
        self.input_files
            .push((InputFile::Path(path.to_path_buf()), filename));
        Ok(self)
    }

    pub fn input_file_vec(mut self, content: Vec<u8>) -> Self {
        let filename = format!("input_vec_{}", self.input_files.len());
        self = self.arg(format!("/input/{filename}"));
        self.input_files.push((InputFile::Vec(content), filename));
        self
    }

    pub fn run(self) -> anyhow::Result<Vec<u8>> {
        run_lld(self.args, self.input_files)
    }
}

pub const OUTPUT_FILE_ARG: &str = "/output/output";
