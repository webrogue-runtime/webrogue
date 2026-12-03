#![cfg(all(target_os = "macos", feature = "compile", feature = "llvm"))]

use std::{
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};

const BUNDLE_ID: &str = "io.github.webrogue.tests.Stdio";

#[test]
fn ios_simulator_aot_app_forwards_guest_stdout_and_stderr() {
    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stdio");
    let temporary_dir = tempfile::tempdir().expect("create temporary directory");
    let mobile_fixture_dir = temporary_dir.path().join("fixture");
    std::fs::create_dir(&mobile_fixture_dir).expect("create iOS fixture directory");
    std::fs::copy(
        fixture_dir.join("main.wasm"),
        mobile_fixture_dir.join("main.wasm"),
    )
    .expect("copy iOS fixture guest");

    // Use a predictable bundle identifier. The Xcode project capitalizes the first character of
    // the final identifier component when it generates PRODUCT_BUNDLE_IDENTIFIER.
    let config = std::fs::read_to_string(fixture_dir.join("webrogue.json"))
        .expect("read stdio fixture config")
        .replace(
            "io.github.webrogue-runtime.tests.stdio",
            "io.github.webrogue.tests.stdio",
        );
    assert!(
        config.contains("io.github.webrogue.tests.stdio"),
        "iOS bundle identifier was not applied to the fixture"
    );
    std::fs::write(mobile_fixture_dir.join("webrogue.json"), config)
        .expect("write iOS fixture config");

    let artifacts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("aot_artifacts");
    let build_dir = temporary_dir.path().join("ios-app");
    let compile_output = Command::new(env!("CARGO_BIN_EXE_webrogue"))
        .arg("compile")
        .arg("xcode")
        .arg(mobile_fixture_dir.join("webrogue.json"))
        .arg(&build_dir)
        .arg("ios")
        .arg("--simulator")
        .arg("--config")
        .arg("local")
        .env("WEBROGUE_ARTIFACTS_PATH", artifacts)
        .output()
        .expect("compile iOS Simulator AOT app");
    assert_success(&compile_output, "compile iOS Simulator AOT app");

    let app = build_dir.join("Output.app");
    assert!(app.is_dir(), "iOS compiler did not produce Output.app");
    let device = booted_or_available_iphone();

    // Installing over a running instance may fail, so stop a leftover instance first.
    let _ = simctl(&["terminate", &device, BUNDLE_ID]);
    let install_output = simctl(&[
        "install",
        &device,
        app.to_str().expect("app bundle path is UTF-8"),
    ]);
    assert_success(&install_output, "install iOS AOT app in Simulator");

    // Redirect the app's output to files instead of attaching to its console. The guest exits
    // almost immediately, so `--console-pty` can race with the app startup and lose output when
    // `simctl` has not attached yet. `--stdout` and `--stderr` are set up before the app is
    // spawned and do not have that race.
    //
    // `simctl` resolves these paths inside the Simulator, where `/tmp` is backed by the device's
    // `data/tmp` directory. Older Xcode versions may use the host `/tmp` instead, so read both.
    // Give every test run unique paths because the redirects append instead of truncating.
    let unique = format!(
        "webrogue-aot-ios-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is before the Unix epoch")
            .as_nanos()
    );
    let stdout_name = format!("{unique}.stdout");
    let stderr_name = format!("{unique}.stderr");
    let simulator_tmp_dir = simulator_data_dir(&device).join("tmp");
    let stdout_paths = [
        simulator_tmp_dir.join(&stdout_name),
        std::path::PathBuf::from("/tmp").join(&stdout_name),
    ];
    let stderr_paths = [
        simulator_tmp_dir.join(&stderr_name),
        std::path::PathBuf::from("/tmp").join(&stderr_name),
    ];
    let stdout_arg = format!("--stdout=/tmp/{stdout_name}");
    let stderr_arg = format!("--stderr=/tmp/{stderr_name}");
    let launch_output = Command::new("xcrun")
        .args([
            "simctl",
            "launch",
            "--terminate-running-process",
            &stdout_arg,
            &stderr_arg,
            &device,
            BUNDLE_ID,
        ])
        .output()
        .expect("launch iOS AOT app with redirected output");
    assert_success(&launch_output, "launch iOS AOT app in Simulator");

    // `simctl launch` returns as soon as the app has been spawned, while the guest may still be
    // starting up, so poll the redirected streams until both messages arrive.
    let deadline = Instant::now() + Duration::from_secs(60);
    let (stdout, stderr) = loop {
        let stdout = read_files(&stdout_paths);
        let stderr = read_files(&stderr_paths);
        if contains_guest_messages(&stdout, &stderr) || Instant::now() >= deadline {
            break (stdout, stderr);
        }
        thread::sleep(Duration::from_millis(100));
    };

    let _ = simctl(&["terminate", &device, BUNDLE_ID]);
    for path in stdout_paths.iter().chain(stderr_paths.iter()) {
        let _ = std::fs::remove_file(path);
    }
    let _ = simctl(&["shutdown", &device]);

    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    let combined = format!("{stdout}\n{stderr}");
    let launch_details = format!(
        "launch stdout:\n{}\nlaunch stderr:\n{}",
        String::from_utf8_lossy(&launch_output.stdout),
        String::from_utf8_lossy(&launch_output.stderr),
    );
    assert!(
        combined.contains("guest stdout"),
        "guest stdout not found in iOS Simulator console output:\n{combined}\n{launch_details}"
    );
    assert!(
        combined.contains("guest stderr"),
        "guest stderr not found in iOS Simulator console output:\n{combined}\n{launch_details}"
    );
}

fn booted_or_available_iphone() -> String {
    let output = simctl(&["list", "devices", "available"]);
    assert_success(&output, "list available iOS Simulators");
    let devices = String::from_utf8_lossy(&output.stdout);
    let (device, booted) = devices
        .lines()
        .find_map(|line| {
            let line = line.trim();
            if !line.starts_with("iPhone ") {
                return None;
            }
            let (_, rest) = line.split_once('(')?;
            let (device_id, _) = rest.split_once(')')?;
            Some((device_id.to_owned(), line.contains("(Booted)")))
        })
        .expect("no available iPhone simulator found");

    if !booted {
        let boot_output = simctl(&["boot", &device]);
        assert_success(&boot_output, "boot iOS Simulator");
    }
    let boot_status = simctl(&["bootstatus", &device, "-b"]);
    assert_success(&boot_status, "wait for iOS Simulator boot");
    device
}

fn simulator_data_dir(device: &str) -> std::path::PathBuf {
    let output = simctl(&["getenv", device, "HOME"]);
    if output.status.success() {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !path.is_empty() {
            return std::path::PathBuf::from(path);
        }
    }

    std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME is set"))
        .join("Library/Developer/CoreSimulator/Devices")
        .join(device)
        .join("data")
}

fn read_files(paths: &[std::path::PathBuf]) -> Vec<u8> {
    let mut data = Vec::new();
    for path in paths {
        match std::fs::read(path) {
            Ok(mut contents) => data.append(&mut contents),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("read {}: {error}", path.display()),
        }
    }
    data
}

fn contains_guest_messages(stdout: &[u8], stderr: &[u8]) -> bool {
    let output = String::from_utf8_lossy(stdout);
    let error = String::from_utf8_lossy(stderr);
    let combined = format!("{output}\n{error}");
    combined.contains("guest stdout") && combined.contains("guest stderr")
}

fn simctl(args: &[&str]) -> Output {
    Command::new("xcrun")
        .arg("simctl")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run simctl {:?}: {error}", args))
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
