use std::path::PathBuf;

use crate::linux::LinuxArch;

pub fn link_musl(
    object_file: &crate::utils::TemporaryFile,
    output_file_path: &PathBuf,
    arch: LinuxArch,
    artifacts_dir: PathBuf,
    common_artifacts_dir: PathBuf,
) -> anyhow::Result<()> {
    let output = webrogue_lld::LLD::new("ld.lld")
        .arg("-z")
        .arg("now")
        .arg("-z")
        .arg("relro")
        .arg("--hash-style=gnu")
        .arg("--build-id")
        .arg("--eh-frame-hdr")
        .arg("-m")
        .arg(match &arch {
            LinuxArch::X86_64 => "elf_x86_64",
            LinuxArch::AArch64 => "aarch64linux",
        })
        .arg("-dynamic-linker")
        .arg(match &arch {
            LinuxArch::X86_64 => "/lib/ld-musl-x86_64.so.1",
            LinuxArch::AArch64 => "/lib/ld-musl-aarch64.so.1",
        })
        .arg("--strip-all")
        .arg("--gc-sections")
        .arg("--icf=all")
        .arg("-o")
        .arg(webrogue_lld::OUTPUT_FILE_ARG)
        .arg("--no-as-needed")
        .input_file(common_artifacts_dir.join("crt1.o"))?
        .input_file(common_artifacts_dir.join("crti.o"))?
        .input_file(common_artifacts_dir.join("crtbeginT.o"))?
        .input_file(artifacts_dir.join("libwebrogue_aot_lib.a"))?
        .input_file(object_file.path())?
        .input_file(common_artifacts_dir.join("libgcc_s.so.1"))?
        .input_file(common_artifacts_dir.join("libc.so"))?
        .input_file(common_artifacts_dir.join("crtend.o"))?
        .input_file(common_artifacts_dir.join("crtn.o"))?
        .run()?;

    std::fs::write(output_file_path, output)?;

    #[cfg(unix)]
    std::fs::set_permissions(
        output_file_path,
        std::os::unix::fs::PermissionsExt::from_mode(0o744),
    )?;

    Ok(())
}

pub fn link_glibc(
    object_file: &crate::utils::TemporaryFile,
    output_file_path: &std::path::PathBuf,
    arch: LinuxArch,
    artifacts_dir: PathBuf,
    common_artifacts_dir: PathBuf,
) -> anyhow::Result<()> {
    let mut lld = webrogue_lld::LLD::new("ld.lld")
        .arg("--hash-style=gnu")
        .arg("--build-id")
        .arg("--eh-frame-hdr")
        .arg("-m")
        .arg(match &arch {
            LinuxArch::X86_64 => "elf_x86_64",
            LinuxArch::AArch64 => "aarch64linux",
        })
        .arg("-dynamic-linker")
        .arg(match &arch {
            LinuxArch::X86_64 => "/lib64/ld-linux-x86-64.so.2",
            LinuxArch::AArch64 => "/lib/ld-linux-aarch64.so.1",
        })
        .arg("--strip-all")
        .arg("--gc-sections")
        .arg("--icf=all");
    match &arch {
        LinuxArch::X86_64 => {}
        LinuxArch::AArch64 => {
            lld = lld
                .arg("-EL")
                .input_file(common_artifacts_dir.join("ld-linux-aarch64.so.1"))?;
        }
    };
    lld = lld.arg("-o").arg(webrogue_lld::OUTPUT_FILE_ARG);

    lld = lld
        .input_file(common_artifacts_dir.join("crt1.o"))?
        .input_file(common_artifacts_dir.join("crti.o"))?
        .input_file(common_artifacts_dir.join("crtbegin.o"))?
        .input_file(artifacts_dir.join("libwebrogue_aot_lib.a"))?
        .input_file(object_file.path())?
        .input_file(common_artifacts_dir.join("libm.so.6"))?
        .input_file(common_artifacts_dir.join("libpthread.so"))?
        .input_file(common_artifacts_dir.join("libdl.so"))?
        .input_file(common_artifacts_dir.join("libgcc_s.so.1"))?
        .input_file(common_artifacts_dir.join("libgcc.a"))?
        .input_file(common_artifacts_dir.join("libc.so.6"))?
        .input_file(common_artifacts_dir.join("libc_nonshared.a"))?
        .input_file(common_artifacts_dir.join("crtend.o"))?
        .input_file(common_artifacts_dir.join("crtn.o"))?;

    let output = lld.run()?;
    std::fs::write(output_file_path, output)?;

    #[cfg(unix)]
    std::fs::set_permissions(
        output_file_path,
        std::os::unix::fs::PermissionsExt::from_mode(0o744),
    )?;

    Ok(())
}
