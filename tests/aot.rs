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
    collections::{BTreeMap, BTreeSet},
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
    let output = temporary_dir.path().join("resources-app");

    let from_json = snapshot_app(&compile_linux_app(&fixture_config(), &output));
    let wrapp = pack_resources_fixture(temporary_dir.path());
    std::fs::remove_file(&output).expect("remove app built from webrogue.json");
    let from_wrapp = snapshot_app(&compile_linux_app(&wrapp, &output));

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
    let output = temporary_dir.path().join("resources-app.exe");

    let from_json = snapshot_app(&compile_windows_app(&fixture_config(), &output));
    let wrapp = pack_resources_fixture(temporary_dir.path());
    std::fs::remove_file(&output).expect("remove app built from webrogue.json");
    let from_wrapp = snapshot_app(&compile_windows_app(&wrapp, &output));

    assert_apps_byte_identical(&from_json, &from_wrapp, "Windows");
}

#[test]
#[cfg(target_os = "macos")]
fn macos_app_built_from_wrapp_matches_app_built_from_webrogue_json() {
    if !artifacts_available("macOS", &["xcode"], &[]) {
        return;
    }

    let temporary_dir = tempfile::tempdir().expect("create temporary directory");
    let build_dir = temporary_dir.path().join("macos-project");

    let from_json = snapshot_app(&compile_macos_app(&fixture_config(), &build_dir));
    let wrapp = pack_resources_fixture(temporary_dir.path());
    std::fs::remove_dir_all(&build_dir).expect("remove Xcode project built from webrogue.json");
    let from_wrapp = snapshot_app(&compile_macos_app(&wrapp, &build_dir));

    assert_apps_byte_identical(&from_json, &from_wrapp, "macOS");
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
    let output = temporary_dir.path().join("resources.apk");

    let keystore = temporary_dir.path().join("release.p12");
    generate_android_keystore(&keystore);

    let from_json = snapshot_app(&compile_android_app(&fixture_config(), &output, &keystore));
    let wrapp = pack_resources_fixture(temporary_dir.path());
    std::fs::remove_file(&output).expect("remove APK built from webrogue.json");
    let from_wrapp = snapshot_app(&compile_android_app(&wrapp, &output, &keystore));

    assert_apps_byte_identical(&from_json, &from_wrapp, "Android");
}

