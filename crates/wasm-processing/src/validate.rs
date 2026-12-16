use std::collections::BTreeSet;

use anyhow::Context as _;
use wac_graph::{CompositionGraph, types::Package};
use webrogue_common::GraphicsRequirements;

pub fn validate(
    component_bytes: &[u8],
    vulkan_config_requirement: Option<bool>,
    vulkan_supported: bool,
) -> anyhow::Result<GraphicsRequirements> {
    let mut graph = CompositionGraph::new();

    let component_pkg = Package::from_bytes("component", None, component_bytes, graph.types_mut())
        .context("failed to decode component package")?;
    let component = graph.register_package(component_pkg)?;

    let mut imports = graph.types()[graph[component].ty()]
        .imports
        .keys()
        .map(|e| e.as_str())
        .collect::<BTreeSet<_>>();

    for package in [
        "wasi:cli/environment@0.3.0",
        "wasi:cli/exit@0.3.0",
        "wasi:cli/stderr@0.3.0",
        "wasi:cli/stdin@0.3.0",
        "wasi:cli/stdout@0.3.0",
        "wasi:cli/terminal-input@0.3.0",
        "wasi:cli/terminal-output@0.3.0",
        "wasi:cli/terminal-stderr@0.3.0",
        "wasi:cli/terminal-stdin@0.3.0",
        "wasi:cli/terminal-stdout@0.3.0",
        "wasi:cli/types@0.3.0",
        "wasi:clocks/monotonic-clock@0.3.0",
        "wasi:clocks/system-clock@0.3.0",
        "wasi:clocks/types@0.3.0",
        "wasi:filesystem/preopens@0.3.0",
        "wasi:filesystem/types@0.3.0",
        "wasi:random/random@0.3.0",
        "webrogue:vfs/vfs",
    ] {
        imports.remove(package);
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

    let vulkan_requirement = vulkan_requirement.unwrap_or(vulkan_supported);

    anyhow::ensure!(
        vulkan_supported || !vulkan_requirement,
        "Vulkan is required but unsupported"
    );

    Ok(GraphicsRequirements {
        gfx: gfx_imported,
        webgpu: webgpu_imported,
        vulkan: vulkan_requirement,
        software_rendering: software_rendering_imported,
    })
}
