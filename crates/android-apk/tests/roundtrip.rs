use std::io::{Cursor, Read, Seek, SeekFrom};

use webrogue_android_apk::{
    ApkConfig, ApkContents, Library, ResFile, SigningKey, SigningLayout, build_signed_to,
    build_unsigned, sign_v2, sign_v2_with_layout, verify_v2,
};

const PACKAGE: &str = "io.github.webrogue.tests.prototype";
const APP_NAME: &str = "Prototype App";

fn config() -> ApkConfig {
    ApkConfig {
        package: PACKAGE.to_owned(),
        version_code: 1_002_003,
        version_name: "1.2.3".to_owned(),
        app_name: APP_NAME.to_owned(),
        debug: false,
        min_sdk: 24,
        target_sdk: 36,
    }
}

fn contents() -> ApkContents {
    ApkContents {
        swrapp: b"dummy wrapp".to_vec().into(),
        libraries: vec![Library {
            abi: "arm64-v8a".to_owned(),
            runtime: b"runtime library".to_vec(),
            aot: b"aot library".to_vec(),
        }],
        res_files: vec![
            ResFile {
                path: "res/drawable/ic_launcher_background.webp".to_owned(),
                data: vec![1],
                deflated: false,
            },
            ResFile {
                path: "res/drawable-night/ic_launcher_background.webp".to_owned(),
                data: vec![2],
                deflated: false,
            },
            ResFile {
                path: "res/drawable/ic_launcher_foreground.webp".to_owned(),
                data: vec![3],
                deflated: false,
            },
            ResFile {
                path: "res/drawable-night/ic_launcher_foreground.webp".to_owned(),
                data: vec![4],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-mdpi/ic_launcher.webp".to_owned(),
                data: vec![5],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-hdpi/ic_launcher.webp".to_owned(),
                data: vec![6],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-xhdpi/ic_launcher.webp".to_owned(),
                data: vec![7],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-xxhdpi/ic_launcher.webp".to_owned(),
                data: vec![8],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-xxxhdpi/ic_launcher.webp".to_owned(),
                data: vec![9],
                deflated: false,
            },
            ResFile {
                path: "res/mipmap-anydpi-v26/ic_launcher.xml".to_owned(),
                data: webrogue_android_apk::adaptive_icon_xml(),
                deflated: true,
            },
        ],
        licenses: b"dummy third-party licenses".to_vec(),
    }
}

#[test]
fn pkcs12_keystore_round_trips() {
    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .expect("generate PKCS#12 test key");
    let params = rcgen::CertificateParams::default();
    let certificate = params.self_signed(&key_pair).expect("self-sign test cert");
    let certificate_der = certificate.der().to_vec();

    let mut store = p12_keystore::KeyStore::new();
    store.add_entry(
        "releasealias",
        p12_keystore::KeyStoreEntry::PrivateKeyChain(p12_keystore::PrivateKeyChain::new(
            "android",
            p12_keystore::PrivateKey::from_der(&key_pair.serialize_der())
                .expect("encode PKCS#8 key"),
            [p12_keystore::Certificate::from_der(&certificate_der).expect("encode certificate")],
        )),
    );
    let keystore = store.writer("storepass").write().expect("write PKCS#12");

    let key = SigningKey::from_keystore(
        &keystore,
        "storepass",
        Some("storepass"),
        Some("releasealias"),
    )
    .expect("load PKCS#12 key");
    let signed = sign_v2(
        build_unsigned(&config(), contents()).expect("build unsigned APK"),
        &key,
    )
    .expect("sign APK with PKCS#12 key");
    verify_v2(&signed).expect("verify PKCS#12-signed APK");
}

#[test]
fn jks_keystore_round_trips() {
    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .expect("generate JKS test key");
    let params = rcgen::CertificateParams::default();
    let certificate = params.self_signed(&key_pair).expect("self-sign test cert");

    let mut store = jks::KeyStore::new();
    store
        .set_private_key_entry(
            "testalias",
            jks::PrivateKeyEntry {
                creation_time: std::time::SystemTime::now(),
                private_key: key_pair.serialize_der(),
                certificate_chain: vec![jks::Certificate {
                    cert_type: "X509".to_owned(),
                    content: certificate.der().to_vec(),
                }],
            },
            b"keypass",
        )
        .expect("add JKS key");
    let mut keystore = Vec::new();
    store
        .store(&mut keystore, b"storepass")
        .expect("write JKS keystore");

    let key = SigningKey::from_keystore(&keystore, "storepass", Some("keypass"), Some("testalias"))
        .expect("load JKS key");
    let signed = sign_v2(
        build_unsigned(&config(), contents()).expect("build unsigned APK"),
        &key,
    )
    .expect("sign APK with JKS key");
    verify_v2(&signed).expect("verify JKS-signed APK");
}

