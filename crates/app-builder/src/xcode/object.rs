use std::fs::File;

use webrogue_cli_goodies::step;
use webrogue_object_compiler::{AotSymbol, Target, compile_wrapp_to_object};

use super::types::Destination;

pub fn compile(
    destination: Destination,
    wasm: &[u8],
    build_dir: &std::path::Path,
    cache: Option<&std::path::PathBuf>,
    gfx_allowed: bool,
) -> anyhow::Result<()> {
    let aot_dir = build_dir.join("aot");
    match destination {
        Destination::MacOS => {
            step("Compiling AOT object for x86_64 macOS".to_owned(), || {
                compile_wrapp_to_object(
                    wasm,
                    File::create(aot_dir.join("aot.x86_64.macosx.o"))?,
                    Target::x86_64AppleDarwin,
                    cache,
                    false,
                    AotSymbol::Guest,
                    gfx_allowed,
                )
            })?;
            step("Compiling AOT object for AArch64 macOS".to_owned(), || {
                compile_wrapp_to_object(
                    wasm,
                    File::create(aot_dir.join("aot.arm64.macosx.o"))?,
                    Target::ARM64AppleDarwin,
                    cache,
                    false,
                    AotSymbol::Guest,
                    gfx_allowed,
                )
            })?;
        }
        Destination::Ios => {
            step("Compiling AOT object for AArch64 iOS".to_owned(), || {
                compile_wrapp_to_object(
                    wasm,
                    File::create(aot_dir.join("aot.arm64.iphoneos.o"))?,
                    Target::ARM64AppleIOS,
                    cache,
                    false,
                    AotSymbol::Guest,
                    gfx_allowed,
                )
            })?;
        }
        Destination::IOSSim => {
            step(
                "Compiling AOT object for AArch64 iOS simulator".to_owned(),
                || {
                    compile_wrapp_to_object(
                        wasm,
                        File::create(aot_dir.join("aot.arm64.iphonesimulator.o"))?,
                        Target::ARM64AppleIOSSIM,
                        cache,
                        false,
                        AotSymbol::Guest,
                        gfx_allowed,
                    )
                },
            )?;
            step(
                "Compiling AOT object for x86_64 iOS simulator".to_owned(),
                || {
                    compile_wrapp_to_object(
                        wasm,
                        File::create(aot_dir.join("aot.x86_64.iphonesimulator.o"))?,
                        Target::X86_64AppleIOSSIM,
                        cache,
                        false,
                        AotSymbol::Guest,
                        gfx_allowed,
                    )
                },
            )?;
        }
    }
    Ok(())
}
