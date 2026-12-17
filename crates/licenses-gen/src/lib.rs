//! Generate a `THIRD_PARTY_LICENSES.txt` inventory for one Webrogue
//! component (CLI binary, or one AOT artifact variant).
//!
//! The inventory is built from `cargo metadata`: starting at a root
//! package (for example `webrogue-aot-lib` with the `gfx,vulkan`
//! features that define the `gfx-vulkan` AOT variant) and optionally
//! filtered to one target platform, every reachable external package
//! is listed with its SPDX license expression, authors and extracted
//! copyright lines; license texts found in the packages are
//! de-duplicated into an appendix. Part C lists the non-Cargo
//! components (system libraries, downloaded/embedded blobs) from the
//! curated texts in `crates/licenses/licenses/`, filtered by variant
//! and platform so that, for example, the `nogfx` AOT inventory does
//! not claim virglrenderer or MoltenVK.
//!
//! A plain `Any` platform produces a cross-platform superset, which
//! is what the `webrogue-licenses` crate embeds for `app-builder` to
//! write next to generated applications.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use serde_json::Value;

/// Which shipped component the inventory describes. The AOT variants
/// mirror the feature sets used by the template build scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Cli,
    AotNoGfx,
    AotGfxNoVulkanNoWebgpu,
    AotGfxVulkanNoWebgpu,
    AotGfxNoVulkanWebgpu,
    AotGfxVulkanWebgpu,
}

impl Variant {
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        Ok(match s {
            "cli" => Self::Cli,
            "aot-nogfx" => Self::AotNoGfx,
            "aot-gfx-novulkan-nowebgpu" => Self::AotGfxNoVulkanNoWebgpu,
            "aot-gfx-vulkan-nowebgpu" => Self::AotGfxVulkanNoWebgpu,
            "aot-gfx-novulkan-webgpu" => Self::AotGfxNoVulkanWebgpu,
            "aot-gfx-vulkan-webgpu" => Self::AotGfxVulkanWebgpu,
            other => bail!(
                "unknown variant {other:?} (expected cli|aot-nogfx|aot-gfx-novulkan-nowebgpu|aot-gfx-vulkan-nowebgpu|aot-gfx-novulkan-webgpu|aot-gfx-vulkan-webgpu)"
            ),
        })
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::AotNoGfx => "aot-nogfx",
            Self::AotGfxNoVulkanNoWebgpu => "aot-gfx-novulkan-nowebgpu",
            Self::AotGfxVulkanNoWebgpu => "aot-gfx-vulkan-nowebgpu",
            Self::AotGfxNoVulkanWebgpu => "aot-gfx-novulkan-webgpu",
            Self::AotGfxVulkanWebgpu => "aot-gfx-vulkan-webgpu",
        }
    }

    /// Derive the variant from the root package and its features when
    /// not given explicitly.
    pub fn derive(root_package: &str, features: &[String]) -> Self {
        if root_package == "webrogue-aot-lib" {
            let has = |f: &str| features.iter().any(|x| x == f);
            if !has("gfx") {
                assert!(!has("vulkan"));
                assert!(!has("webgpu"));
                Self::AotNoGfx
            } else {
                match (has("vulkan"), has("webgpu")) {
                    (true, true) => Self::AotGfxVulkanWebgpu,
                    (true, false) => Self::AotGfxVulkanNoWebgpu,
                    (false, true) => Self::AotGfxNoVulkanWebgpu,
                    (false, false) => Self::AotGfxNoVulkanNoWebgpu,
                }
            }
        } else {
            Self::Cli
        }
    }

    pub fn has_gfx(&self) -> bool {
        match self {
            Variant::Cli | Variant::AotNoGfx => false,
            Variant::AotGfxNoVulkanNoWebgpu
            | Variant::AotGfxVulkanNoWebgpu
            | Variant::AotGfxNoVulkanWebgpu
            | Variant::AotGfxVulkanWebgpu => true,
        }
    }

    pub fn has_vulkan(&self) -> bool {
        match self {
            Variant::Cli
            | Variant::AotNoGfx
            | Variant::AotGfxNoVulkanWebgpu
            | Variant::AotGfxNoVulkanNoWebgpu => false,
            Variant::AotGfxVulkanNoWebgpu | Variant::AotGfxVulkanWebgpu => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Any,
    LinuxGnu,
    LinuxMusl,
    Windows,
    Android,
    Apple,
}

impl Platform {
    pub fn from_target(target: Option<&str>) -> Self {
        match target {
            None => Self::Any,
            Some(t) if t.contains("windows") => Self::Windows,
            Some(t) if t.contains("android") => Self::Android,
            Some(t) if t.contains("apple") || t.contains("darwin") || t.contains("ios") => {
                Self::Apple
            }
            Some(t) if t.contains("musl") => Self::LinuxMusl,
            Some(_) => Self::LinuxGnu,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Any => "any (cross-platform superset)",
            Self::LinuxGnu => "linux-glibc",
            Self::LinuxMusl => "linux-musl",
            Self::Windows => "windows",
            Self::Android => "android",
            Self::Apple => "apple",
        }
    }

    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }
}