#[test]
fn signed_apk_builds_in_place() {
    let debug_key_path = std::env::temp_dir().join("webrogue-android-apk-test/in-place.p12");
    let _ = std::fs::remove_file(&debug_key_path);
    let key = SigningKey::load_or_generate_debug(&debug_key_path).expect("debug key");

    let mut file = tempfile::tempfile().expect("create temporary APK");
    build_signed_to(&config(), contents(), &key, &mut file).expect("build and sign APK in place");

    file.seek(SeekFrom::Start(0)).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    verify_v2(&bytes).expect("verify in-place signed APK");
    check_alignment(&bytes);
}

#[test]
fn gradle_like_apk_round_trips() {
    let contents = contents();

    let unsigned = build_unsigned(&config(), contents).expect("build unsigned Gradle-like APK");

    let manifest = read_zip(&unsigned, "AndroidManifest.xml");
    let (_strings, _resource_map, elements) = parse_axml(&manifest);
    assert_eq!(elements[0].name, "manifest");
    assert_eq!(
        elements[0].attribute(Some(ANDROID_NS), "compileSdkVersion"),
        Some(&AttrValue::Int(36))
    );
    assert_eq!(
        elements[0].attribute(None, "platformBuildVersionCode"),
        Some(&AttrValue::Int(36))
    );
    assert_eq!(
        elements[0].attribute(None, "platformBuildVersionName"),
        Some(&AttrValue::Int(16))
    );

    let application = elements
        .iter()
        .find(|element| element.name == "application")
        .expect("application element");
    assert_eq!(
        application.attribute(Some(ANDROID_NS), "icon"),
        Some(&AttrValue::Reference(0x7f03_0000))
    );
    assert_eq!(
        application.attribute(Some(ANDROID_NS), "label"),
        Some(&AttrValue::Reference(0x7f04_0000))
    );

    let icon = read_zip(&unsigned, "res/BW.xml");
    let (_strings, _resource_map, icon_elements) = parse_axml(&icon);
    assert_eq!(icon_elements[0].name, "adaptive-icon");
    let foreground = icon_elements
        .iter()
        .find(|element| element.name == "foreground")
        .expect("foreground element");
    assert_eq!(
        foreground.attribute(Some(ANDROID_NS), "drawable"),
        Some(&AttrValue::Reference(0x7f02_0001))
    );
    let background = icon_elements
        .iter()
        .find(|element| element.name == "background")
        .expect("background element");
    assert_eq!(
        background.attribute(Some(ANDROID_NS), "drawable"),
        Some(&AttrValue::Reference(0x7f02_0000))
    );

    let resources = parse_arsc(&read_zip(&unsigned, "resources.arsc"));
    assert_eq!(resources.package_name, PACKAGE);
    assert!(
        resources
            .entries
            .iter()
            .any(|entry| { entry.type_name == "mipmap" && entry.resource_id == 0x7f03_0000 })
    );
    assert!(resources.entries.iter().any(|entry| {
        entry.type_name == "drawable"
            && entry.key_name == "ic_launcher_background"
            && entry.value == "res/A4.webp"
    }));
    assert!(
        resources
            .entries
            .iter()
            .any(|entry| { entry.type_name == "drawable" && entry.value == "res/G4.webp" })
    );
    assert!(
        resources
            .entries
            .iter()
            .any(|entry| { entry.type_name == "mipmap" && entry.value == "res/d2.webp" })
    );
    assert!(
        resources
            .entries
            .iter()
            .any(|entry| { entry.type_name == "mipmap" && entry.value == "res/BW.xml" })
    );
    assert!(
        resources
            .entries
            .iter()
            .any(|entry| entry.type_name == "string" && entry.value == APP_NAME)
    );

    let mut archive = zip::ZipArchive::new(Cursor::new(unsigned.clone())).unwrap();
    let names = (0..archive.len())
        .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        names.first().map(String::as_str),
        Some("META-INF/com/android/build/gradle/app-metadata.properties")
    );
    assert_eq!(names.last().map(String::as_str), Some("resources.arsc"));
    assert_eq!(
        read_zip(&unsigned, "assets/THIRD_PARTY_LICENSES.txt"),
        b"dummy third-party licenses"
    );

    check_alignment(&unsigned);

    let debug_key_path =
        std::env::temp_dir().join("webrogue-android-apk-test/gradle-like-debug.p12");
    let _ = std::fs::remove_file(&debug_key_path);
    let key = SigningKey::load_or_generate_debug(&debug_key_path).expect("debug key");
    let signed = sign_v2_with_layout(unsigned, &key, SigningLayout::GradleLike).expect("sign APK");
    verify_v2(&signed).expect("verify Gradle-like signature");

    let (block_start, block_size) = signing_block_bounds(&signed);
    assert_eq!((block_size + 8) % 4096, 0);
    let mut pairs = &signed[block_start + 8..block_start + 8 + block_size - 24];
    let mut saw_padding = false;
    while pairs.len() >= 12 {
        let pair_len = u64::from_le_bytes(pairs[..8].try_into().unwrap()) as usize;
        let id = u32::from_le_bytes(pairs[8..12].try_into().unwrap());
        if id == 0x4272_6577 {
            saw_padding = true;
        }
        pairs = &pairs[8 + pair_len..];
    }
    assert!(saw_padding, "verity padding block missing");
}

