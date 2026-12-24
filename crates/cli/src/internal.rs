#[cfg(feature = "no-internal")]
compile_error! {"Both `internal` and `no-internal` features specified. It usually indicates that you are trying to make a release build with a feature that shouldn't be in it"}

#[cfg(feature = "internal-run")]
mod run;
#[cfg(feature = "internal-schema-dump")]
mod schema_dump;

#[cfg(feature = "internal-run")]
use crate::internal::run::InternalRunCommand;
#[cfg(feature = "internal-schema-dump")]
use crate::internal::schema_dump::InternalSchemaDumpCommand;

use clap::Subcommand;

#[derive(Subcommand, Debug)]
pub enum InternalCommand {
    /// Run a WRAPP file without creating a platform window.
    #[cfg(feature = "internal-run")]
    Run {
        #[command(flatten)]
        command: InternalRunCommand,
    },
    #[cfg(feature = "internal-compile")]
    Compile {
        #[command(subcommand)]
        command: webrogue_app_builder::InternalCommands,
    },
    #[cfg(feature = "internal-compile-object")]
    CompileObject {
        wrapp_path: std::path::PathBuf,
        out_path: std::path::PathBuf,
        target: String,
    },
    #[cfg(feature = "internal-schema-dump")]
    SchemaDump {
        #[command(subcommand)]
        command: InternalSchemaDumpCommand,
    },
}

impl InternalCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        match self {
            #[cfg(feature = "internal-run")]
            InternalCommand::Run { command } => command.run(),
            #[cfg(feature = "internal-compile")]
            InternalCommand::Compile { command } => command.run(),
            #[cfg(feature = "internal-compile-object")]
            InternalCommand::CompileObject {
                wrapp_path,
                out_path,
                target,
            } => {
                let vfs = webrogue_vfs::VFS::build_from_path(wrapp_path)?;
                let wasm = webrogue_object_compiler::extract_composed_wasm(&vfs)?;
                let object_file = webrogue_object_compiler::compile_wrapp_to_object(
                    &wasm,
                    webrogue_object_compiler::Target::from_name(target)?,
                    None,
                    false,
                    webrogue_object_compiler::AotSymbol::Guest,
                )?;
                std::fs::write(out_path, object_file)?;
                Ok(())
            }
            #[cfg(feature = "internal-schema-dump")]
            InternalCommand::SchemaDump { command } => command.run(),
            #[cfg(not(any(
                feature = "internal-run",
                feature = "internal-compile",
                feature = "internal-compile-object",
                feature = "internal-schema-dump"
            )))]
            _ => unreachable!("no internal subcommands enabled"),
        }
    }
}