pub struct Spec {
    /// Workspace manifest (`Cargo.toml` at the workspace root).
    pub workspace_manifest: PathBuf,
    /// Package the reachable graph is rooted at.
    pub root_package: String,
    pub features: Vec<String>,
    /// Optional target triple passed to `cargo metadata --filter-platform`.
    pub target: Option<String>,
    pub variant: Option<Variant>,
    /// Directory with the curated non-Cargo license texts
    /// (`crates/licenses/licenses` in this repository).
    pub curated_dir: PathBuf,
    /// Try `cargo metadata --offline` first (used from build.rs).
    pub offline: bool,
}

struct Ctx {
    variant: Variant,
    platform: Platform,
    package_names: HashSet<String>,
}

impl Ctx {
    fn has(&self, package: &str) -> bool {
        self.package_names.contains(package)
    }
}

struct Component {
    name: &'static str,
    desc: &'static str,
    /// File inside the curated dir, or "__root__" for the repo LICENSE.
    file: &'static str,
    include: fn(&Ctx) -> bool,
}

fn always(_: &Ctx) -> bool {
    true
}
fn cli_only(ctx: &Ctx) -> bool {
    ctx.variant == Variant::Cli
}

const COMPONENTS: &[Component] = &[
    Component {
        name: "Webrogue itself",
        desc: "Apache-2.0 WITH LLVM-exception; see LICENSE and NOTICE shipped alongside this file",
        file: "__root__",
        include: always,
    },
    Component {
        name: "Rust standard library (statically linked into Rust binaries)",
        desc: "MIT OR Apache-2.0 (Rust project license)",
        file: "apache-2.0.txt",
        include: always,
    },
    Component {
        name: "wasmtime / cranelift (Webrogue fork, external/wasmtime)",
        desc: "Apache-2.0 WITH LLVM-exception",
        file: "apache-2.0-llvm-extension.txt",
        include: |c| c.has("wasmtime"),
    },
    Component {
        name: "wasi-gfx-runtime (external/wasi-gfx-runtime)",
        desc: "Apache-2.0 WITH LLVM-exception",
        file: "apache-2.0-llvm-extension.txt",
        include: |c| c.has("wasi-webgpu-wasmtime"),
    },
    Component {
        name: "LLVM / LLD (lld.wasm embedded via crates/lld; build-time tool)",
        desc: "Apache-2.0 WITH LLVM-exception",
        file: "apache-2.0-llvm-extension.txt",
        include: cli_only,
    },
    Component {
        name: "Binaryen (via the wasm-opt crate / wasm-opt tool)",
        desc: "Apache-2.0 (crate itself MIT OR Apache-2.0, see Part A)",
        file: "apache-2.0.txt",
        include: |c| c.has("wasm-opt"),
    },
    Component {
        name: "virglrenderer + Mesa-derived C sources (external/virglrenderer)",
        desc: "MIT (per-file Mesa headers retained upstream); Khronos epoxy headers Apache-2.0",
        file: "virglrenderer.txt",
        include: |c| c.variant.has_vulkan() || c.has("webrogue-virgl"),
    },
    Component {
        name: "MoltenVK (macOS: statically linked; Apple templates: bundled)",
        desc: "Apache-2.0, Copyright (c) The Brenwill Workshop Ltd. and contributors",
        file: "apache-2.0.txt",
        include: |c| {
            (c.variant.has_gfx() || c.variant == Variant::Cli)
                && matches!(c.platform, Platform::Apple | Platform::Any)
        },
    },
    Component {
        name: "zstd Rust wrapper + Zstandard C library (external/zstd-rs fork)",
        desc: "Wrapper BSD-3-Clause; C library BSD-2-Clause (GPL-2.0 alternative not used)",
        file: "zstd.txt",
        include: |c| c.has("zstd-safe") || c.has("zstd-sys"),
    },
    Component {
        name: "musl libc (musl targets, dynamically linked)",
        desc: "MIT, Copyright (c) 2005-2020 Rich Felker, et al.",
        file: "musl.txt",
        include: |c| matches!(c.platform, Platform::LinuxMusl | Platform::Any),
    },
    Component {
        name: "glibc (GNU targets; dynamically linked on end systems; only startup objects static) -- see docs/licensing.md",
        desc: "LGPL-2.1-only (library); see text",
        file: "lgpl-2.1.txt",
        include: |c| matches!(c.platform, Platform::LinuxGnu | Platform::Any),
    },
    Component {
        name: "GTK 3 / WebKitGTK (Linux launcher only; dynamically linked system libraries) -- see docs/licensing.md",
        desc: "LGPL-2.1-or-later (system C libraries); Rust binding crates MIT/Apache-2.0",
        file: "lgpl-2.1.txt",
        include: |c| c.has("webrogue-launcher"),
    },
    Component {
        name: "Android bionic (system library on Android, dynamically linked)",
        desc: "Apache-2.0",
        file: "apache-2.0.txt",
        include: |c| matches!(c.platform, Platform::Android | Platform::Any),
    },
    Component {
        name: "libgcc (statically linked into generated Linux apps)",
        desc: "GPL-3.0-only WITH GCC Runtime Library Exception",
        file: "gpl-3.0.txt + gcc-exception-for-gpl-3-0.txt",
        include: |c| {
            matches!(
                c.platform,
                Platform::LinuxGnu | Platform::LinuxMusl | Platform::Any
            )
        },
    },
    Component {
        name: "Microsoft Visual C++ Runtime / Universal CRT (Windows artifacts)",
        desc: "Microsoft Visual Studio 2022 Distributable Code terms (summary in text)",
        file: "microsoft-crt.txt",
        include: |c| matches!(c.platform, Platform::Windows | Platform::Any),
    },
];

