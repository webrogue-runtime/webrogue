#![cfg(all(
    feature = "compile",
    any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64"),
            any(target_env = "gnu", target_env = "musl")
        ),
        all(
            target_os = "windows",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )
))]

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

const ANDROID_KEYSTORE_PASSWORD: &str = "webrogue-test";
const ANDROID_KEYSTORE_ALIAS: &str = "webrogue";

#[test]
fn linux_app_built_from_wrapp_matches_app_built_from_webrogue_json() {
    let libc_artifact = if linux_libc() == "musl" {
        "musllibc"
    } else {
        "gnulibc"
    };
    let common = format!("linux-{}cpu-{libc_artifact}", host_arch());
    let variant_prefix = format!("{common}-");
    if !artifacts_available("Linux", &[common.as_str()], &[variant_prefix.as_str()]) {
        return;
    }

    let temporary_dir = tempfile::tempdir().expect("create temporary directory");

    let from_json = temporary_dir.path().join("from_json");
    compile_linux_app(&fixture_config(), &from_json);

    let from_wrapp = temporary_dir.path().join("from_wrapp");
    compile_linux_app(&pack_resources_fixture(temporary_dir.path()), &from_wrapp);

    assert_apps_byte_identical(&from_json, &from_wrapp, "Linux");
}

#[test]
fn windows_app_built_from_wrapp_matches_app_built_from_webrogue_json() {
    let common = format!("windows-{}cpu", host_arch());
    let variant_prefix = format!("{common}-");
    if !artifacts_available("Windows", &[common.as_str()], &[variant_prefix.as_str()]) {
        return;
    }

    let temporary_dir = tempfile::tempdir().expect("create temporary directory");

    let from_json = temporary_dir.path().join("from_json");
    compile_windows_app(&fixture_config(), &from_json);

    let from_wrapp = temporary_dir.path().join("from_wrapp");
    compile_windows_app(&pack_resources_fixture(temporary_dir.path()), &from_wrapp);

    assert_apps_byte_identical(&from_json, &from_wrapp, "Windows");
}

#[test]
fn android_app_built_from_wrapp_matches_app_built_from_webrogue_json() {
    if !artifacts_available(
        "Android",
        &[],
        &["android-aarch64cpu-", "android-x86_64cpu-"],
    ) {
        return;
    }

    let temporary_dir = tempfile::tempdir().expect("create temporary directory");

    let keystore = temporary_dir.path().join("release.p12");
    generate_android_keystore(&keystore);
    let wrapp = pack_resources_fixture(temporary_dir.path());

    let from_json = temporary_dir.path().join("from_json");
    compile_android_app(&fixture_config(), &from_json, &keystore);

    let from_wrapp = temporary_dir.path().join("from_wrapp");
    compile_android_app(&wrapp, &from_wrapp, &keystore);

    assert_apps_byte_identical(&from_json, &from_wrapp, "Android");
}

fn fixture_config() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resources/webrogue.json")
}

fn artifacts_dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("aot_artifacts")
}

fn host_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    }
}

fn linux_libc() -> &'static str {
    if cfg!(target_env = "musl") {
        "musl"
    } else {
        "glibc"
    }
}

fn artifacts_available(platform: &str, exact: &[&str], prefixes: &[&str]) -> bool {
    let artifacts = artifacts_dir();
    let mut missing: Vec<String> = exact
        .iter()
        .filter(|name| !artifacts.join(name).is_dir())
        .map(|name| (*name).to_owned())
        .collect();

    if !prefixes.is_empty() {
        let entry_names: Vec<String> = std::fs::read_dir(&artifacts)
            .map(|entries| {
                entries
                    .filter_map(|entry| {
                        let entry = entry.ok()?;
                        entry.file_name().into_string().ok()
                    })
                    .collect()
            })
            .unwrap_or_default();
        for prefix in prefixes {
            if !entry_names.iter().any(|name| name.starts_with(prefix)) {
                missing.push(format!("{prefix}*"));
            }
        }
    }

    if missing.is_empty() {
        true
    } else {
        eprintln!(
            "skipping {platform} byte-exactness test: missing AOT artifacts in {}: {}",
            artifacts.display(),
            missing.join(", "),
        );
        false
    }
}

