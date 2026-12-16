use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::DynamicImage;
use webrogue_icons::{IconsData, background_image, insetted_foreground_image};
use webrogue_vfs::{MAIN_WASM_VFS_PATH, VFS, config::Config};

use crate::vscode::example::types::{Requirement, WasmAnalyzeOutput};

wit_bindgen::generate!({
    world: "wrapp-reader",
});

struct WRAPPReader;

impl Guest for WRAPPReader {
    fn analyze(i: AnalyzeInput) -> Result<AnalyzeOutput, String> {
        (|| extract_config(VFS::build_from_path(&i.path)?))().map_err(|e| format!("{:#}", e))
    }
}

fn extract_config(vfs: VFS) -> anyhow::Result<vscode::example::types::AnalyzeOutput> {
    let config = vfs.config();
    let icons_data = IconsData::from_vfs(&vfs)?;

    let wasm_analyze = analyze_wasm(&vfs, &config).map_err(|e| format!("{:#}", e));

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
        android_app_id: config.android_app_id(),
        android_version_code: config.android_version_code()?,
        wasm_analyze: wasm_analyze,
    })
}

fn analyze_wasm(vfs: &VFS, config: &Config) -> anyhow::Result<WasmAnalyzeOutput> {
    fn map_hard_requirement(enabled: bool) -> Requirement {
        if enabled {
            Requirement::Required
        } else {
            Requirement::Disabled
        }
    }

    let wasm = vfs
        .read_as_vec(MAIN_WASM_VFS_PATH)
        .map_err(|_| anyhow::anyhow!("WASM code is missing"))?;

    let output = webrogue_wasm_processing::validate(
        &wasm,
        config.vulkan_rendering_requirement().to_bool_option(),
        true,
    )?;
    let vulkan_rendering_requirement = if output.vulkan {
        if webrogue_wasm_processing::validate(
            &wasm,
            config.vulkan_rendering_requirement().to_bool_option(),
            true,
        )
        .is_ok()
        {
            Requirement::Optional
        } else {
            Requirement::Required
        }
    } else {
        Requirement::Disabled
    };
    Ok(WasmAnalyzeOutput {
        any_rendering_requirement: map_hard_requirement(output.gfx),
        vulkan_rendering_requirement,
        software_rendering_requirement: map_hard_requirement(output.software_rendering),
        webgpu_rendering_requirement: map_hard_requirement(output.webgpu),
    })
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
