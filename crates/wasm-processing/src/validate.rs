use std::collections::BTreeSet;

use anyhow::Context as _;
use wac_graph::{CompositionGraph, types::Package};

pub fn validate(component_bytes: &[u8], gfx_allowed: bool) -> anyhow::Result<()> {
    let mut graph = CompositionGraph::new();

    let component_pkg = Package::from_bytes("component", None, component_bytes, graph.types_mut())
        .context("failed to decode component package")?;
    let component = graph.register_package(component_pkg)?;

    let mut imports = graph.types()[graph[component].ty()]
        .imports
        .keys()
        .collect::<BTreeSet<_>>();

    {
        let common_packages = ["webrogue:vfs/vfs"];

        for gfx_package in common_packages {
            imports.remove(&gfx_package.to_string());
        }
    }
    {
        let wasi_packages = [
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
        ];

        for wasi_package in wasi_packages {
            imports.remove(&wasi_package.to_string());
        }
    }

    {
        let gfx_packages = [
            "webrogue:gfx/windowing",
            "webrogue:gfx/cpu-rendering",
            "webrogue:gfx/vulkan",
            "wasi:webgpu/webgpu@0.3.0-rc.2",
        ];

        if gfx_allowed {
            for gfx_package in gfx_packages {
                imports.remove(&gfx_package.to_string());
            }
        } else {
            let found_imports = imports
                .iter()
                .filter(|import| gfx_packages.contains(&import.as_str()))
                .collect::<Vec<_>>();

            anyhow::ensure!(
                found_imports.is_empty(),
                "WASM code has graphics-related imports but graphics APIs are disabled. Adjust `graphics_api` object in your webrogue.json. Restricted imports: {:?}",
                found_imports
            )
        }
    }

    anyhow::ensure!(
        imports.is_empty(),
        "WASM code has unknown imports: {:?}",
        imports
    );

    Ok(())
}
