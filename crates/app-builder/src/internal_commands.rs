use std::path::PathBuf;

use clap::Subcommand;
#[derive(Subcommand, Debug)]
pub enum InternalCommands {
    AndroidSo {
        wrapp_path: PathBuf,
        out_path: PathBuf,
        target: String,
    },
}

impl InternalCommands {
    pub fn run(&self) -> anyhow::Result<()> {
        match self {
            InternalCommands::AndroidSo {
                wrapp_path,
                out_path,
                target,
            } => {
                let target = webrogue_object_compiler::Target::from_name(target)?;
                let wasm = crate::utils::process_wasm(
                    &webrogue_vfs::VFS::build_from_path(wrapp_path)?,
                    true,
                )?
                .0;
                let object_file = webrogue_object_compiler::compile_wrapp_to_object(
                    &wasm,
                    target,
                    None,
                    true,
                    webrogue_object_compiler::AotSymbol::Guest,
                )?;
                let aot_file = crate::link::link_android(
                    object_file,
                    match target {
                        webrogue_object_compiler::Target::ARM64LinuxAndroid => {
                            crate::android::AndroidArch::AArch64
                        }
                        webrogue_object_compiler::Target::X86_64LinuxAndroid => {
                            crate::android::AndroidArch::X86_64
                        }
                        _ => anyhow::bail!("Unsupported target for Android: {}", target),
                    },
                )?;
                std::fs::write(out_path, aot_file)?;
            }
        }
        Ok(())
    }
}
