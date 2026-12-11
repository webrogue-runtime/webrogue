use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::DynamicImage;
use webrogue_icons::{IconsData, background_image, insetted_foreground_image};
use webrogue_vfs::VFS;

use crate::vscode::example::types::Requirement;

wit_bindgen::generate!({
    world: "wrapp-reader",
});

struct WRAPPReader;

impl Guest for WRAPPReader {
    fn analyze(i: AnalyzeInput) -> AnalyzeOutputResult {
        let result: anyhow::Result<vscode::example::types::AnalyzeOutput> =
            (|| extract_config(VFS::build_from_path(&i.path)?))();
        match result {
            Ok(output) => AnalyzeOutputResult::Success(output),
            Err(e) => AnalyzeOutputResult::Error(format!("{:#}", e)),
        }
    }
}

fn extract_config(vfs: VFS) -> anyhow::Result<vscode::example::types::AnalyzeOutput> {
    let config = vfs.config();
    let icons_data = IconsData::from_vfs(&vfs)?;

    let android_light_icon_bytes = &icons_data.light_bytes;
    let android_light_icon_config = &icons_data.light_config;
    let android_dark_icon_bytes = &icons_data.dark_bytes;
    let android_dark_icon_config = &icons_data.dark_config;

    Ok(vscode::example::types::AnalyzeOutput {
        id: config.id.clone(),
        name: config.name.clone(),
        version: config.version.to_string(),
        window_light_icon_data_url: vfs
            .get_window_icon(false)
            .map(|icon| as_data_url(&DynamicImage::ImageRgba8(icon)).map(Some))
            .unwrap_or(Ok(None))?,
        window_dark_icon_data_url: vfs
            .get_window_icon(true)
            .map(|icon| as_data_url(&DynamicImage::ImageRgba8(icon)).map(Some))
            .unwrap_or(Ok(None))?,
        windows_icon_data_url: as_data_url(&icons_data.windows_icon()?)?,
        android_light_icon_data_url: as_data_url(&insetted_foreground_image(
            android_light_icon_config,
            android_light_icon_bytes,
            1024,
        )?)?,
        android_light_background_data_url: as_data_url(&background_image(
            android_light_icon_config,
            1024,
        )?)?,
        android_dark_icon_data_url: as_data_url(&insetted_foreground_image(
            android_dark_icon_config,
            android_dark_icon_bytes,
            1024,
        )?)?,
        android_dark_background_data_url: as_data_url(&background_image(
            android_dark_icon_config,
            1024,
        )?)?,
        vulkan_rendering_requirement: map_soft_rendering_requirement(
            config.vulkan_rendering_requirement(),
        ),
        software_rendering_requirement: map_hard_rendering_requirement(
            config.software_rendering_requirement(),
        ),
        android_app_id: config.android_app_id(),
        android_version_code: config.android_version_code()?,
    })
}

fn map_soft_rendering_requirement(
    rendering_requirement: webrogue_vfs::config::SoftRequirement,
) -> Requirement {
    match rendering_requirement {
        webrogue_vfs::config::SoftRequirement::Disabled => Requirement::Disabled,
        webrogue_vfs::config::SoftRequirement::Optional => Requirement::Optional,
        webrogue_vfs::config::SoftRequirement::Required => Requirement::Required,
    }
}

fn map_hard_rendering_requirement(
    rendering_requirement: webrogue_vfs::config::HardRequirement,
) -> Requirement {
    match rendering_requirement {
        webrogue_vfs::config::HardRequirement::Disabled => Requirement::Disabled,
        webrogue_vfs::config::HardRequirement::Required => Requirement::Required,
    }
}

fn as_data_url(image: &DynamicImage) -> anyhow::Result<String> {
    let mut icon_data = Vec::new();
    image
        .resize(1024, 1024, image::imageops::FilterType::Lanczos3)
        .write_with_encoder(image::codecs::png::PngEncoder::new(Cursor::new(
            &mut icon_data,
        )))?;
    Ok(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(icon_data)
    ))
}

export!(WRAPPReader);
