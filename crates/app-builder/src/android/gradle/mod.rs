use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, absolute},
};
use webrogue_cli_goodies::{SpinnerType, step};
use webrogue_object_compiler::{AotSymbol, compile_wrapp_to_object};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction, VFS, archive_to_file, config::Config};

use crate::{
    android::Signing,
    aot_artifacts::AotArtifactType,
    licenses_variant,
    link::link_android,
    utils::{copy_dir_recursive, process_wasm},
};

mod icons;
mod types;

#[allow(clippy::too_many_arguments)]
pub fn build(
    sdk_env: Option<&Path>,
    java_home_env: Option<&Path>,
    container_path: &Path,
    build_dir: &Path,
    archs: &[crate::android::AndroidArch],
    signing: Signing,
    output: &Path,
    cache: Option<&Path>,
    license_path: Option<&Path>,
) -> anyhow::Result<()> {
    let vfs = VFS::build_from_path(container_path)?;
    let config = vfs.config().clone();

    let (wasm, graphics_requirements, _) = step(
        "Processing WASM code".to_owned(),
        SpinnerType::WasmOpt,
        |_| process_wasm(&vfs, true),
    )?;

    let gradle_artifacts_dir = AotArtifactType::AndroidGradle.dir_path()?;
    let mut archs_and_artifacts_dirs = BTreeMap::new();
    for arch in archs {
        archs_and_artifacts_dirs.insert(
            *arch,
            AotArtifactType::Android(*arch, graphics_requirements.into()).dir_path()?,
        );
    }

    let template_id = std::fs::read(gradle_artifacts_dir.join("template_id"))?;
    let mut old_stamp = read_stamp(build_dir).ok();

    if old_stamp.as_ref().map(|stamp| &stamp.template_id) != Some(&template_id) {
        old_stamp = None;

        step(
            "(Re)creating Android Gradle project".to_owned(),
            SpinnerType::Misc,
            |_| {
                if build_dir.exists() {
                    anyhow::ensure!(build_dir.is_dir(), "build_dir can't be a file");
                    std::fs::remove_dir_all(build_dir)?; // TODO we need to somehow ensure user doesn't removes something important
                }

                copy_dir_recursive(gradle_artifacts_dir.join("template"), build_dir)?;
                anyhow::Ok(())
            },
        )?;
    }

    let assets_path = build_dir
        .join("app")
        .join("src")
        .join("main")
        .join("assets");
    if !std::fs::exists(assets_path.clone())? {
        std::fs::create_dir(assets_path.clone())?;
    };
    step(
        "Generating stripped WRAPP file".to_owned(),
        SpinnerType::Wrapp,
        |_| {
            archive_to_file(
                &vfs,
                assets_path.join("aot.swrapp"),
                ArchiveOptions {
                    wasm: ArchiveWasmAction::Omit,
                },
            )
        },
    )?;

    std::fs::write(
        assets_path.join("THIRD_PARTY_LICENSES.txt"),
        webrogue_licenses::aot_third_party_licenses(licenses_variant(Some(
            graphics_requirements.into(),
        ))),
    )?;

    let icons_stamp = icons::build(
        build_dir,
        &vfs,
        old_stamp.as_ref().map(|stamp| &stamp.icons),
    )?;

    anyhow::ensure!(
        !archs.is_empty(),
        "At least one Android architecture is required"
    );

    let jni_libs_dir = build_dir
        .join("app")
        .join("src")
        .join("main")
        .join("jniLibs");
    std::fs::create_dir_all(&jni_libs_dir)?;

    for entry in std::fs::read_dir(&jni_libs_dir)? {
        let entry = entry?;
        let abi = entry.file_name();
        let abi = abi.to_str();
        if !archs.iter().any(|arch| abi == Some(arch.abi())) {
            std::fs::remove_dir_all(entry.path())?;
        }
    }

    for (arch, artifacts_dir) in &archs_and_artifacts_dirs {
        let jni_libs_abi_dir = jni_libs_dir.join(arch.abi());

        std::fs::create_dir_all(&jni_libs_abi_dir)?;

        let runtime_lib_path = jni_libs_abi_dir.join("libwebrogue.so");

        step(
            format!("Extracting runtime library for {}", arch.abi()),
            SpinnerType::Misc,
            |_| {
                std::fs::copy(artifacts_dir.join("libwebrogue.so"), &runtime_lib_path)?;
                anyhow::Ok(())
            },
        )?;

        let object_file = step(
            format!("Compiling AOT object for {}", arch.abi()),
            SpinnerType::Compile,
            |_| {
                compile_wrapp_to_object(
                    &wasm,
                    arch.target(),
                    cache.map(AsRef::as_ref),
                    true,
                    AotSymbol::Guest,
                )
            },
        )?;

        step(
            format!("Linking native library for {}", arch.abi()),
            SpinnerType::Linking,
            |_| {
                let aot_file = link_android(object_file, *arch)?;
                std::fs::write(jni_libs_abi_dir.join("libwebrogue_aot.so"), aot_file)?;
                anyhow::Ok(())
            },
        )?;
    }

    step(
        "Building Android Gradle project".to_owned(),
        SpinnerType::Misc,
        |_| gradle_build(sdk_env, java_home_env, build_dir, signing, output, config),
    )?;

    let new_stamp = types::Stamp {
        template_id,
        icons: icons_stamp,
    };
    if old_stamp.as_ref() != Some(&new_stamp) {
        write_stamp(new_stamp, build_dir)?;
    }

    crate::write_third_party_licenses_for_variant(
        licenses_variant(Some(graphics_requirements.into())),
        license_path,
        true,
    )?;

    Ok(())
}

