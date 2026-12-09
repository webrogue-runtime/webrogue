use crate::android::AndroidArch;

pub fn link(
    object_file: &crate::utils::TemporaryFile,
    arch: AndroidArch,
    output_path: &std::path::PathBuf,
) -> anyhow::Result<()> {
    let mut lld = webrogue_lld::LLD::new("ld.lld");

    match arch {
        AndroidArch::AArch64 => {
            lld = lld.arg("-EL").arg("--fix-cortex-a53-843419");
        }
        AndroidArch::X86_64 => {}
    }

    lld = lld
        .arg("-z")
        .arg("now")
        .arg("-z")
        .arg("relro")
        .arg("--hash-style=both")
        .arg("--eh-frame-hdr")
        .arg("-m")
        .arg(match arch {
            AndroidArch::AArch64 => "aarch64linux",
            AndroidArch::X86_64 => "elf_x86_64",
        })
        .arg("-shared")
        .arg("-o")
        .arg(webrogue_lld::OUTPUT_FILE_ARG)
        .arg("-z")
        .arg("max-page-size=16384")
        .arg("--build-id=sha1")
        .arg("--no-rosegment")
        .arg("--no-undefined-version")
        .arg("--fatal-warnings")
        .arg("--no-undefined")
        .arg("-soname")
        .arg("libwebrogue_aot.so")
        .arg("-z")
        .arg("noexecstack");

    let output = lld.input_file(object_file.path())?.run()?;
    std::fs::write(output_path, output)?;
    Ok(())
}