fn run_metadata(
    manifest: &Path,
    features: &[String],
    target: Option<&str>,
    no_deps: bool,
    offline: bool,
) -> anyhow::Result<Value> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(manifest);
    if no_deps {
        cmd.arg("--no-deps");
    }
    if !features.is_empty() {
        cmd.arg("--features").arg(features.join(","));
    }
    if let Some(target) = target {
        cmd.arg("--filter-platform").arg(target);
    }
    if offline {
        cmd.arg("--offline");
    }
    cmd.arg("--locked");
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {}", cmd.get_program().to_string_lossy()))?;
    if !output.status.success() {
        bail!(
            "cargo metadata failed for {}:\n{}",
            manifest.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn run_metadata_with_retry(
    manifest: &Path,
    features: &[String],
    target: Option<&str>,
    no_deps: bool,
    offline: bool,
) -> anyhow::Result<Value> {
    match run_metadata(manifest, features, target, no_deps, offline) {
        Ok(v) => Ok(v),
        Err(e) if offline => {
            eprintln!("warning: offline cargo metadata failed ({e:#}); retrying online");
            run_metadata(manifest, features, target, no_deps, false)
        }
        Err(e) => Err(e),
    }
}

fn str_field<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn find_license_texts(pkg: &Value) -> Vec<PathBuf> {
    let Some(manifest_path_str) = str_field(pkg, "manifest_path") else {
        return Vec::new();
    };
    let manifest_path = PathBuf::from(manifest_path_str);
    let Some(pkg_dir) = manifest_path.parent() else {
        return Vec::new();
    };
    if let Some(license_file) = str_field(pkg, "license_file") {
        let candidate = pkg_dir.join(license_file);
        if candidate.is_file() {
            return vec![candidate];
        }
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    let Ok(entries) = std::fs::read_dir(pkg_dir) else {
        return paths;
    };
    let mut names: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            if !p.is_file() {
                return false;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            const PREFIXES: [&str; 4] = ["LICENSE", "LICENCE", "COPYING", "NOTICE"];
            PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        })
        .collect();
    names.sort();
    paths.append(&mut names);
    paths.truncate(4);
    paths
}

fn extract_copyright_lines(texts: &[String]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for text in texts {
        for line in text.lines() {
            let stripped = line
                .trim()
                .trim_start_matches(['*', '/', '#', ';', ' '])
                .trim();
            if stripped.contains("[yyyy]") {
                continue;
            }
            let first_40: String = stripped.chars().take(40).collect();
            let low = first_40.to_lowercase();
            let is_notice = stripped.starts_with("Copyright")
                || stripped.starts_with('©')
                || stripped.starts_with("Portions")
                || low.contains("copyright (c)")
                || low.contains("copyright ©")
                || low.contains("copyright (C)")
                || (low.starts_with("copyright ")
                    && low[10..].chars().next().is_some_and(|c| c.is_ascii_digit()));
            if is_notice && !lines.iter().any(|l| l == stripped) {
                lines.push(stripped.to_string());
            }
            if lines.len() >= 20 {
                return lines;
            }
        }
    }
    lines
}

/// Generate the inventory text for `spec.get`.
pub fn generate(spec: &Spec) -> anyhow::Result<String> {
    // 1. Locate the root package manifest and the workspace root.
    let meta_nodeps =
        run_metadata_with_retry(&spec.workspace_manifest, &[], None, true, spec.offline)?;
    let workspace_root = PathBuf::from(
        meta_nodeps
            .get("workspace_root")
            .and_then(Value::as_str)
            .context("cargo metadata: missing workspace_root")?
            .to_string(),
    );
    let workspace_ids: HashSet<&str> = meta_nodeps
        .get("workspace_members")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let packages0 = meta_nodeps
        .get("packages")
        .and_then(Value::as_array)
        .context("cargo metadata: missing packages")?;
    let root_pkg0 = packages0
        .iter()
        .find(|p| str_field(p, "name") == Some(spec.root_package.as_str()))
        .with_context(|| {
            format!(
                "root package {:?} not found in workspace",
                spec.root_package
            )
        })?;
    let root_manifest = PathBuf::from(str_field(root_pkg0, "manifest_path").unwrap());

    // 2. Full metadata for the root package with variant features/platform.
    let meta = run_metadata_with_retry(
        &root_manifest,
        &spec.features,
        spec.target.as_deref(),
        false,
        spec.offline,
    )?;
    let packages = meta
        .get("packages")
        .and_then(Value::as_array)
        .context("cargo metadata: missing packages")?
        .clone();
    let by_id: HashMap<&str, &Value> = packages
        .iter()
        .filter_map(|p| str_field(p, "id").map(|id| (id, p)))
        .collect();
    let root_id = packages
        .iter()
        .find(|p| str_field(p, "name") == Some(spec.root_package.as_str()))
        .and_then(|p| str_field(p, "id"))
        .context("root package missing from resolved metadata")?
        .to_string();

    let nodes: HashMap<&str, &Value> = meta
        .get("resolve")
        .and_then(|r| r.get("nodes"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|n| str_field(n, "id").map(|id| (id, n)))
                .collect()
        })
        .unwrap_or_default();

    // 3. Reachable external packages from the root.
    let mut seen: HashSet<String> = HashSet::new();
    let mut stack = vec![root_id.clone()];
    while let Some(cur) = stack.pop() {
        if !seen.insert(cur.clone()) {
            continue;
        }
        if let Some(deps) = nodes
            .get(cur.as_str())
            .and_then(|node| node.get("dependencies"))
            .and_then(Value::as_array)
        {
            for dep in deps {
                if let Some(dep_id) = dep.as_str() {
                    stack.push(dep_id.to_string());
                }
            }
        }
    }
    let mut ext_packages: Vec<&Value> = seen
        .iter()
        .filter(|id| !workspace_ids.contains(id.as_str()))
        .filter_map(|id| by_id.get(id.as_str()).copied())
        .collect();
    ext_packages.sort_by(|a, b| {
        let key = |p: &Value| {
            (
                str_field(p, "name").unwrap_or("").to_lowercase(),
                str_field(p, "version").unwrap_or("").to_string(),
            )
        };
        key(a).cmp(&key(b))
    });

    let package_names: HashSet<String> = ext_packages
        .iter()
        .filter_map(|p| str_field(p, "name").map(str::to_string))
        .collect();
    let variant = spec
        .variant
        .unwrap_or_else(|| Variant::derive(&spec.root_package, &spec.features));
    let platform = Platform::from_target(spec.target.as_deref());
    let ctx = Ctx {
        variant,
        platform,
        package_names,
    };

    // 4. Register license texts (curated first, then package texts).
    let mut text_ids: HashMap<String, String> = HashMap::new();
    let mut texts: HashMap<String, String> = HashMap::new();
    let mut register = |text: &str| -> String {
        let key = text.to_string();
        if let Some(id) = text_ids.get(&key) {
            return id.clone();
        }
        let id = format!("T{}", texts.len() + 1);
        text_ids.insert(key.clone(), id.clone());
        texts.insert(key, id.clone());
        id
    };
    let read_trimmed = |path: &Path| -> anyhow::Result<String> {
        Ok(std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?
            .trim()
            .to_string())
    };

    // Only register curated texts referenced by included components, so
    // e.g. a nogfx inventory does not carry the virglrenderer text.
    let wanted_files: HashSet<&str> = COMPONENTS
        .iter()
        .filter(|c| (c.include)(&ctx))
        .flat_map(|c| c.file.split(" + ").map(str::trim))
        .collect();
    let mut curated_files: Vec<PathBuf> = Vec::new();
    if spec.curated_dir.is_dir() {
        for entry in std::fs::read_dir(&spec.curated_dir)? {
            let path = entry?.path();
            if path.is_file() {
                curated_files.push(path);
            }
        }
    }
    curated_files.sort();
    let mut curated: HashMap<String, String> = HashMap::new();
    for path in &curated_files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !wanted_files.contains(name.as_str()) {
            continue;
        }
        // These two are registered below as one combined libgcc text.
        if matches!(
            name.as_str(),
            "gpl-3.0.txt" | "gcc-exception-for-gpl-3-0.txt"
        ) {
            continue;
        }
        let id = register(&read_trimmed(path)?);
        curated.insert(name, id);
    }
    let gpl = spec.curated_dir.join("gpl-3.0.txt");
    let gcc_exc = spec.curated_dir.join("gcc-exception-for-gpl-3-0.txt");
    if wanted_files.contains("gpl-3.0.txt") && gpl.is_file() && gcc_exc.is_file() {
        let combined = format!("{}\n\n{}", read_trimmed(&gpl)?, read_trimmed(&gcc_exc)?);
        let id = register(&combined);
        curated.insert(
            "gpl-3.0.txt + gcc-exception-for-gpl-3-0.txt".to_string(),
            id,
        );
    }
    if let Ok(root_license) = read_trimmed(&workspace_root.join("LICENSE")) {
        let id = register(&root_license);
        curated.insert("__root__".to_string(), id);
    }

    // 5. Part A entries.
    let mut missing: Vec<String> = Vec::new();
    let mut entries: Vec<String> = Vec::new();
    for pkg in &ext_packages {
        let name = str_field(pkg, "name").unwrap_or("?");
        let version = str_field(pkg, "version").unwrap_or("?");
        let license_expr = str_field(pkg, "license")
            .map(str::to_string)
            .or_else(|| str_field(pkg, "license_file").map(|f| format!("LicenseRef(file:{f})")));
        let text_paths = find_license_texts(pkg);
        if license_expr.is_none() && text_paths.is_empty() {
            missing.push(format!("{name} {version}"));
        }
        let pkg_texts: Vec<String> = text_paths
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let text_refs: Vec<String> = pkg_texts.iter().map(|t| register(t)).collect();

        let mut lines = vec![format!("{name} {version}")];
        if let Some(expr) = &license_expr {
            lines.push(format!("  License: {expr}"));
        }
        if let Some(authors) = pkg.get("authors").and_then(Value::as_array)
            && !authors.is_empty()
        {
            let authors: Vec<&str> = authors.iter().filter_map(Value::as_str).collect();
            if !authors.is_empty() {
                lines.push(format!("  Authors: {}", authors.join(", ")));
            }
        }
        if let Some(repo) = str_field(pkg, "repository").filter(|s| !s.is_empty()) {
            lines.push(format!("  Source: {repo}"));
        } else if let Some(source) = str_field(pkg, "source") {
            lines.push(format!("  Source: {source}"));
        }
        for line in extract_copyright_lines(&pkg_texts) {
            lines.push(format!("  {line}"));
        }
        if text_refs.is_empty() {
            lines.push("  License text: see SPDX license expression above".to_string());
        } else {
            lines.push(format!("  License text: Appendix {}", text_refs.join(", ")));
        }
        entries.push(lines.join("\n"));
    }

    if !missing.is_empty() {
        bail!(
            "packages without any license information:\n{}",
            missing
                .iter()
                .map(|m| format!("  {m}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    // 6. Assemble.
    let included_components: Vec<&Component> =
        COMPONENTS.iter().filter(|c| (c.include)(&ctx)).collect();

    let mut ordered_texts: Vec<(&String, &String)> = texts.iter().collect();
    ordered_texts.sort_by_key(|(_, id)| id[1..].parse::<usize>().unwrap_or(0));

    let mut out = String::new();
    out.push_str("THIRD-PARTY LICENSES FOR WEBROGUE\n");
    out.push_str("==================================\n\n");
    out.push_str(
        "Generated by webrogue-licenses-gen from the resolved Cargo dependency\n\
         graph (Cargo.lock), plus the non-Cargo components in Part C. Webrogue\n\
         itself is Apache-2.0 WITH LLVM-exception (see LICENSE and NOTICE).\n\
         Audit policy: deny.toml (`cargo deny check licenses`).\n\n",
    );
    out.push_str(&format!(
        "Component: {} (variant: {}, platform: {})\n",
        spec.root_package,
        variant.as_str(),
        platform.as_str()
    ));
    if !spec.features.is_empty() {
        out.push_str(&format!("Root features: {}\n", spec.features.join(",")));
    }
    if let Some(target) = &spec.target {
        out.push_str(&format!("Target filter: {target}\n"));
    }
    out.push_str(&format!(
        "\nPart A: Cargo dependencies ({} packages)\n{}\n",
        entries.len(),
        "-".repeat(70)
    ));
    out.push_str(&entries.join("\n\n"));
    out.push_str(&format!(
        "\n\nPart B: License texts referenced above\n{}\n",
        "-".repeat(70)
    ));
    for (text, id) in &ordered_texts {
        out.push_str(&format!("[{id}]\n{text}\n\n"));
    }
    out.push_str(&format!(
        "Part C: Non-Cargo components in this artifact\n{}\n",
        "-".repeat(70)
    ));
    for comp in &included_components {
        out.push_str(&format!("{}\n  {}\n", comp.name, comp.desc));
        match curated.get(comp.file) {
            Some(id) => out.push_str(&format!("  License text: Appendix {id}\n")),
            None => out.push_str("  License text: see LICENSE/NOTICE shipped alongside\n"),
        }
        out.push('\n');
    }

    Ok(out)
}