fn webrogue_command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_webrogue"))
}

fn pack_resources_fixture(output_dir: &Path) -> PathBuf {
    let wrapp = output_dir.join("resources.wrapp");
    let output = webrogue_command()
        .arg("pack")
        .arg(fixture_config())
        .arg(&wrapp)
        .output()
        .expect("pack resources fixture");
    assert_success(&output, "pack resources fixture");
    assert!(wrapp.is_file(), "pack did not produce {}", wrapp.display());
    wrapp
}

fn compile_linux_app(input: &Path, output: &Path) {
    let libc = linux_libc();
    let arch = host_arch();
    let compile_output = webrogue_command()
        .arg("compile")
        .arg("linux")
        .arg(input)
        .arg(output)
        .arg("--libc")
        .arg(libc)
        .arg("--arch")
        .arg(arch)
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts_dir())
        .output()
        .expect("compile Linux app");
    assert_success(&compile_output, "compile Linux app");
}

fn compile_windows_app(input: &Path, output: &Path) {
    let arch = host_arch();
    let compile_output = webrogue_command()
        .arg("compile")
        .arg("windows")
        .arg(input)
        .arg(output)
        .arg("--console")
        .arg("--arch")
        .arg(arch)
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts_dir())
        .output()
        .expect("compile Windows app");
    assert_success(&compile_output, "compile Windows app");
}

fn generate_android_keystore(path: &Path) {
    let output = webrogue_command()
        .arg("android-gen-key")
        .arg(path)
        .arg("--alias")
        .arg(ANDROID_KEYSTORE_ALIAS)
        .arg("--password")
        .arg(ANDROID_KEYSTORE_PASSWORD)
        .arg("--common-name")
        .arg("Webrogue Test")
        .arg("--organization-name")
        .arg("Webrogue")
        .arg("--country-name")
        .arg("US")
        .output()
        .expect("run webrogue android-gen-key");
    assert_success(&output, "generate RSA test keystore");
}

fn compile_android_app(input: &Path, output: &Path, keystore: &Path) {
    let compile_output = webrogue_command()
        .arg("compile")
        .arg("android")
        .arg(input)
        .arg(output)
        .arg("--arch")
        .arg("aarch64,x86_64")
        .arg("--experimental-no-gradle")
        .arg("--keystore-path")
        .arg(keystore)
        .arg("--store-password")
        .arg(ANDROID_KEYSTORE_PASSWORD)
        .arg("--key-password")
        .arg(ANDROID_KEYSTORE_PASSWORD)
        .arg("--key-alias")
        .arg(ANDROID_KEYSTORE_ALIAS)
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts_dir())
        .env_remove("ANDROID_SDK_ROOT")
        .env_remove("ANDROID_HOME")
        .env_remove("JAVA_HOME")
        .output()
        .expect("compile Android app");
    assert_success(&compile_output, "compile Android app");
}

fn assert_apps_byte_identical(from_json: &Path, from_wrapp: &Path, platform: &str) {
    assert_ne!(from_json, from_wrapp);

    let from_json = std::fs::read(from_json).unwrap();
    let from_wrapp = std::fs::read(from_wrapp).unwrap();

    if from_json != from_wrapp {
        let first_difference = from_json
            .iter()
            .zip(from_wrapp.iter())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| from_json.len().min(from_wrapp.len()));

        panic!(
            "{platform} app built from webrogue.json is not byte-identical to the app built from the packed WRAPP: file contents differ ({} vs {} bytes, first differing byte at offset {})\n  webrogue.json: {}\n  WRAPP:         {}",
            from_json.len(),
            from_wrapp.len(),
            first_difference,
            hex_context(&from_json, first_difference),
            hex_context(&from_wrapp, first_difference),
        );
    }
}

fn hex_context(bytes: &[u8], offset: usize) -> String {
    let start = offset.saturating_sub(16);
    let end = (offset + 32).min(bytes.len());
    if start >= end {
        return "<eof>".to_owned();
    }
    let hex: Vec<String> = bytes[start..end]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("[{start}..{end}] {}", hex.join(" "))
}

fn assert_success(output: &Output, operation: &str) {
    assert!(
        output.status.success(),
        "{operation} failed with {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
