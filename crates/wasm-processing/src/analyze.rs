use std::collections::BTreeSet;

use anyhow::Context as _;
use wac_graph::{CompositionGraph, types::Package};
use webrogue_common::GraphicsRequirements;

pub fn analyze(
    component_bytes: &[u8],
    vulkan_config_requirement: Option<bool>,
    vulkan_supported: bool,
) -> anyhow::Result<GraphicsRequirements> {
    Ok(analyze_with_vulkan_requirement(
        component_bytes,
        vulkan_config_requirement,
        vulkan_supported,
    )?
    .0)
}

pub fn analyze_with_vulkan_requirement(
    component_bytes: &[u8],
    vulkan_config_requirement: Option<bool>,
    vulkan_supported: bool,
) -> anyhow::Result<(GraphicsRequirements, Option<bool>)> {
    let mut graph = CompositionGraph::new();

    let component_pkg = Package::from_bytes("component", None, component_bytes, graph.types_mut())
        .context("failed to decode component package")?;
    let component = graph.register_package(component_pkg)?;

    let mut imports = graph.types()[graph[component].ty()]
        .imports
        .keys()
        .map(|e| e.as_str())
        .collect::<BTreeSet<_>>();

    imports.remove("webrogue:vfs/vfs");

    {
        let wasi_packages = [
            "wasi:cli/environment",
            "wasi:cli/exit",
            "wasi:cli/stderr",
            "wasi:cli/stdin",
            "wasi:cli/stdout",
            "wasi:cli/terminal-input",
            "wasi:cli/terminal-output",
            "wasi:cli/terminal-stderr",
            "wasi:cli/terminal-stdin",
            "wasi:cli/terminal-stdout",
            "wasi:cli/types",
            "wasi:clocks/monotonic-clock",
            "wasi:clocks/system-clock",
            "wasi:clocks/types",
            "wasi:filesystem/preopens",
            "wasi:filesystem/types",
            "wasi:random/random",
            "wasi:sockets/ip-name-lookup",
            "wasi:sockets/types",
        ];
        imports.retain(|package| {
            let Some((package, version)) = package.split_once('@') else {
                return true;
            };
            if !wasi_packages.contains(&package) {
                return true;
            }
            if !version.starts_with("0.3.") {
                return true;
            }
            false
        });
    }

    let mut gfx_imported = false;
    let mut webgpu_imported = false;
    let mut vulkan_imported = false;
    let mut software_rendering_imported = false;

    if imports.remove("webrogue:gfx/windowing") {
        gfx_imported = true;
    }
    if imports.remove("webrogue:gfx/cpu-rendering") {
        gfx_imported = true;
        software_rendering_imported = true;
    }
    if imports.remove("webrogue:gfx/vulkan") {
        gfx_imported = true;
        vulkan_imported = true;
    }
    if imports.remove("wasi:webgpu/webgpu@0.3.0-rc.2") {
        gfx_imported = true;
        webgpu_imported = true;
    }

    anyhow::ensure!(
        imports.is_empty(),
        "WASM code has unknown imports: {:?}",
        imports
    );

    let mut vulkan_requirement = vulkan_config_requirement;

    if !vulkan_imported {
        // TODO report to user if vulkan_requirement == Some(true)
        vulkan_requirement = Some(false)
    }

    let builder_requirement = match vulkan_requirement {
        Some(true) => {
            anyhow::ensure!(vulkan_supported, "Vulkan is required but unsupported");
            Some(true)
        }
        Some(false) => Some(false),
        None => {
            if vulkan_supported {
                None
            } else {
                Some(false)
            }
        }
    };

    Ok((
        GraphicsRequirements {
            gfx: gfx_imported,
            webgpu: webgpu_imported,
            vulkan: builder_requirement != Some(false),
            software_rendering: software_rendering_imported,
        },
        builder_requirement,
    ))
}
