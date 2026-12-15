//! Pure-Rust Android APK assembly and APK Signature Scheme v2 signing.
//!
//! The crate intentionally implements only what Webrogue needs: a generated
//! manifest, a resource table, ZIP packing with Android alignment, and v2
//! signing. It has no Java or Android SDK dependency.

pub mod arsc;
pub mod axml;
mod manifest;
mod obfuscate;
mod sign;
mod string_pool;
pub mod zip;

pub use sign::{
    SigningKey, SigningLayout, generate_pkcs12, sign_v2, sign_v2_in_place, sign_v2_with_layout,
    verify_v2,
};

/// A file that is part of the Android resource tree.
pub struct ResFile {
    /// Path inside the APK, for example `res/mipmap-mdpi/ic_launcher.webp`.
    pub path: String,
    pub data: Vec<u8>,
    /// Whether the file should be deflated in the ZIP.
    pub deflated: bool,
}

pub struct ApkConfig {
    /// Final Android application id (including a `.dev` suffix for debug builds).
    pub package: String,
    pub version_code: u32,
    pub version_name: String,
    pub app_name: String,
    pub debug: bool,
    pub min_sdk: u32,
    pub target_sdk: u32,
}

pub struct Library {
    /// Android ABI directory name, for example `arm64-v8a` or `x86_64`.
    pub abi: String,
    pub runtime: Vec<u8>,
    pub aot: Vec<u8>,
}

pub struct ApkContents {
    /// Stripped WRAPP archive. It can live in a temporary file because it may be
    /// several gigabytes large.
    pub swrapp: zip::Data,
    pub libraries: Vec<Library>,
    /// Icon resources.
    pub res_files: Vec<ResFile>,
    /// Third-party license inventory, embedded as
    /// `assets/THIRD_PARTY_LICENSES.txt` when present.
    pub licenses: Vec<u8>,
}

const APP_METADATA: &[u8] = b"appMetadataVersion=1.1\nandroidGradlePluginVersion=9.4.1\n";

/// Resource ID of the generated background drawable.
pub const DRAWABLE_BACKGROUND_RESOURCE_ID: u32 = 0x7f02_0000;
/// Resource ID of the generated foreground drawable.
pub const DRAWABLE_FOREGROUND_RESOURCE_ID: u32 = 0x7f02_0001;

/// Compiles the generated adaptive-icon XML into Android binary XML.
pub fn adaptive_icon_xml() -> Vec<u8> {
    use axml::{Element, Value};

    let root = Element::new("adaptive-icon")
        .line(2)
        .child(Element::new("foreground").line(3).android_attr(
            "drawable",
            Value::Reference(DRAWABLE_FOREGROUND_RESOURCE_ID),
        ))
        .child(Element::new("background").line(4).android_attr(
            "drawable",
            Value::Reference(DRAWABLE_BACKGROUND_RESOURCE_ID),
        ));
    axml::write(&root, &[("android", axml::ANDROID_NS)])
}

/// Builds an unsigned APK in memory.
pub fn build_unsigned(config: &ApkConfig, contents: ApkContents) -> anyhow::Result<Vec<u8>> {
    let mut output = std::io::Cursor::new(Vec::new());
    build_unsigned_to(config, contents, &mut output)?;
    Ok(output.into_inner())
}

/// Builds an unsigned APK into a seekable writer, starting at position zero.
pub fn build_unsigned_to<W: std::io::Write + std::io::Seek>(
    config: &ApkConfig,
    contents: ApkContents,
    output: &mut W,
) -> anyhow::Result<()> {
    use std::io::SeekFrom;

    output.seek(SeekFrom::Start(0))?;

    let manifest = manifest::build(&manifest::ManifestParams {
        package: &config.package,
        version_code: config.version_code,
        version_name: &config.version_name,
        debug: config.debug,
        min_sdk: config.min_sdk,
        target_sdk: config.target_sdk,
        gradle_like: true,
    });

    let mut entries = gradle_like_entries(config, contents, manifest);
    zip::build_to(&mut entries, output)
}

