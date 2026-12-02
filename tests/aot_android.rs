#![cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    feature = "compile",
    feature = "llvm"
))]

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const COMPILE_APPLICATION_ID: &str = "io.github.webrogue.tests.stdio";
const REPRODUCIBLE_APPLICATION_ID: &str = "io.github.webrogue.tests.reproducible";
const KEYSTORE_PASSWORD: &str = "webrogue-test";
const KEYSTORE_ALIAS: &str = "webrogue";

// Tests share the device logcat and the Gradle project directory, so they must not overlap.
static ANDROID_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn android_aot_app_forwards_guest_stdout_and_stderr_to_logcat() {
    run_android_aot_test(COMPILE_APPLICATION_ID, &[]);
}

#[test]
fn android_aot_app_without_gradle_forwards_guest_stdout_and_stderr_to_logcat() {
    run_android_aot_test(
        "io.github.webrogue.tests.stdio.nogradle",
        &["--experimental-no-gradle"],
    );
}

#[test]
fn android_gradle_and_no_gradle_apks_match_with_the_same_release_key() {
    let _guard = ANDROID_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temporary_dir = tempfile::tempdir().expect("create temporary directory");
    let mobile_fixture_dir =
        prepare_mobile_fixture(temporary_dir.path(), REPRODUCIBLE_APPLICATION_ID);
    let artifacts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("aot_artifacts");

    let keystore = temporary_dir.path().join("release.p12");
    generate_rsa_keystore(&keystore);

    let gradle_apk = temporary_dir.path().join("gradle.apk");
    let gradle_output = compile_android(
        mobile_fixture_dir.join("webrogue.json"),
        &gradle_apk,
        &artifacts,
        Some(&keystore),
        &[],
    );
    assert_success(&gradle_output, "compile Android APK with Gradle");

    let no_gradle_apk = temporary_dir.path().join("no-gradle.apk");
    let no_gradle_output = compile_android(
        mobile_fixture_dir.join("webrogue.json"),
        &no_gradle_apk,
        &artifacts,
        Some(&keystore),
        &["--experimental-no-gradle"],
    );
    assert_success(&no_gradle_output, "compile Android APK without Gradle");

    let gradle = std::fs::read(&gradle_apk).expect("read Gradle APK");
    let no_gradle = std::fs::read(&no_gradle_apk).expect("read no-Gradle APK");
    assert!(
        gradle == no_gradle,
        "Gradle and no-Gradle APKs differ: {} vs {} bytes",
        gradle.len(),
        no_gradle.len()
    );
}

