use std::path::PathBuf;

use clap::Parser;
use webrogue_vfs::ArchiveWasmAction;
#[cfg(feature = "compile")]
mod android_gen_key;
#[cfg(feature = "hub")]
mod hub;
#[cfg(feature = "internal")]
mod internal;
mod json_api;
mod licenses;
#[cfg(feature = "run")]
mod run;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
// #[command(propagate_version = true)]
enum Cli {
    /// Run a WRAPP file
    #[cfg(feature = "run")]
    Run {
        #[command(flatten)]
        command: run::RunCommand,
    },
    /// Builds native applications from WRAPP files
    #[cfg(feature = "compile")]
    Compile {
        // Path to cache config. See https://docs.wasmtime.dev/cli-cache.html
        #[arg(long)]
        cache: Option<PathBuf>,
        #[command(subcommand)]
        command: webrogue_app_builder::Commands,
    },
    Pack {
        /// Path to webrogue.json file
        config: PathBuf,
        /// Path to put resulting WRAPP file to
        /// If specified path is directory, then file named out.wrapp will be created in this directory
        output: PathBuf,
        /// Keep WebAssembly as-is, without optimizations
        #[arg(long)]
        keep_wasm: bool,
    },
    /// Commands related to Webrogue-Hub
    /// API key is passed using `WRH_API_KEY` environment variable
    #[cfg(feature = "hub")]
    Hub {
        #[command(subcommand)]
        command: crate::hub::HubCommand,
    },
    /// Some commands that shouldn't be in release build
    #[cfg(feature = "internal")]
    Internal {
        #[command(subcommand)]
        command: crate::internal::InternalCommand,
    },
    /// Show licenses of Webrogue CLI and of it's dependencies and embedded resources
    Licenses {
        #[command(flatten)]
        command: crate::licenses::LicensesCommand,
    },
    // Some sort of bug in Clap prevents using command(flatten) here
    /// Generate keystore file usable for signing android applications.
    /// Note that you can do the same using "keytool" and "openssl" utilities
    #[cfg(feature = "compile")]
    AndroidGenKey {
        #[command(flatten)]
        command: crate::android_gen_key::AndroidGenKeyCommand,
    },
    #[cfg(feature = "wasm-opt")]
    #[command(hide = true, disable_help_flag = true)]
    WasmOpt {
        #[arg(
            value_name = "ARG",
            trailing_var_arg = true,
            allow_hyphen_values = true,
            required = true
        )]
        args: Vec<String>,
    },
    #[cfg(feature = "wasm-opt")]
    #[command(hide = true, disable_help_flag = true)]
    WasmOptComponent {
        #[arg(value_name = "PATH", required = true)]
        path: PathBuf,
    },
    /// Invoke a command specified in first line in stdin, then output progress and result in stdout, line by line.
    /// Each message is a JSON object
    JsonApi,
}

pub fn main() -> anyhow::Result<()> {
    let args = Cli::parse();
    #[cfg(debug_assertions)]
    {
        #[cfg(feature = "internal")]
        let is_internal = matches!(&args, Cli::Internal { .. });
        #[cfg(not(feature = "internal"))]
        let is_internal = false;

        // Keep host diagnostics out of the guest's captured stderr in tests.
        if !is_internal {
            tracing_subscriber::fmt().init();
        }
    }
    #[cfg(feature = "__rustls")]
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    match args {
        #[cfg(feature = "run")]
        Cli::Run { command } => {
            command.run()?;
            Ok(())
        }
        #[cfg(feature = "compile")]
        Cli::Compile { command, cache } => {
            command.run(cache.as_ref())?;
            Ok(())
        }
        Cli::Pack {
            config,
            output,
            keep_wasm,
        } => {
            let vfs = webrogue_vfs::VFS::build_real(&config)?;
            webrogue_vfs::archive_to_file(
                &vfs,
                &output,
                webrogue_vfs::ArchiveOptions {
                    wasm: if keep_wasm {
                        ArchiveWasmAction::Keep
                    } else {
                        ArchiveWasmAction::Modify(Box::new(|wasm| {
                            let dir = tempfile::tempdir()?;
                            let tmp1 = dir.path().join("in.wasm");
                            let tmp2 = dir.path().join("out.wasm");
                            Ok(Some(
                                webrogue_wasm_processing::optimize(&wasm, &tmp1, &tmp2)?
                                    .unwrap_or(wasm),
                            ))
                        }))
                    },
                },
            )?;
            Ok(())
        }
        #[cfg(feature = "hub")]
        Cli::Hub { command } => {
            command.run()?;
            Ok(())
        }
        #[cfg(feature = "internal")]
        Cli::Internal { command } => command.run(),
        Cli::Licenses { command } => {
            command.run()?;
            Ok(())
        }
        #[cfg(feature = "compile")]
        Cli::AndroidGenKey { command } => {
            command.run()?;
            Ok(())
        }
        #[cfg(feature = "wasm-opt")]
        Cli::WasmOpt { args } => {
            let mut command = wasm_opt::integration::Command::new("whatever");
            command.args(args);
            wasm_opt::integration::run_from_command_args(command)?;
            Ok(())
        }
        #[cfg(feature = "wasm-opt")]
        Cli::WasmOptComponent { path } => {
            let component = std::fs::read(&path)?;
            let dir = tempfile::tempdir()?;
            let tmp1 = dir.path().join("in.wasm");
            let tmp2 = dir.path().join("out.wasm");
            let component = webrogue_wasm_processing::optimize(&component, &tmp1, &tmp2)?.unwrap();
            std::fs::write(&path, &component)?;
            Ok(())
        }
        Cli::JsonApi => crate::json_api::run(),
    }
}
