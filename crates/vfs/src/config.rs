use anyhow::Context as _;
use schemars::JsonSchema;
use std::collections::BTreeMap;
use webrogue_common::{is_app_id_valid, is_app_name_valid, is_valid_filename, split_path};

use serde::{Deserialize, Serialize};

use crate::config::icons::{ColoredIcon, IconBrightness};

pub mod icons;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Config {
    #[schemars(
        title = "Human-readable application name",
        description = "This parameter is also used as application name on Android, macOS and iOS"
    )]
    #[serde(deserialize_with = "validate_app_name")]
    pub name: String,
    #[schemars(
        title = "Application identifier",
        description = "Apple-style application identifier. Same value will be used as bundle ID for macOS and iOS applications. Lowercased value will be used as Android Application ID. See https://developer.apple.com/help/glossary/bundle-id/ for details."
    )]
    #[serde(deserialize_with = "validate_app_id")]
    pub id: String,
    #[schemars(
        title = "Application entrypoint file path",
        description = "Relative path to WebAssembly component file."
    )]
    pub main: String,
    #[schemars(title = "Filesystem configuration")]
    pub filesystem: Option<FilesystemConfig>,
    #[schemars(
        title = "Icons's configuration",
        description = "If no icons are specified, then default icons will be used."
    )]
    pub icons: Option<icons::Icons>,
    #[schemars(
        title = "Application version",
        description = "Application's semantic version. Read https://semver.org/ to learn about format of this value."
    )]
    pub version: semver::Version,
    #[schemars(
        title = "Environment variables",
        description = "These values are passed to your application. Actual environment variables provided by underlying OS are never accessible."
    )]
    pub env: Option<BTreeMap<String, String>>,
    #[schemars(
        title = "Command-line arguments",
        description = "These values are passed to your application as command-line arguments."
    )]
    pub args: Option<Vec<String>>,
    #[schemars(title = "Graphics configuration")]
    pub graphics_api: Option<GraphicsApiConfig>,
}

fn validate_app_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = String::deserialize(deserializer)?;
    if !is_app_name_valid(&val) {
        return Err(serde::de::Error::custom(format!(
            "Invalid Webrogue application name: \"{}\"",
            val,
        )));
    }
    Ok(val)
}

fn validate_app_id<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = String::deserialize(deserializer)?;
    if !is_app_id_valid(&val) {
        return Err(serde::de::Error::custom(format!(
            "Invalid Webrogue application ID: \"{}\"",
            val,
        )));
    }
    Ok(val)
}

impl Config {
    pub fn strip(self) -> Self {
        Self {
            name: self.name,
            id: self.id,
            main: self.main,
            filesystem: self.filesystem.map(|filesystem| filesystem.strip()),
            icons: self.icons.map(|icons| icons.strip()),
            version: self.version,
            env: self.env,
            args: self.args,
            graphics_api: self.graphics_api,
        }
    }

    pub fn vulkan_rendering_requirement(&self) -> SoftRequirement {
        self.graphics_api
            .as_ref()
            .and_then(|graphics_api| graphics_api.vulkan.clone())
            .unwrap_or(SoftRequirement::Disabled)
    }

    pub fn software_rendering_requirement(&self) -> HardRequirement {
        self.graphics_api
            .as_ref()
            .and_then(|graphics_api| graphics_api.software.clone())
            .unwrap_or(HardRequirement::Disabled)
    }

    pub fn webgpu_rendering_requirement(&self) -> HardRequirement {
        self.graphics_api
            .as_ref()
            .and_then(|graphics_api| graphics_api.webgpu.clone())
            .unwrap_or(HardRequirement::Disabled)
    }

    pub fn any_rendering_requirement(&self) -> bool {
        self.vulkan_rendering_requirement()
            .to_bool_option()
            .unwrap_or(false)
            || self.software_rendering_requirement().to_bool()
            || self.webgpu_rendering_requirement().to_bool()
    }

    pub fn light_icon(&self) -> Option<ColoredIcon> {
        self.icons.as_ref()?.light.clone()
    }

    pub fn dark_icon(&self) -> Option<ColoredIcon> {
        self.icons.as_ref()?.dark.clone()
    }

    pub fn default_icon_brightness(&self) -> IconBrightness {
        self.icons
            .as_ref()
            .and_then(|icons| icons.default_brightness.clone())
            .unwrap_or(IconBrightness::LIGHT)
    }

    pub fn android_app_id(&self) -> String {
        self.id.to_ascii_lowercase().replace('-', "_")
    }

