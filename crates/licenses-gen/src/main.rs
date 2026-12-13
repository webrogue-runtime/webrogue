use std::path::PathBuf;
use std::process::ExitCode;

use webrogue_licenses_gen::{Spec, Variant, generate};

fn usage() -> ! {
    eprintln!(
        "usage: webrogue-licenses-gen --root <package> --output <file>\n\
         [--features a,b] [--target <triple>] [--variant cli|aot-nogfx|aot-gfx-novulkan|aot-gfx-vulkan]\n\
         [--manifest-path <workspace Cargo.toml>] [--curated-dir <dir>] [--offline]"
    );
    std::process::exit(2);
}

fn main() -> ExitCode {
    let mut root: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut features: Vec<String> = Vec::new();
    let mut target: Option<String> = None;
    let mut variant: Option<Variant> = None;
    let mut manifest_path = PathBuf::from("Cargo.toml");
    let mut curated_dir: Option<PathBuf> = None;
    let mut offline = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let (key, inline_val): (&str, Option<String>) = match arg.split_once('=') {
            Some((k, v)) => (k, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        let take_value = |i: &mut usize| -> String {
            if let Some(v) = &inline_val {
                return v.clone();
            }
            *i += 1;
            match args.get(*i) {
                Some(v) => v.clone(),
                None => usage(),
            }
        };
        match key {
            "--root" => root = Some(take_value(&mut i)),
            "--output" => output = Some(PathBuf::from(take_value(&mut i))),
            "--features" => {
                features = take_value(&mut i)
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            }
            "--target" => target = Some(take_value(&mut i)),
            "--variant" => match Variant::parse(&take_value(&mut i)) {
                Ok(v) => variant = Some(v),
                Err(e) => {
                    eprintln!("error: {e:#}");
                    return ExitCode::from(2);
                }
            },
            "--manifest-path" => manifest_path = PathBuf::from(take_value(&mut i)),
            "--curated-dir" => curated_dir = Some(PathBuf::from(take_value(&mut i))),
            "--offline" => offline = true,
            "-h" | "--help" => usage(),
            other => {
                eprintln!("error: unknown argument {other:?}");
                usage();
            }
        }
        i += 1;
    }

    let (Some(root), Some(output)) = (root, output) else {
        usage();
    };

    let curated_dir = curated_dir.unwrap_or_else(|| {
        manifest_path
            .parent()
            .map(|p| p.join("crates/licenses/licenses"))
            .unwrap_or_else(|| PathBuf::from("crates/licenses/licenses"))
    });

    let spec = Spec {
        workspace_manifest: manifest_path,
        root_package: root,
        features,
        target,
        variant,
        curated_dir,
        offline,
    };

    match generate(&spec) {
        Ok(text) => {
            if output.as_os_str() == "-" {
                print!("{text}");
            } else if let Err(e) = std::fs::write(&output, &text) {
                eprintln!("error: writing {}: {e}", output.display());
                return ExitCode::from(1);
            } else {
                eprintln!("wrote {}", output.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}