fn gradle_build(
    sdk_env: Option<&Path>,
    java_home_env: Option<&Path>,
    build_dir: &Path,
    signing: Signing,
    output: &Path,
    config: Config,
) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    let (gradle_shell, gradle_script) = ("cmd", "gradlew.bat");
    #[cfg(not(target_os = "windows"))]
    let (gradle_shell, gradle_script) = ("sh", "gradlew");

    let debug = matches!(signing, Signing::Debug);

    let mut properties_file =
        std::fs::File::create(build_dir.join("app").join("gradle.properties"))?;
    set_gradle_property(
        &mut properties_file,
        "webrogueVersionName",
        config.version.to_string(),
    )?;
    set_gradle_property(
        &mut properties_file,
        "webrogueVersionCode",
        config.android_version_code()?.to_string(),
    )?;
    set_gradle_property(
        &mut properties_file,
        "webrogueApplicationId",
        config.id.to_ascii_lowercase().replace('-', "_"),
    )?;
    set_gradle_property(
        &mut properties_file,
        "webrogueApplicationName",
        config.name.clone(),
    )?;
    if let Signing::Release {
        keystore_path,
        store_password,
        key_password,
        key_alias,
    } = &signing
    {
        // TODO maybe it is a bit insecure to store passwords in gradle.properties
        set_gradle_property(
            &mut properties_file,
            "webrogueKeystore",
            std::path::absolute(keystore_path)?,
        )?;
        set_gradle_property(
            &mut properties_file,
            "webrogueStorePassword",
            store_password,
        )?;
        set_gradle_property(&mut properties_file, "webrogueKeyPassword", key_password)?;
        set_gradle_property(&mut properties_file, "webrogueKeyAlias", key_alias)?;
    }
    // else if !debug {
    //     warning(
    //     "warning: Using debug signature. Specify --keystore-path, --store-password, --key-password & --key-alias arguments to use release signature",
    //   );
    // }
    drop(properties_file);
    let mut command = std::process::Command::new(gradle_shell);
    command
        .arg(gradle_script)
        .arg("--no-daemon")
        .arg(if debug {
            "assembleDebug"
        } else {
            "assembleRelease"
        })
        .current_dir(build_dir);
    if let Some(sdk_env) = sdk_env {
        command.env("ANDROID_SDK_ROOT", absolute(sdk_env)?);
    }
    if let Some(java_home_env) = java_home_env {
        command.env("JAVA_HOME", java_home_env);
    }
    let gradle_output = command.output()?;
    anyhow::ensure!(
        gradle_output.status.success(),
        "Gradle failed with exit code {}.\n\nStdout: {}\n\nStderr: {}",
        gradle_output
            .status
            .code()
            .map(|code| format!("{}", code))
            .unwrap_or_else(|| "unknown".to_owned()),
        std::str::from_utf8(&gradle_output.stdout)?,
        std::str::from_utf8(&gradle_output.stderr)?
    );

    let gradle_apk_path = build_dir
        .join("app")
        .join("build")
        .join("outputs")
        .join("apk");
    let gradle_apk_path = if debug {
        gradle_apk_path.join("debug").join("app-debug.apk")
    } else {
        match signing {
            Signing::Debug => unreachable!("debug builds are handled above"),
            Signing::Release { .. } => gradle_apk_path.join("release").join("app-release.apk"),
        }
    };

    std::fs::copy(&gradle_apk_path, output)?;
    Ok(())
}

fn read_stamp(build_dir: &std::path::Path) -> anyhow::Result<types::Stamp> {
    let mut buff = [0u8; 128];
    let file = std::fs::File::open(build_dir.join(".wrstamp"))?;
    let (result, _) = postcard::from_io((file, &mut buff))?;
    Ok(result)
}

fn write_stamp(stamp: types::Stamp, build_dir: &std::path::Path) -> anyhow::Result<()> {
    let file = std::fs::File::create(build_dir.join(".wrstamp"))?;
    postcard::to_io(&stamp, file)?;
    Ok(())
}

fn set_gradle_property<V: AsRef<std::ffi::OsStr>>(
    file: &mut std::fs::File,
    key: &str,
    val: V,
) -> anyhow::Result<()> {
    let val = val.as_ref().to_str().ok_or(anyhow::anyhow!(
        "String parsing error in set_gradle_property"
    ))?;
    file.write_all(key.as_bytes())?;
    file.write_all(b"=")?;
    // `gradle.properties` is read with `java.util.Properties`, which decodes the
    // stream as ISO-8859-1. Escape non-ASCII characters so values such as the
    // application name survive the round trip unchanged.
    let mut at_start = true;
    for character in val.chars() {
        match character {
            '\\' => file.write_all(b"\\\\")?,
            '\n' | '\r' => {
                anyhow::bail!("String validation error in set_gradle_property")
            }
            ' ' if at_start => file.write_all(b"\\ ")?,
            ' '..='~' => write!(file, "{character}")?,
            character => {
                let mut buffer = [0u16; 2];
                for unit in character.encode_utf16(&mut buffer) {
                    write!(file, "\\u{unit:04x}")?;
                }
            }
        }
        at_start = false;
    }
    file.write_all(b"\n")?;
    Ok(())
}