    pub fn android_version_code(&self) -> anyhow::Result<u32> {
        if self.version.major > 99 || self.version.minor > 99 || self.version.patch > 99 {
            anyhow::bail!(
                "Android version code overflow: {}.{}.{}",
                self.version.major,
                self.version.minor,
                self.version.patch
            );
        }
        u32::try_from(
            self.version.patch + self.version.minor * 100 + self.version.major * 100 * 100,
        )
        .context("Android version code overflow")
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct FilesystemConfig {
    #[schemars(
        title = "Resources configuration",
        description = "Resources (a.k.a Assets), are read-only files and directories packaged with your application"
    )]
    pub resources: Option<Vec<FilesystemResourceConfig>>,
    #[schemars(
        title = "Persistent storage configuration",
        description = "Persistent storages (a.k.a Volumes), are read-write directories where your application can store data. This data is persisted between runs. Directory is empty by default."
    )]
    pub persistent: Option<Vec<FilesystemPersistentConfig>>,
}
impl FilesystemConfig {
    pub fn strip(self) -> Self {
        Self {
            resources: None,
            persistent: self.persistent.map(|persistent| {
                persistent
                    .into_iter()
                    .map(|persistent| persistent.strip())
                    .collect()
            }),
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct FilesystemResourceConfig {
    #[schemars(
        title = "Path to resource",
        description = "This path must lead to file or directory relatively to directory where your configuration files is stored."
    )]
    pub real_path: String,
    #[schemars(
        title = "Mapped path to resource",
        description = "This is the absolute path where your application can find this resource"
    )]
    pub mapped_path: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct FilesystemPersistentConfig {
    #[schemars(
        title = "Persistent storage name",
        description = "Persistent storages are identified by this name. Same name can be reused to mount the same persistent storage at different paths"
    )]
    #[serde(deserialize_with = "validate_filesystem_persistent_name")]
    pub name: String,
    #[schemars(
        title = "Mapped path to resource",
        description = "This is the absolute path where your application can find this persistent storage"
    )]
    #[serde(deserialize_with = "validate_filesystem_persistent_mapped_dir")]
    pub mapped_path: String,
}
impl FilesystemPersistentConfig {
    pub fn strip(self) -> Self {
        self
    }
}
fn validate_filesystem_persistent_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = String::deserialize(deserializer)?;
    if !is_valid_filename(&val) {
        return Err(serde::de::Error::custom(format!(
            "Invalid persistent directory name: \"{}\"",
            val,
        )));
    }
    Ok(val)
}
fn validate_filesystem_persistent_mapped_dir<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = String::deserialize(deserializer)?;
    let Some(parts) = split_path(&val, 0) else {
        return Err(serde::de::Error::custom(format!(
            "Invalid persistent directory path: \"{}\"",
            val,
        )));
    };
    Ok(parts.join("/"))
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct GraphicsApiConfig {
    #[schemars(
        title = "Enablement of Software rendering API",
        description = "Software rendering (a.k.a framebuffer or blitting) is a way to just display an array of pixels stored directly in memory. This is the simplest and the most widely supported way to present something as it may bypass GPU entirely, but performance is expected to be low."
    )]
    pub software: Option<HardRequirement>,
    #[schemars(
        title = "Enablement of Vulkan API",
        description = "These value determines weather your applications is able to use Vulkan, and weather it depends on it. Some platforms like Web browsers, old/virtualized Windows machines and iOS simulators may not support Vulkan, so your application will fail early if Vulkan is required but unsupported. On the other hand, disabling Vulkan entirely can strip away VirGLRenderer library and save some size of final application."
    )]
    pub vulkan: Option<SoftRequirement>,
    #[schemars(title = "Enablement of WebGPU API")]
    pub webgpu: Option<HardRequirement>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub enum SoftRequirement {
    #[serde(rename = "disabled")]
    Disabled,
    #[serde(rename = "optional")]
    Optional,
    #[serde(rename = "required")]
    Required,
}

impl SoftRequirement {
    pub fn to_bool_option(&self) -> Option<bool> {
        match self {
            SoftRequirement::Disabled => Some(false),
            SoftRequirement::Optional => None,
            SoftRequirement::Required => Some(true),
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub enum HardRequirement {
    #[serde(rename = "disabled")]
    Disabled,
    #[serde(rename = "required")]
    Required,
}

impl HardRequirement {
    pub fn to_bool(&self) -> bool {
        match self {
            HardRequirement::Disabled => false,
            HardRequirement::Required => true,
        }
    }
}