#[test]
#[cfg(target_os = "macos")]
fn ios_app_built_from_wrapp_matches_app_built_from_webrogue_json() {
    if !artifacts_available("iOS", &["xcode"], &[]) {
        return;
    }

    let temporary_dir = tempfile::tempdir().expect("create temporary directory");
    let build_dir = temporary_dir.path().join("ios-project");

    let from_json = snapshot_app(&compile_ios_app(&fixture_config(), &build_dir));
    let wrapp = pack_resources_fixture(temporary_dir.path());
    std::fs::remove_dir_all(&build_dir).expect("remove Xcode project built from webrogue.json");
    let from_wrapp = snapshot_app(&compile_ios_app(&wrapp, &build_dir));

    assert_apps_byte_identical(&from_json, &from_wrapp, "iOS");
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

fn compile_linux_app(input: &Path, output: &Path) -> PathBuf {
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
    output.to_path_buf()
}

fn compile_windows_app(input: &Path, output: &Path) -> PathBuf {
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
    output.to_path_buf()
}

#[cfg(target_os = "macos")]
fn compile_macos_app(input: &Path, build_dir: &Path) -> PathBuf {
    compile_xcode_app(input, build_dir, "macos", &[], "macOS")
}

#[cfg(target_os = "macos")]
fn compile_ios_app(input: &Path, build_dir: &Path) -> PathBuf {
    compile_xcode_app(input, build_dir, "ios", &["--simulator"], "iOS")
}

#[cfg(target_os = "macos")]
fn compile_xcode_app(
    input: &Path,
    build_dir: &Path,
    destination: &str,
    extra_args: &[&str],
    platform: &str,
) -> PathBuf {
    let compile_output = webrogue_command()
        .arg("compile")
        .arg("xcode")
        .arg(input)
        .arg(build_dir)
        .arg(destination)
        .args(extra_args)
        .arg("--config")
        .arg("local")
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts_dir())
        .output()
        .expect("compile Xcode app");
    assert_success(&compile_output, &format!("compile {platform} app"));

    let app = build_dir.join("Output.app");
    assert!(
        app.is_dir(),
        "{platform} compiler did not produce {}",
        app.display()
    );
    app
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

fn compile_android_app(input: &Path, output: &Path, keystore: &Path) -> PathBuf {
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
    output.to_path_buf()
}

#[derive(PartialEq)]
enum AppEntry {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
}

type AppSnapshot = BTreeMap<PathBuf, AppEntry>;

fn snapshot_app(app: &Path) -> AppSnapshot {
    let mut snapshot = BTreeMap::new();
    if app.is_dir() {
        snapshot_app_dir(app, app, &mut snapshot);
    } else {
        let name = app
            .file_name()
            .map(|name| PathBuf::from(name.to_os_string()))
            .unwrap_or_else(|| PathBuf::from("app"));
        let contents = std::fs::read(app)
            .unwrap_or_else(|error| panic!("read app {}: {error}", app.display()));
        snapshot.insert(name, AppEntry::File(contents));
    }
    assert!(!snapshot.is_empty(), "app {} is empty", app.display());
    snapshot
}

fn snapshot_app_dir(root: &Path, dir: &Path, snapshot: &mut AppSnapshot) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read app directory {}: {error}", dir.display()));
    for entry in entries {
        let entry = entry.expect("read app directory entry");
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .expect("app entry is inside the app")
            .to_path_buf();
        // `actool` embeds per-run data (timestamps/UUIDs) in Assets.car and
        // offers no determinism flag, and _CodeSignature/CodeResources is
        // just the hashes of the bundle's files (including Assets.car), so
        // neither can be byte-identical between two Xcode builds. Everything
        // else in the bundle must still match exactly.
        if relative
            .file_name()
            .is_some_and(|name| name == "Assets.car")
            || relative.ends_with("_CodeSignature/CodeResources")
        {
            continue;
        }
        let file_type = entry.file_type().expect("read app entry type");
        if file_type.is_symlink() {
            let target = std::fs::read_link(&path).expect("read app symlink target");
            snapshot.insert(relative, AppEntry::Symlink(target));
        } else if file_type.is_dir() {
            snapshot.insert(relative, AppEntry::Directory);
            snapshot_app_dir(root, &path, snapshot);
        } else {
            let contents = std::fs::read(&path)
                .unwrap_or_else(|error| panic!("read app file {}: {error}", path.display()));
            snapshot.insert(relative, AppEntry::File(contents));
        }
    }
}

fn assert_apps_byte_identical(from_json: &AppSnapshot, from_wrapp: &AppSnapshot, platform: &str) {
    if from_json == from_wrapp {
        return;
    }

    let mut differences = Vec::new();
    let paths: BTreeSet<&PathBuf> = from_json.keys().chain(from_wrapp.keys()).collect();
    for path in paths {
        match (from_json.get(path), from_wrapp.get(path)) {
            (Some(AppEntry::File(first)), Some(AppEntry::File(second))) if first != second => {
                let first_difference = first
                    .iter()
                    .zip(second.iter())
                    .position(|(a, b)| a != b)
                    .unwrap_or_else(|| first.len().min(second.len()));
                differences.push(format!(
                    "{}: file contents differ ({} vs {} bytes, first differing byte at offset {})\n  webrogue.json: {}\n  WRAPP:         {}",
                    path.display(),
                    first.len(),
                    second.len(),
                    first_difference,
                    hex_context(first, first_difference),
                    hex_context(second, first_difference),
                ));
            }
            (Some(first), Some(second)) if first != second => {
                differences.push(format!(
                    "{}: entries differ ({} vs {})",
                    path.display(),
                    describe_entry(first),
                    describe_entry(second),
                ));
            }
            (Some(_), None) => {
                differences.push(format!(
                    "{}: only in the app built from webrogue.json",
                    path.display()
                ));
            }
            (None, Some(_)) => {
                differences.push(format!(
                    "{}: only in the app built from WRAPP",
                    path.display()
                ));
            }
            _ => {}
        }
    }

    panic!(
        "{platform} app built from webrogue.json is not byte-identical to the app built \
         from the packed WRAPP:\n{}",
        differences.join("\n")
    );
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

fn describe_entry(entry: &AppEntry) -> String {
    match entry {
        AppEntry::Directory => "directory".to_owned(),
        AppEntry::File(contents) => format!("file ({} bytes)", contents.len()),
        AppEntry::Symlink(target) => format!("symlink to {}", target.display()),
    }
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