fn gradle_like_entries(
    config: &ApkConfig,
    contents: ApkContents,
    manifest: Vec<u8>,
) -> Vec<zip::Entry> {
    let ApkContents {
        swrapp,
        libraries,
        res_files,
        licenses,
    } = contents;

    let resources = gradle_like_resources(config, &res_files);
    let timestamp = gradle_timestamp();

    let mut entries = vec![
        zip::Entry::new(
            "META-INF/com/android/build/gradle/app-metadata.properties",
            APP_METADATA.to_vec(),
            zip::Method::Deflated,
            1,
        )
        .modified(timestamp)
        .compression_level(9),
    ];

    for library in sorted_libraries(&libraries) {
        entries.push(
            zip::Entry::new(
                format!("lib/{}/libwebrogue.so", library.abi),
                library.runtime.clone(),
                zip::Method::Stored,
                16384,
            )
            .modified(timestamp),
        );
        entries.push(
            zip::Entry::new(
                format!("lib/{}/libwebrogue_aot.so", library.abi),
                library.aot.clone(),
                zip::Method::Stored,
                16384,
            )
            .modified(timestamp),
        );
    }

    entries.push(
        zip::Entry::new("assets/aot.swrapp", swrapp, zip::Method::Stored, 4).modified(timestamp),
    );

    entries.push(
        zip::Entry::new(
            "assets/THIRD_PARTY_LICENSES.txt",
            licenses,
            zip::Method::Deflated,
            1,
        )
        .modified(timestamp)
        .compression_level(9),
    );

    entries.push(
        zip::Entry::new("AndroidManifest.xml", manifest, zip::Method::Deflated, 1)
            .modified(timestamp)
            .compression_level(9)
            .aapt2(),
    );

    let res_file_count = res_files.len();
    let mut res_files = res_files
        .into_iter()
        .map(|file| {
            (
                obfuscate::shorten_resource_path(&file.path, res_file_count),
                file,
            )
        })
        .collect::<Vec<_>>();
    res_files.sort_by(|left, right| left.0.cmp(&right.0));
    for (path, file) in res_files {
        let (method, alignment) = if file.deflated {
            (zip::Method::Deflated, 1)
        } else {
            (zip::Method::Stored, 4)
        };
        let mut entry = zip::Entry::new(path, file.data, method, alignment)
            .modified(timestamp)
            .aapt2();
        if file.deflated {
            entry = entry.compression_level(9);
        }
        entries.push(entry);
    }

    entries.push(
        zip::Entry::new("resources.arsc", resources, zip::Method::Stored, 4)
            .modified(timestamp)
            .aapt2(),
    );

    entries
}

/// Orders native libraries by ABI name, matching the order in which the Android
/// Gradle Plugin adds `jniLibs` to an APK regardless of `--arch` order.
fn sorted_libraries(libraries: &[Library]) -> Vec<&Library> {
    let mut libraries = libraries.iter().collect::<Vec<_>>();
    libraries.sort_by(|left, right| left.abi.cmp(&right.abi));
    libraries.dedup_by(|left, right| left.abi == right.abi);
    libraries
}

fn gradle_like_resources(config: &ApkConfig, res_files: &[ResFile]) -> Vec<u8> {
    let mut table = arsc::ResourceTableBuilder::new(config.package.clone());
    // These IDs reproduce the type numbering of an aapt2-generated table.
    // Sorted resource paths put `ic_launcher_background` before
    // `ic_launcher_foreground`, which is what `adaptive_icon_xml` references.
    table.add_type(2, "drawable");
    table.add_type(3, "mipmap");
    table.add_type(4, "string");

    let mut files = res_files.iter().collect::<Vec<_>>();
    files.sort_by(|left, right| left.path.cmp(&right.path));
    for file in files {
        if let Some((type_id, type_name, key, resource_config)) = classify_res(&file.path) {
            let path = obfuscate::shorten_resource_path(&file.path, res_files.len());
            table.add_with_config(type_id, type_name, &key, &path, resource_config);
        }
    }
    table.add_with_config(
        4,
        "string",
        "app_name",
        &normalize_string_resource(&config.app_name),
        arsc::Config::Default,
    );
    table.build()
}

