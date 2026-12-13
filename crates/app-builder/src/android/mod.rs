use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use webrogue_object_compiler::Target;

use crate::utils::lock_build_dir;

mod apk;
mod gradle;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    clap::ValueEnum,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Deserialize,
    JsonSchema,
)]
pub enum AndroidArch {
    #[default]
    #[value(name = "aarch64")]
    #[serde(rename = "aarch64")]
    AArch64,
    #[value(name = "x86_64")]
    #[serde(rename = "x86_64")]
    X86_64,
}

impl AndroidArch {
    pub fn artifact_str(&self) -> &'static str {
        match self {
            AndroidArch::X86_64 => "x86_64cpu",
            AndroidArch::AArch64 => "aarch64cpu",
        }
    }
}

impl AndroidArch {
    fn target(self) -> Target {
        match self {
            Self::AArch64 => Target::ARM64LinuxAndroid,
            Self::X86_64 => Target::X86_64LinuxAndroid,
        }
    }

    fn abi(self) -> &'static str {
        match self {
            Self::AArch64 => "arm64-v8a",
            Self::X86_64 => "x86_64",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Signing {
    Debug,
    Release {
        keystore_path: PathBuf,
        store_password: String,
        key_password: String,
        key_alias: String,
    },
}

/// Android AOT artifacts exist only in gfx variants (with or without
/// Vulkan; there is no `nogfx` Android runtime library), so the
/// license variant follows the same `VulkanPresence` selection the
/// builders use to pick `libwebrogue.so`.
fn android_licenses_variant(
    vulkan: crate::aot_artifacts::VulkanPresence,
) -> webrogue_licenses::AotVariant {
    use crate::aot_artifacts::VulkanPresence;
    match vulkan {
        VulkanPresence::Enabled => webrogue_licenses::AotVariant::GfxVulkan,
        VulkanPresence::Disabled => webrogue_licenses::AotVariant::GfxNoVulkan,
    }
}

/// License file destination for Android outputs: inside the output
/// directory, or next to the output APK file.
fn android_third_party_licenses_path(output: &Path) -> PathBuf {
    if output.is_dir() {
        output.join("THIRD_PARTY_LICENSES.txt")
    } else {
        crate::sibling_third_party_licenses_path(output)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    wrapp_path: &Path,
    gradle_project_dir: Option<&Path>,
    archs: &[AndroidArch],
    sdk: Option<&Path>,
    java_home: Option<&Path>,
    keystore_path: Option<&Path>,
    store_password: Option<String>,
    key_password: Option<String>,
    key_alias: Option<String>,
    output: &Path,
    cache: Option<&Path>,
    no_gradle: bool,
) -> anyhow::Result<()> {
    let signing = if keystore_path.is_some()
        || store_password.is_some()
        || key_password.is_some()
        || key_alias.is_some()
    {
        let keystore_path = keystore_path.ok_or(anyhow::anyhow!("Missing signing keystore.\nSpecify --keystore-path to sign for release.\nRemove --store-password & --key-password & --key-alias to use debug signing."))?.to_path_buf();
        let store_password = store_password.clone().ok_or(anyhow::anyhow!("Missing signing store password.\nSpecify --store-password to sign for release.\nRemove --keystore-path & --key-password & --key-alias to use debug signing."))?;
        let key_password = key_password.clone().ok_or(anyhow::anyhow!("Missing signing key password.\nSpecify --key-password to sign for release.\nRemove --keystore-path & --store-password & --key-alias to use debug signing."))?;
        let key_alias = key_alias.clone().ok_or(anyhow::anyhow!("Missing signing key alias.\nSpecify --key-alias to sign for release.\nRemove --keystore-path & --store-password & --key-password to use debug signing."))?;
        Signing::Release {
            keystore_path,
            store_password,
            key_password,
            key_alias,
        }
    } else {
        Signing::Debug
    };

    if no_gradle {
        anyhow::ensure!(
            gradle_project_dir.is_none(),
            "--gradle-project-dir cannot be used together with --experimental-no-gradle"
        );
        return apk::build(wrapp_path, archs, &signing, output, cache);
    }

    let java_home_env = if let Some(java_home) = java_home {
        Some(java_home)
    } else if std::env::var("JAVA_HOME").is_ok() {
        None
    } else {
        #[cfg(target_os = "windows")]
        let (java_exe, java_arg) = ("java.exe", "-version");
        #[cfg(not(target_os = "windows"))]
        let (java_exe, java_arg) = ("which", "java");
        let not_found_error = "Java executable not found. Try setting JAVA_HOME environment variable or --java-home option. You can also try --experimental-no-gradle to avoid dependency on Java.";
        match std::process::Command::new(java_exe).arg(java_arg).output() {
            Ok(output) => {
                if output.status.success() {
                    None
                } else {
                    anyhow::bail!(not_found_error)
                }
            }
            Err(_) => anyhow::bail!(not_found_error),
        }
    };
    let sdk_env = if let Some(sdk) = sdk {
        Some(sdk)
    } else if std::env::var("ANDROID_SDK_ROOT").is_ok() || std::env::var("ANDROID_HOME").is_ok() {
        None
    } else {
        let not_found_error = "Android SDK not found. Try setting ANDROID_SDK_ROOT environment variable or --sdk. You can also try --experimental-no-gradle to avoid dependency on Android SDK.";
        anyhow::bail!(not_found_error)
    };

    let (lock, gradle_build_dir) = lock_build_dir(gradle_project_dir, "android_gradle")?;

    gradle::build(
        sdk_env,
        java_home_env,
        wrapp_path,
        &gradle_build_dir,
        archs,
        signing,
        output,
        cache,
    )?;
    drop(lock);
    Ok(())
}
