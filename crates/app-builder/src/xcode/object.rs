use std::path::Path;

use webrogue_cli_goodies::{SpinnerType, step};
use webrogue_object_compiler::{AotSymbol, Target, compile_wrapp_to_object};

use super::types::Destination;

pub fn compile(
    destination: Destination,
    wasm: &[u8],
    build_dir: &Path,
    cache: Option<&Path>,
) -> anyhow::Result<()> {
    let aot_dir = build_dir.join("aot");
    match destination {
        Destination::MacOS => {
            step(
                "Compiling AOT object for x86_64 macOS".to_owned(),
                SpinnerType::Compile,
                |_| {
                    let object_file = compile_wrapp_to_object(
                        wasm,
                        Target::x86_64AppleDarwin,
                        cache,
                        false,
                        AotSymbol::Guest,
                    )?;
                    std::fs::write(aot_dir.join("aot.x86_64.macosx.o"), object_file)?;
                    anyhow::Ok(())
                },
            )?;
            step(
                "Compiling AOT object for AArch64 macOS".to_owned(),
                SpinnerType::Compile,
                |_| {
                    let object_file = compile_wrapp_to_object(
                        wasm,
                        Target::ARM64AppleDarwin,
                        cache,
                        false,
                        AotSymbol::Guest,
                    )?;
                    std::fs::write(aot_dir.join("aot.arm64.macosx.o"), object_file)?;
                    anyhow::Ok(())
                },
            )?;
        }
        Destination::Ios => {
            step(
                "Compiling AOT object for AArch64 iOS".to_owned(),
                SpinnerType::Compile,
                |_| {
                    let object_file = compile_wrapp_to_object(
                        wasm,
                        Target::ARM64AppleIOS,
                        cache,
                        false,
                        AotSymbol::Guest,
                    )?;
                    std::fs::write(aot_dir.join("aot.arm64.iphoneos.o"), object_file)?;
                    anyhow::Ok(())
                },
            )?;
        }
        Destination::IOSSim => {
            step(
                "Compiling AOT object for AArch64 iOS simulator".to_owned(),
                SpinnerType::Compile,
                |_| {
                    let object_file = compile_wrapp_to_object(
                        wasm,
                        Target::ARM64AppleIOSSIM,
                        cache,
                        false,
                        AotSymbol::Guest,
                    )?;
                    std::fs::write(aot_dir.join("aot.arm64.iphonesimulator.o"), object_file)?;
                    anyhow::Ok(())
                },
            )?;
            step(
                "Compiling AOT object for x86_64 iOS simulator".to_owned(),
                SpinnerType::Compile,
                |_| {
                    let object_file = compile_wrapp_to_object(
                        wasm,
                        Target::X86_64AppleIOSSIM,
                        cache,
                        false,
                        AotSymbol::Guest,
                    )?;
                    std::fs::write(aot_dir.join("aot.x86_64.iphonesimulator.o"), object_file)?;
                    anyhow::Ok(())
                },
            )?;
        }
    }
    Ok(())
}
