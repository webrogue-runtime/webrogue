#[cfg(feature = "downloadable-artifacts")]
use std::path::Path;
use std::{path::PathBuf, str::FromStr};

use webrogue_common::GraphicsRequirements;

use crate::{
    android::AndroidArch,
    linux::{LibC, LinuxArch},
    windows::WindowsArch,
};

#[derive(Clone, Copy)]
pub enum VulkanPresence {
    Disabled,
    Enabled,
}

impl VulkanPresence {
    fn artifact_str(&self) -> &'static str {
        match self {
            VulkanPresence::Disabled => "novulkan",
            VulkanPresence::Enabled => "vulkan",
        }
    }
}

#[derive(Clone, Copy)]
pub enum WebGPUPresence {
    Disabled,
    Enabled,
}

impl WebGPUPresence {
    fn artifact_str(&self) -> &'static str {
        match self {
            WebGPUPresence::Disabled => "nowebgpu",
            WebGPUPresence::Enabled => "webgpu",
        }
    }
}

#[derive(Clone, Copy)]
pub struct GraphicsPresence {
    pub vulkan: VulkanPresence,
    pub webgpu: WebGPUPresence,
}

impl GraphicsPresence {
    fn artifact_str(&self) -> String {
        format!(
            "{}-{}",
            self.vulkan.artifact_str(),
            self.webgpu.artifact_str()
        )
    }
}

impl From<GraphicsRequirements> for GraphicsPresence {
    fn from(value: GraphicsRequirements) -> Self {
        GraphicsPresence {
            vulkan: if value.vulkan {
                VulkanPresence::Enabled
            } else {
                VulkanPresence::Disabled
            },
            webgpu: if value.webgpu {
                WebGPUPresence::Enabled
            } else {
                WebGPUPresence::Disabled
            },
        }
    }
}

fn graphics_presence_option_to_artifact_str(
    graphics_presence: &Option<GraphicsPresence>,
) -> String {
    match graphics_presence {
        Some(graphics_presence) => format!("gfx-{}", graphics_presence.artifact_str(),),
        None => "nogfx".to_string(),
    }
}

#[derive(Clone, Copy)]
pub struct LinuxArchLibC {
    pub arch: LinuxArch,
    pub libc: LibC,
}

impl LinuxArchLibC {
    fn artifact_str(&self) -> String {
        format!("{}-{}", self.arch.artifact_str(), self.libc.artifact_str(),)
    }
}

pub enum AotArtifactType {
    LinuxCommon(LinuxArchLibC),
    Linux(LinuxArchLibC, Option<GraphicsPresence>),
    WindowsCommon(WindowsArch),
    Windows(WindowsArch, Option<GraphicsPresence>),
    AndroidGradle,
    Android(AndroidArch, GraphicsPresence),
    Xcode,
}

impl AotArtifactType {
    pub fn dir_path(&self) -> anyhow::Result<PathBuf> {
        let artifacts_dir = artifacts_dir();
        if !artifacts_dir.exists() {
            std::fs::create_dir_all(&artifacts_dir)?;
        }

        #[cfg(feature = "downloadable-artifacts")]
        let tag = match option_env!("WEBROGUE_RELEASE_TAG") {
            Some(tag) if !tag.is_empty() => tag,
            _ => concat!("v", env!("CARGO_PKG_VERSION")),
        };
        #[cfg(feature = "downloadable-artifacts")]
        self.check_tag(&artifacts_dir, tag)?;

        let dir = artifacts_dir.join(self.dir_name());
        if !dir.exists() {
            #[cfg(not(feature = "downloadable-artifacts"))]
            anyhow::bail!(
                "AOT artifacts for `{}` are missing and can't be downloaded without `downloadable-artifacts` feature",
                self.dir_name()
            );
            #[cfg(feature = "downloadable-artifacts")]
            self.download_artifact(&artifacts_dir, tag)?;
        }
        Ok(dir)
    }

    #[cfg(feature = "downloadable-artifacts")]
    fn check_tag(&self, artifacts_dir: &Path, tag: &str) -> anyhow::Result<()> {
        let tag_path = artifacts_dir.join("tag.txt");
        if tag_path.exists() {
            let previous_tag = std::fs::read_to_string(&tag_path)?;
            if previous_tag == tag {
                return Ok(());
            }
            webrogue_cli_goodies::note(
                "purging AOT artifacts cache from different Webrogue version",
            );
        } else {
            if std::fs::read_dir(artifacts_dir)?.count() == 0 {
                return Ok(());
            }
            webrogue_cli_goodies::note("purging AOT artifacts cache due to missing tag file");
        }
        std::fs::remove_dir_all(artifacts_dir)?;
        std::fs::create_dir_all(artifacts_dir)?;
        std::fs::write(&tag_path, tag.as_bytes())?;
        Ok(())
    }

    #[cfg(feature = "downloadable-artifacts")]
    fn download_artifact(&self, artifacts_dir: &Path, tag: &str) -> anyhow::Result<()> {
        webrogue_cli_goodies::step(
            format!("Downloading `{}` AOT artifact", self.dir_name()),
            webrogue_cli_goodies::SpinnerType::Download,
            |_| {
                let url = format!(
                    "https://github.com/webrogue-runtime/webrogue/releases/download/{}/aot-artifact-{}.zip",
                    tag,
                    self.dir_name(),
                );
                let mut response = reqwest::blocking::get(&url)?;
                if !response.status().is_success() {
                    anyhow::bail!(
                        "HTTP {} while downloading from `{}`",
                        response.status(),
                        url
                    );
                }
                let mut zip_file = tempfile::tempfile()?;
                std::io::copy(&mut response, &mut zip_file)?;
                let mut archive = zip::ZipArchive::new(zip_file)?;
                archive.extract(artifacts_dir)?;
                anyhow::Ok(())
            },
        )?;
        Ok(())
    }

    fn dir_name(&self) -> String {
        match self {
            AotArtifactType::LinuxCommon(arch_libc) => {
                format!("linux-{}", arch_libc.artifact_str())
            }
            AotArtifactType::Linux(arch_libc, graphics_presence) => format!(
                "linux-{}-{}",
                arch_libc.artifact_str(),
                graphics_presence_option_to_artifact_str(graphics_presence)
            ),
            AotArtifactType::WindowsCommon(arch) => format!("windows-{}", arch.artifact_str()),
            AotArtifactType::Windows(arch, graphics_presence) => {
                format!(
                    "windows-{}-{}",
                    arch.artifact_str(),
                    graphics_presence_option_to_artifact_str(graphics_presence),
                )
            }
            AotArtifactType::AndroidGradle => "android-gradle".to_string(),
            AotArtifactType::Android(arch, graphics_presence) => {
                format!(
                    "android-{}-{}",
                    arch.artifact_str(),
                    graphics_presence.artifact_str(),
                )
            }
            AotArtifactType::Xcode => "xcode".to_string(),
        }
    }
}

fn artifacts_dir() -> PathBuf {
    std::env::var("WEBROGUE_ARTIFACTS_PATH")
        .ok()
        .and_then(|str| PathBuf::from_str(&str).ok())
        .unwrap_or_else(|| webrogue_common::cli_dir(true).join("aot_artifacts"))
}