/// Mirrors aapt2's whitespace handling for string resources: leading and
/// trailing whitespace is removed and inner runs are collapsed into a single
/// space.
fn normalize_string_resource(value: &str) -> String {
    let mut normalized = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_ascii_whitespace() {
            if !normalized.is_empty() && !normalized.ends_with(' ') {
                normalized.push(' ');
            }
        } else {
            normalized.push(character);
        }
    }
    while normalized.ends_with(' ') {
        normalized.pop();
    }
    normalized
}

fn classify_res(path: &str) -> Option<(u8, &'static str, String, arsc::Config)> {
    let rest = path.strip_prefix("res/")?;
    let (directory, file_name) = rest.split_once('/')?;
    let key = file_name.rsplit_once('.')?.0.to_owned();
    let (type_id, type_name, config) = match directory {
        "drawable" => (2, "drawable", arsc::Config::Default),
        "drawable-night" => (2, "drawable", arsc::Config::Night),
        "mipmap-mdpi" => (3, "mipmap", arsc::Config::Density(160)),
        "mipmap-hdpi" => (3, "mipmap", arsc::Config::Density(240)),
        "mipmap-xhdpi" => (3, "mipmap", arsc::Config::Density(320)),
        "mipmap-xxhdpi" => (3, "mipmap", arsc::Config::Density(480)),
        "mipmap-xxxhdpi" => (3, "mipmap", arsc::Config::Density(640)),
        "mipmap-anydpi-v26" => (3, "mipmap", arsc::Config::AnyDpiV26),
        _ => return None,
    };
    Some((type_id, type_name, key, config))
}

fn gradle_timestamp() -> zip::DateTime {
    zip::DateTime::from_date_and_time(1981, 1, 1, 1, 1, 2).expect("valid DOS timestamp")
}

/// Convenience helper: build and v2-sign an APK in memory.
pub fn build_signed(
    config: &ApkConfig,
    contents: ApkContents,
    key: &SigningKey,
) -> anyhow::Result<Vec<u8>> {
    let unsigned = build_unsigned(config, contents)?;
    sign_v2_with_layout(unsigned, key, SigningLayout::GradleLike)
}

/// Builds and signs an APK directly in the destination file.
pub fn build_signed_to(
    config: &ApkConfig,
    contents: ApkContents,
    key: &SigningKey,
    output: &mut std::fs::File,
) -> anyhow::Result<()> {
    use std::io::{Seek as _, SeekFrom};

    output.seek(SeekFrom::Start(0))?;
    output.set_len(0)?;
    build_unsigned_to(config, contents, output)?;
    sign_v2_in_place(output, key, SigningLayout::GradleLike)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_app_names_like_aapt2() {
        assert_eq!(normalize_string_resource("  spaced  name  "), "spaced name");
        assert_eq!(
            normalize_string_resource("Ünïcode 应用 Test"),
            "Ünïcode 应用 Test"
        );
        assert_eq!(normalize_string_resource("   "), "");
        assert_eq!(normalize_string_resource("a\tb\nc"), "a b c");
    }

    #[test]
    fn orders_and_deduplicates_libraries_by_abi() {
        let libraries = vec![
            Library {
                abi: "x86_64".to_owned(),
                runtime: Vec::new(),
                aot: Vec::new(),
            },
            Library {
                abi: "arm64-v8a".to_owned(),
                runtime: Vec::new(),
                aot: Vec::new(),
            },
            Library {
                abi: "x86_64".to_owned(),
                runtime: Vec::new(),
                aot: Vec::new(),
            },
        ];
        let abis = sorted_libraries(&libraries)
            .into_iter()
            .map(|library| library.abi.clone())
            .collect::<Vec<_>>();
        assert_eq!(abis, ["arm64-v8a", "x86_64"]);
    }
}
