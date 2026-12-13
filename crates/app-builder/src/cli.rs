use std::path::PathBuf;

use clap::Subcommand;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Subcommand, Debug, Clone, Deserialize, JsonSchema)]
pub enum Commands {
    /// Build Linux executable
    #[serde(rename = "linux")]
    Linux {
        /// Path to WRAPP file
        wrapp_path: std::path::PathBuf,
        /// Path where resulting executable will be placed
        out_path: std::path::PathBuf,
        /// LibC to compile for.
        /// Defaults to glibc.
        #[arg(long)]
        libc: Option<crate::linux::LibC>,
        /// CPU architecture to compile for.
        /// Defaults to x86_64.
        #[arg(long)]
        arch: Option<crate::linux::LinuxArch>,
        /// Path to write the THIRD_PARTY_LICENSES.txt inventory for
        /// this build. By default no license file is written.
        #[arg(long, value_name = "PATH")]
        #[serde(default)]
        license: Option<std::path::PathBuf>,
    },
    /// Build Android app using Gradle project
    #[serde(rename = "android")]
    Android {
        /// Path to WRAPP file
        wrapp_path: std::path::PathBuf,
        /// Path to place resulting APK file
        #[arg(value_name = "OUT_APK_PATH")]
        output: std::path::PathBuf,
        /// Path where Gradle project will be placed.
        /// Directory will be created if it doesn't exist, and will be cleaned up before build.
        /// If not specified, Webrogue will use a directory in its own local storage.
        #[arg(long, value_enum, value_name = "BUILD_DIR")]
        gradle_project_dir: Option<std::path::PathBuf>,
        /// Comma-separated list of CPU architectures to build for.
        /// Defaults to aarch64.
        #[arg(
            long,
            value_enum,
            value_name = "ARCH_LIST",
            value_delimiter = ',',
            default_value = "aarch64"
        )]
        arch: Vec<crate::android::AndroidArch>,
        /// Path to Android SDK.
        /// If not specified, ANDROID_SDK_ROOT or ANDROID_HOME environment variable will be used.
        #[arg(long, value_name = "PATH")]
        sdk: Option<std::path::PathBuf>,
        /// Path to Java installation directory.
        /// If not specified, JAVA_HOME environment variable is used.
        #[arg(long, value_name = "PATH")]
        java_home: Option<std::path::PathBuf>,
        /// Path to release signing keystore.
        ///
        /// Hint: keystore can be generated using following command:
        ///     keytool -genkeypair -keyalg RSA -keystore <PATH>.jks -alias <ALIAS> -validity 3650
        #[arg(long, value_name = "PATH")]
        keystore_path: Option<std::path::PathBuf>,
        /// Release store password. Usually same as key password.
        #[arg(long, value_name = "PASSWORD")]
        store_password: Option<String>,
        /// Release key password. Usually same as store password.
        #[arg(long, value_name = "PASSWORD")]
        key_password: Option<String>,
        /// Release key password
        #[arg(long, value_name = "ALIAS")]
        key_alias: Option<String>,
        /// Build the APK without Gradle, Java, or the Android SDK.
        ///
        /// This is experimental. It packs the AOT result directly into an APK
        /// and signs it with APK Signature Scheme v2.
        #[arg(long)]
        #[serde(default)]
        experimental_no_gradle: bool,
        /// Path to also write the THIRD_PARTY_LICENSES.txt inventory
        /// for this build to an external file. The inventory is always
        /// embedded into the APK (assets/THIRD_PARTY_LICENSES.txt), so
        /// this external copy is a convenience duplicate only and is
        /// not needed for license compliance.
        #[arg(long, value_name = "PATH")]
        #[serde(default)]
        license: Option<std::path::PathBuf>,
    },
    /// Build Windows app
    #[serde(rename = "windows")]
    Windows {
        /// Path to WRAPP file
        wrapp_path: std::path::PathBuf,
        /// Path where resulting executable will be placed
        out_path: std::path::PathBuf,
        /// CPU architecture to compile for.
        /// Defaults to x86_64.
        #[arg(long)]
        arch: Option<crate::windows::WindowsArch>,
        /// Use console app's entry point.
        /// It allow stdin/stdout/stderr to work, but opens console window upon launch.
        /// It also makes cmd pop up on launch, so this option is not recommended.
        #[arg(long)]
        #[serde(default)]
        console: bool,
        /// Path to write the THIRD_PARTY_LICENSES.txt inventory for
        /// this build. By default no license file is written.
        #[arg(long, value_name = "PATH")]
        #[serde(default)]
        license: Option<std::path::PathBuf>,
        // /// Specify the Vulkan fallback renderer to use.
        // /// Some Windows machines may lack support of Vulkan due to missing or outdated drivers or unsupported hardware.
        // /// Webrogue provides two software Vulkan implementations as a fallback: SwiftShader and Lavapipe.
        // /// Lavapipe has higher performance, but it's size is approximately 50 MB.
        // /// Wberogue's build of SwiftShader uses "Subzero reactor" as code generator, which has slightly lower performance and is only available on x64, but it's size is only 5 MB.
        // /// Webrogue places the selected Vulkan fallback renderer as .dll file in the same directory as the resulting executable.
        // /// If no Vulkan fallback renderer is specified, the resulting executable will fail to start if hardware-accelerated rendering is required but unavailable.
        // #[arg(long, value_name = "RENDERER")]
        // vulkan_fallback: Option<crate::windows::VulkanFallback>,
    },
    /// Xcode-related commands
    #[serde(rename = "xcode")]
    Xcode {
        /// Path to WRAPP file
        wrapp_path: std::path::PathBuf,
        /// Path where resulting project will be placed
        build_dir: std::path::PathBuf,
        /// Path to also write the THIRD_PARTY_LICENSES.txt inventory
        /// for this build to an external file. The inventory is always
        /// embedded into the app bundle, so this external copy is a
        /// convenience duplicate only and is not needed for license
        /// compliance.
        #[arg(long, value_name = "PATH")]
        #[serde(default)]
        license: Option<std::path::PathBuf>,
        #[command(subcommand)]
        commands: crate::xcode::XcodeCommands,
    },
}