fn signing_block_bounds(apk: &[u8]) -> (usize, usize) {
    let eocd = apk
        .windows(4)
        .rposition(|window| window == b"PK\x05\x06")
        .unwrap();
    let cd_offset = u32_at(apk, eocd + 16) as usize;
    assert_eq!(&apk[cd_offset - 16..cd_offset], b"APK Sig Block 42");
    let block_size =
        u64::from_le_bytes(apk[cd_offset - 24..cd_offset - 16].try_into().unwrap()) as usize;
    (cd_offset - block_size - 8, block_size)
}

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

fn read_zip(data: &[u8], name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data.to_vec())).unwrap();
    let mut file = archive.by_name(name).unwrap();
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut file, &mut out).unwrap();
    out
}

fn check_alignment(data: &[u8]) {
    let mut archive = zip::ZipArchive::new(Cursor::new(data.to_vec())).unwrap();
    for index in 0..archive.len() {
        let file = archive.by_index(index).unwrap();
        let name = file.name().unwrap().to_string();
        let start = file.data_start().unwrap() as usize;
        let alignment = if name.starts_with("lib/") {
            16384
        } else if file.compression() == zip::CompressionMethod::Stored {
            4
        } else {
            1
        };
        assert_eq!(
            start % alignment,
            0,
            "{name} starts at {start}, not aligned to {alignment}"
        );
    }
}

#[derive(Debug, PartialEq)]
enum AttrValue {
    String(String),
    Int(u32),
    Hex(u32),
    Bool(bool),
    Reference(u32),
}

struct Element {
    name: String,
    attributes: Vec<(Option<String>, String, AttrValue)>,
}

impl Element {
    fn attribute(&self, namespace: Option<&str>, name: &str) -> Option<&AttrValue> {
        self.attributes
            .iter()
            .find(|(ns, attr_name, _)| ns.as_deref() == namespace && attr_name.as_str() == name)
            .map(|(_, _, value)| value)
    }
}

fn parse_axml(data: &[u8]) -> (Vec<String>, Vec<u32>, Vec<Element>) {
    assert_eq!(u16_at(data, 0), 0x0003);
    let size = u32_at(data, 4) as usize;
    let mut strings = Vec::new();
    let mut resource_map = Vec::new();
    let mut elements = Vec::new();
    let mut offset = 8;
    while offset < size {
        let chunk_type = u16_at(data, offset);
        let chunk_size = u32_at(data, offset + 4) as usize;
        match chunk_type {
            0x0001 => strings = parse_string_pool(data, offset),
            0x0180 => {
                let count = (chunk_size - 8) / 4;
                resource_map = (0..count)
                    .map(|index| u32_at(data, offset + 8 + index * 4))
                    .collect();
            }
            0x0102 => {
                let header_size = u16_at(data, offset + 2) as usize;
                let extension = offset + header_size;
                let name = strings[u32_at(data, extension + 4) as usize].clone();
                let attribute_start = u16_at(data, extension + 8) as usize;
                let attribute_size = u16_at(data, extension + 10) as usize;
                let attribute_count = u16_at(data, extension + 12) as usize;
                let mut attributes = Vec::new();
                for index in 0..attribute_count {
                    let attribute = extension + attribute_start + index * attribute_size;
                    let namespace = u32_at(data, attribute);
                    let namespace = if namespace == u32::MAX {
                        None
                    } else {
                        Some(strings[namespace as usize].clone())
                    };
                    let attribute_name = strings[u32_at(data, attribute + 4) as usize].clone();
                    let data_type = data[attribute + 15];
                    let value = u32_at(data, attribute + 16);
                    let value = match data_type {
                        0x01 => AttrValue::Reference(value),
                        0x03 => AttrValue::String(strings[value as usize].clone()),
                        0x10 => AttrValue::Int(value),
                        0x11 => AttrValue::Hex(value),
                        0x12 => AttrValue::Bool(value != 0),
                        other => panic!("unexpected AXML value type {other:#x}"),
                    };
                    attributes.push((namespace, attribute_name, value));
                }
                elements.push(Element { name, attributes });
            }
            _ => {}
        }
        offset += chunk_size;
    }
    (strings, resource_map, elements)
}

