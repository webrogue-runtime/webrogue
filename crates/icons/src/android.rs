use std::io::Write as _;

use crate::{background_image, combined_image, foreground_image, utils::solid_color};

/// One generated Android icon resource: `<directory>`, `<file name>`, bytes.
pub type AndroidIconFile = (&'static str, &'static str, Vec<u8>);

fn encode_icon(icon_image: &image::DynamicImage, size: u32) -> anyhow::Result<Vec<u8>> {
    let mut output = std::io::Cursor::new(Vec::new());
    icon_image
        .resize(size, size, image::imageops::FilterType::Lanczos3)
        .write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut output))?;
    Ok(output.into_inner())
}

/// Generates all Android icon WebP files in memory.
pub fn generate_icons_in_memory(
    icons_data: &crate::IconsData,
) -> anyhow::Result<Vec<AndroidIconFile>> {
    let mut files = Vec::new();

    {
        let default_icon_config = icons_data.default_config().clone();
        let default_icon_bytes = icons_data.default_bytes().to_vec();

        let icon = combined_image(&default_icon_config, &default_icon_bytes, 1024)?;

        for (dir, size) in [
            ("mipmap-hdpi", 72),
            ("mipmap-mdpi", 48),
            ("mipmap-xhdpi", 96),
            ("mipmap-xxhdpi", 144),
            ("mipmap-xxxhdpi", 192),
        ] {
            files.push((dir, "ic_launcher.webp", encode_icon(&icon, size)?));
        }
    }

    {
        let light_icon_config = icons_data.light_config.clone();
        let light_icon_bytes = icons_data.light_bytes.to_vec();

        let dark_icon_config = icons_data.dark_config.clone();
        let dark_icon_bytes = icons_data.dark_bytes.to_vec();

        for (dirname, icon_config, icon_bytes) in [
            ("drawable", light_icon_config, light_icon_bytes),
            ("drawable-night", dark_icon_config, dark_icon_bytes),
        ] {
            let mut icon = solid_color(1024, 1024, 0, 0, 0, 0);
            crate::utils::blend(
                foreground_image(&icon_bytes)?,
                &mut icon,
                (1024_f32 * (1.0 - icon_config.inset) * (2.0 / 3.0)) as u32,
            );
            files.push((
                dirname,
                "ic_launcher_foreground.webp",
                encode_icon(&icon, 1024)?,
            ));
            files.push((
                dirname,
                "ic_launcher_background.webp",
                encode_icon(&background_image(&icon_config, 1024)?, 1024)?,
            ));
        }
    }

    Ok(files)
}

/// Generates the Android icon resource tree on disk. Used by the Gradle path,
/// which needs a real resource directory for `aapt2`.
pub fn generate_icons(
    build_dir: &std::path::Path,
    icons_data: &crate::IconsData,
) -> anyhow::Result<()> {
    let res_dir = build_dir.join("app").join("src").join("main").join("res");

    for (directory, file_name, data) in generate_icons_in_memory(icons_data)? {
        let dir_path = res_dir.join(directory);
        std::fs::create_dir_all(&dir_path)?;
        std::fs::write(dir_path.join(file_name), data)?;
    }

    for filename in ["ic_launcher.xml", "ic_launcher_round.xml"] {
        write_xml(
            &res_dir.join("mipmap-anydpi-v26").join(filename),
            r#"
<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <foreground android:drawable="@drawable/ic_launcher_foreground"/>
    <background android:drawable="@drawable/ic_launcher_background"/>
</adaptive-icon>
"#
            .to_string(),
        )?;
    }

    Ok(())
}

fn write_xml(path: &std::path::Path, data: String) -> anyhow::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::File::create(path)?.write_all(data.trim().as_bytes())?;
    Ok(())
}