impl Commands {
    pub fn run(&self, cache: Option<&std::path::PathBuf>) -> anyhow::Result<()> {
        match self {
            Commands::Linux {
                wrapp_path,
                out_path,
                libc,
                arch,
                license,
            } => {
                crate::linux::build_linux(
                    wrapp_path,
                    out_path,
                    libc.unwrap_or(crate::linux::LibC::GLibC),
                    arch.unwrap_or(crate::linux::LinuxArch::X86_64),
                    cache.map(AsRef::as_ref),
                    license.as_deref(),
                )?;
            }
            Commands::Android {
                wrapp_path,
                gradle_project_dir,
                arch,
                sdk,
                java_home,
                keystore_path,
                store_password,
                key_password,
                key_alias,
                output,
                experimental_no_gradle,
                license,
            } => crate::android::build(
                wrapp_path,
                gradle_project_dir.as_deref(),
                arch,
                sdk.as_deref(),
                java_home.as_deref(),
                keystore_path.as_deref(),
                store_password.clone(),
                key_password.clone(),
                key_alias.clone(),
                output,
                cache.map(PathBuf::as_path),
                *experimental_no_gradle,
                license.as_deref(),
            )?,
            Commands::Windows {
                wrapp_path,
                out_path,
                arch,
                console,
                license,
                // vulkan_fallback,
            } => crate::windows::build(
                wrapp_path,
                out_path,
                *arch
                    .as_ref()
                    .unwrap_or(&crate::windows::WindowsArch::X86_64),
                *console,
                cache.map(AsRef::as_ref),
                license.as_deref(),
                // vulkan_fallback.clone(),
            )?,
            Commands::Xcode {
                wrapp_path,
                build_dir,
                license,
                commands,
            } => crate::xcode::run(
                crate::xcode::XcodeArgs {
                    wrapp_path: wrapp_path.clone(),
                    build_dir: build_dir.clone(),
                    cache: cache.cloned(),
                    license_path: license.clone(),
                },
                commands,
            )?,
        }

        Ok(())
    }
}
