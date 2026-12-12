use std::io::Write;

use wasmtime::Cache;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AotSymbol {
    Guest,
    Lld,
}

impl AotSymbol {
    pub fn name(&self) -> &'static str {
        match self {
            AotSymbol::Guest => "WEBROGUE_AOT",
            AotSymbol::Lld => "WEBROGUE_LLD_AOT",
        }
    }
}

pub fn compile_wrapp_to_object(
    wasm: &[u8],
    output: impl Write,
    target: crate::Target,
    cache: Option<&std::path::PathBuf>,
    export_dynamic: bool,
    symbol: AotSymbol,
    gfx_allowed: bool,
) -> anyhow::Result<()> {
    webrogue_wasm_processing::validate(wasm, gfx_allowed)?;
    let mut config = webrogue_wasmtime_common::aot_config();
    config.target(target.name())?;
    config.cranelift_opt_level(wasmtime::OptLevel::SpeedAndSize);
    config.cranelift_regalloc_algorithm(wasmtime::RegallocAlgorithm::Backtracking);
    if let Some(cache) = cache {
        config.cache(Some(Cache::from_file(Some(cache))?));
    }
    let engine = wasmtime::Engine::new(&config)?;

    let cwasm = engine.precompile_component(wasm)?;

    let cwasm_info = crate::cwasm_analyzer::analyze_cwasm(&cwasm)?;

    let mut obj = object::write::Object::new(target.format(), target.arch(), target.endianness());

    obj.add_file_symbol(b"/main.wasm".into());
    let mut main_data = Vec::new();
    main_data.extend_from_slice(&(cwasm.len() as u64).to_le_bytes());
    main_data.extend_from_slice(&(cwasm_info.max_alignment as u64).to_le_bytes());
    main_data.extend_from_slice(&[0u8].repeat(cwasm_info.max_alignment as usize - 16));
    main_data.extend_from_slice(&cwasm);

    let main_symbol = obj.add_symbol(object::write::Symbol {
        name: symbol.name().as_bytes().into(),
        value: 0,
        size: 0,
        kind: object::SymbolKind::Text,
        scope: if export_dynamic {
            object::SymbolScope::Dynamic
        } else {
            object::SymbolScope::Linkage
        },
        weak: false,
        section: object::write::SymbolSection::Undefined,
        flags: object::SymbolFlags::None,
    });
    // Add the main function in its own subsection (equivalent to -ffunction-sections).
    let main_section = obj.add_subsection(object::write::StandardSection::Text, b"main");
    let _main_offset = obj.add_symbol_data(
        main_symbol,
        main_section,
        &main_data,
        cwasm_info.max_alignment,
    );

    let mut writer = std::io::BufWriter::new(output);
    writer.write_all(&obj.write()?)?;
    std::io::Write::flush(&mut writer)?;

    Ok(())
}