fn run_android_aot_test(application_id: &str, extra_compile_args: &[&str]) {
    let _guard = ANDROID_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let debug_application_id = format!("{application_id}.dev");
    let temporary_dir = tempfile::tempdir().expect("create temporary directory");
    let mobile_fixture_dir = prepare_mobile_fixture(temporary_dir.path(), application_id);

    let artifacts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("aot_artifacts");
    let apk = temporary_dir.path().join("stdio.apk");
    let compile_output = compile_android(
        mobile_fixture_dir.join("webrogue.json"),
        &apk,
        &artifacts,
        None,
        extra_compile_args,
    );
    assert_success(&compile_output, "compile dual-ABI Android AOT app");
    assert!(apk.is_file(), "Android compiler did not produce the APK");

    install_android_apk(
        apk.to_str().expect("APK path is UTF-8"),
        &debug_application_id,
    );

    let clear_log_output = adb(&["logcat", "-c"]);
    assert_success(&clear_log_output, "clear Android logcat");

    let launch_output = adb(&[
        "shell",
        "am",
        "start",
        "-n",
        &format!("{debug_application_id}/android.app.NativeActivity"),
    ]);
    assert_success(&launch_output, "launch Android AOT app");

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut logs = String::new();
    let mut app_was_running = false;
    while Instant::now() < deadline {
        let log_output = adb(&["logcat", "-d", "-v", "raw"]);
        assert_success(&log_output, "read Android logcat");
        logs = String::from_utf8_lossy(&log_output.stdout).into_owned();
        if logs.contains("guest stdout") && logs.contains("guest stderr") {
            break;
        }
        let pid_output = adb(&["shell", "pidof", &debug_application_id]);
        let app_is_running = pid_output.status.success() && !pid_output.stdout.is_empty();
        app_was_running |= app_is_running;
        if app_was_running && !app_is_running {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }

    let _ = adb(&["shell", "am", "force-stop", &debug_application_id]);
    assert!(
        logs.lines().any(|line| line.contains("guest stdout")),
        "guest stdout not found in Android logcat; relevant device logs:\n{}",
        relevant_logs(&logs, &debug_application_id)
    );
    assert!(
        logs.lines().any(|line| line.contains("guest stderr")),
        "guest stderr not found in Android logcat; relevant device logs:\n{}",
        relevant_logs(&logs, &debug_application_id)
    );
}

fn prepare_mobile_fixture(temporary_dir: &Path, application_id: &str) -> PathBuf {
    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stdio");
    let mobile_fixture_dir = temporary_dir.join("fixture");
    std::fs::create_dir(&mobile_fixture_dir).expect("create Android fixture directory");
    std::fs::copy(
        fixture_dir.join("main.wasm"),
        mobile_fixture_dir.join("main.wasm"),
    )
    .expect("copy Android fixture guest");

    // Android application IDs cannot contain hyphens. Keep the desktop fixture's ID intact and
    // give this temporary WRAPP a valid package ID instead.
    let config = std::fs::read_to_string(fixture_dir.join("webrogue.json"))
        .expect("read stdio fixture config");
    let config = config.replace("io.github.webrogue-runtime.tests.stdio", application_id);
    assert!(
        config.contains(application_id),
        "Android-safe application ID was not applied to the fixture"
    );
    std::fs::write(mobile_fixture_dir.join("webrogue.json"), config)
        .expect("write Android fixture config");

    mobile_fixture_dir
}

/// Generates an RSA PKCS#12 keystore through the CLI. RSA is required because
/// ECDSA signatures are randomized and would make the two builds differ even
/// with identical inputs.
fn generate_rsa_keystore(path: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_webrogue"))
        .arg("android-gen-key")
        .arg(path)
        .arg("--alias")
        .arg(KEYSTORE_ALIAS)
        .arg("--password")
        .arg(KEYSTORE_PASSWORD)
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

fn compile_android(
    wrapp_path: PathBuf,
    apk: &Path,
    artifacts: &Path,
    keystore: Option<&Path>,
    extra_args: &[&str],
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_webrogue"));
    command
        .arg("compile")
        .arg("android")
        .arg(wrapp_path)
        .arg(apk)
        .arg("--arch")
        .arg("aarch64,x86_64")
        .args(extra_args)
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts);
    if let Some(keystore) = keystore {
        command
            .arg("--keystore-path")
            .arg(keystore)
            .arg("--store-password")
            .arg(KEYSTORE_PASSWORD)
            .arg("--key-password")
            .arg(KEYSTORE_PASSWORD)
            .arg("--key-alias")
            .arg(KEYSTORE_ALIAS);
    }
    if extra_args.contains(&"--experimental-no-gradle") {
        command
            .env_remove("ANDROID_SDK_ROOT")
            .env_remove("ANDROID_HOME");
        command.env_remove("JAVA_HOME");
    }
    command.output().expect("compile Android AOT app")
}

fn relevant_logs(logs: &str, application_id: &str) -> String {
    logs.lines()
        .filter(|line| {
            line.contains(application_id)
                || line.contains("guest stdout")
                || line.contains("guest stderr")
                || line.contains("Fatal signal")
                || line.contains("Abort message:")
                || line.contains("page-aligned")
                || line.contains("memory image")
        })
        .take(100)
        .collect::<Vec<_>>()
        .join("\n")
}

fn adb(args: &[&str]) -> Output {
    Command::new("adb")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run adb {:?}: {error}", args))
}

fn install_android_apk(apk: &str, application_id: &str) {
    let args = ["install", "-r", apk];
    let first_output = adb(&args);
    if first_output.status.success() {
        return;
    }

    let first_stderr = String::from_utf8_lossy(&first_output.stderr);
    if first_stderr.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
        // A previous build may have used a different debug signing key.
        let uninstall_output = adb(&["uninstall", application_id]);
        assert!(
            uninstall_output.status.success(),
            "uninstall incompatible Android AOT app failed with {}\nstdout: {}\nstderr: {}",
            uninstall_output.status,
            String::from_utf8_lossy(&uninstall_output.stdout),
            String::from_utf8_lossy(&uninstall_output.stderr),
        );
        let reinstall_output = adb(&args);
        assert!(
            reinstall_output.status.success(),
            "reinstall Android AOT app failed with {}\nstdout: {}\nstderr: {}",
            reinstall_output.status,
            String::from_utf8_lossy(&reinstall_output.stdout),
            String::from_utf8_lossy(&reinstall_output.stderr),
        );
        return;
    }

    thread::sleep(Duration::from_secs(2));
    let retry_output = adb(&args);
    assert!(
        retry_output.status.success(),
        "install Android AOT app failed twice\nfirst attempt: {}\nstdout: {}\nstderr: {}\nretry: {}\nstdout: {}\nstderr: {}",
        first_output.status,
        String::from_utf8_lossy(&first_output.stdout),
        String::from_utf8_lossy(&first_output.stderr),
        retry_output.status,
        String::from_utf8_lossy(&retry_output.stdout),
        String::from_utf8_lossy(&retry_output.stderr),
    );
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
