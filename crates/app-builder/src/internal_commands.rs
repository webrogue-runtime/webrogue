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
                let object_file = crate::utils::TemporaryFile::new(
                    out_path.parent().ok_or(anyhow::anyhow!("Path error"))?,
                )?;
                let wasm = crate::utils::process_wasm(wrapp_path)?;
                webrogue_object_compiler::compile_wrapp_to_object(
                    &wasm,
                    std::fs::File::create(object_file.path())?,
                    target,
                    None,
                    true,
                    webrogue_object_compiler::AotSymbol::Guest,
                    true,
                )?;
                crate::android::link::link(
                    &object_file,
                    match target {
                        webrogue_object_compiler::Target::ARM64LinuxAndroid => {
                            crate::android::AndroidArch::AArch64
                        }
                        webrogue_object_compiler::Target::X86_64LinuxAndroid => {
                            crate::android::AndroidArch::X86_64
                        }
                        _ => anyhow::bail!("Unsupported target for Android: {}", target),
                    },
                    out_path,
                )?;
            }
        }
        Ok(())
    }
}
