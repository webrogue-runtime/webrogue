use webrogue_lld::{LLD, OUTPUT_FILE_ARG};

use crate::android::AndroidArch;
use crate::linux::LinuxArch;
use crate::windows::WindowsArch;
use std::path::Path;

pub fn link_android(object_file: Vec<u8>, arch: AndroidArch) -> anyhow::Result<Vec<u8>> {
    let mut lld = LLD::new("ld.lld");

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
        .arg(OUTPUT_FILE_ARG)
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

    let output = lld.input_file_vec(object_file).run()?;
    Ok(output)
}

pub fn link_linux_glibc(
    object_file: Vec<u8>,
    output_file_path: &Path,
    arch: LinuxArch,
    artifacts_dir: &Path,
    common_artifacts_dir: &Path,
) -> anyhow::Result<()> {
    let mut lld = LLD::new("ld.lld")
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
    lld = lld.arg("-o").arg(OUTPUT_FILE_ARG);

    lld = lld
        .input_file(common_artifacts_dir.join("crt1.o"))?
        .input_file(common_artifacts_dir.join("crti.o"))?
        .input_file(common_artifacts_dir.join("crtbegin.o"))?
        .input_file(artifacts_dir.join("libwebrogue_aot_lib.a"))?
        .input_file_vec(object_file)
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

pub fn link_linux_musl(
    object_file: Vec<u8>,
    output_file_path: &Path,
    arch: LinuxArch,
    artifacts_dir: &Path,
    common_artifacts_dir: &Path,
) -> anyhow::Result<()> {
    let output = LLD::new("ld.lld")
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
        .arg(OUTPUT_FILE_ARG)
        .arg("--no-as-needed")
        .input_file(common_artifacts_dir.join("crt1.o"))?
        .input_file(common_artifacts_dir.join("crti.o"))?
        .input_file(common_artifacts_dir.join("crtbeginT.o"))?
        .input_file(artifacts_dir.join("libwebrogue_aot_lib.a"))?
        .input_file_vec(object_file)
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

#[allow(clippy::too_many_arguments)]
pub fn link_windows_msvc(
    object_file: Vec<u8>,
    output_file_path: &Path,
    arch: WindowsArch,
    res_tmp: Vec<u8>,
    is_console: bool,
    artifacts_dir: &Path,
    common_artifacts_dir: &Path,
) -> anyhow::Result<()> {
    let output = LLD::new("lld-link")
        .arg(format!("-out:{}", OUTPUT_FILE_ARG))
        .arg("-nologo")
        .arg("/Brepro")
        .arg(format!(
            "-machine:{}",
            match arch {
                WindowsArch::X86_64 => "x64",
                WindowsArch::AArch64 => "arm64",
            }
        ))
        .input_file_vec(object_file)
        .input_file_vec(res_tmp)
        .input_file(common_artifacts_dir.join(if is_console { "console.obj" } else { "gui.obj" }))?
        .input_file(artifacts_dir.join("webrogue_aot_lib.lib"))?
        .arg("/nodefaultlib")
        .arg("/lldignoreenv")
        .run()?;

    std::fs::write(output_file_path, &output)?;

    Ok(())
}