fn parse_string_pool(data: &[u8], offset: usize) -> Vec<String> {
    let header_size = u16_at(data, offset + 2) as usize;
    let count = u32_at(data, offset + 8) as usize;
    let flags = u32_at(data, offset + 16);
    let strings_start = u32_at(data, offset + 20) as usize;
    let mut strings = Vec::with_capacity(count);
    if flags & 0x100 != 0 {
        for index in 0..count {
            let relative = u32_at(data, offset + header_size + index * 4) as usize;
            let mut cursor = offset + strings_start + relative;
            let (_, next) = read_utf8_len(data, cursor);
            cursor = next;
            let (length, next) = read_utf8_len(data, cursor);
            cursor = next;
            strings.push(String::from_utf8(data[cursor..cursor + length].to_vec()).unwrap());
        }
    } else {
        for index in 0..count {
            let relative = u32_at(data, offset + header_size + index * 4) as usize;
            let mut cursor = offset + strings_start + relative;
            let mut length = u16_at(data, cursor) as usize;
            cursor += 2;
            if length & 0x8000 != 0 {
                length = ((length & 0x7fff) << 16) | u16_at(data, cursor) as usize;
                cursor += 2;
            }
            let units = (0..length)
                .map(|unit| u16_at(data, cursor + unit * 2))
                .collect::<Vec<_>>();
            strings.push(String::from_utf16(&units).unwrap());
        }
    }
    strings
}

fn read_utf8_len(data: &[u8], offset: usize) -> (usize, usize) {
    let first = data[offset];
    if first & 0x80 != 0 {
        (
            (((first & 0x7f) as usize) << 8) | data[offset + 1] as usize,
            offset + 2,
        )
    } else {
        (first as usize, offset + 1)
    }
}

struct ParsedResources {
    package_name: String,
    entries: Vec<ParsedEntry>,
}

struct ParsedEntry {
    type_name: String,
    key_name: String,
    value: String,
    resource_id: u32,
}

fn parse_arsc(data: &[u8]) -> ParsedResources {
    assert_eq!(u16_at(data, 0), 0x0002);
    assert_eq!(u32_at(data, 8), 1); // one package
    let global_pool_size = u32_at(data, 12 + 4) as usize;
    let package = 12 + global_pool_size;
    assert_eq!(u16_at(data, package), 0x0200);

    let package_size = u32_at(data, package + 4) as usize;
    let package_id = u32_at(data, package + 8);
    let package_name = data[package + 12..package + 12 + 256]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .map(|unit| char::from_u32(unit as u32).unwrap())
        .collect::<String>();
    let type_strings_offset = u32_at(data, package + 268) as usize;
    let key_strings_offset = u32_at(data, package + 276) as usize;
    let type_strings = parse_string_pool(data, package + type_strings_offset);
    let key_strings = parse_string_pool(data, package + key_strings_offset);
    let global_strings = parse_string_pool(data, 12);

    let mut entries = Vec::new();
    let mut offset = package + u16_at(data, package + 2) as usize;
    let end = package + package_size;
    while offset < end {
        let chunk_type = u16_at(data, offset);
        let chunk_size = u32_at(data, offset + 4) as usize;
        if chunk_type == 0x0201 {
            let type_id = data[offset + 8] as usize;
            let entry_count = u32_at(data, offset + 12) as usize;
            let entries_start = u32_at(data, offset + 16) as usize;
            let header_size = u16_at(data, offset + 2) as usize;
            let type_name = type_strings[type_id - 1].clone();
            for index in 0..entry_count {
                let entry_offset = u32_at(data, offset + header_size + index * 4) as usize;
                let entry = offset + entries_start + entry_offset;
                let entry_size = u16_at(data, entry) as usize;
                let key = u32_at(data, entry + 4) as usize;
                let value_offset = entry + entry_size;
                assert_eq!(data[value_offset + 3], 0x03); // TYPE_STRING
                let value = u32_at(data, value_offset + 4) as usize;
                entries.push(ParsedEntry {
                    type_name: type_name.clone(),
                    key_name: key_strings[key].clone(),
                    value: global_strings[value].clone(),
                    resource_id: (package_id << 24) | ((type_id as u32) << 16),
                });
            }
        }
        offset += chunk_size;
    }

    ParsedResources {
        package_name,
        entries,
    }
}

fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap())
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
