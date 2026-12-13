const WEBROGUE_LICENSE: &str = include_str!("../../../LICENSE");

const APACHE_2_0: &str = include_str!("../licenses/apache-2.0.txt");
const APACHE_2_0_LLVM: &str = include_str!("../licenses/apache-2.0-llvm-extension.txt");
const LGPL_2_1: &str = include_str!("../licenses/lgpl-2.1.txt");
const GPL_3_0_GCC: &str = concat!(
    include_str!("../licenses/gpl-3.0.txt"),
    "\n",
    include_str!("../licenses/gcc-exception-for-gpl-3-0.txt")
);
const ZSTD: &str = include_str!("../licenses/zstd.txt");
const VIRGLRENDERER: &str = include_str!("../licenses/virglrenderer.txt");
const MUSL: &str = include_str!("../licenses/musl.txt");
const MICROSOFT_CRT: &str = include_str!("../licenses/microsoft-crt.txt");
// MoltenVK is Apache-2.0; upstream files are copyright The Brenwill
// Workshop Ltd. (original author) and contributors, stewarded by the
// Khronos Group. LICENSE text is identical to apache-2.0.txt.
const MOLTENVK: &str = concat!(
    "MoltenVK (Khronos Group; statically linked on macOS and bundled\n",
    "into generated Apple apps). Copyright (c) The Brenwill Workshop\n",
    "Ltd. and MoltenVK contributors.\n\n",
    include_str!("../licenses/apache-2.0.txt")
);

const LICENSES: &[(&str, &str)] = &[
    ("webrogue", WEBROGUE_LICENSE),
    ("wasmtime", APACHE_2_0_LLVM),
    ("cranelift", APACHE_2_0_LLVM),
    // ("wasi-gfx-runtime", APACHE_2_0_LLVM),
    ("llvm", APACHE_2_0_LLVM),
    ("binaryen", APACHE_2_0),
    ("virglrenderer", VIRGLRENDERER),
    ("moltenvk", MOLTENVK),
    ("zstd", ZSTD),
    ("microsoft_crt", MICROSOFT_CRT),
    ("glibc", LGPL_2_1),
    ("musl", MUSL),
    ("bionic", APACHE_2_0),
    ("libgcc", GPL_3_0_GCC),
];

pub fn get_licenses() -> impl Iterator<Item = (&'static str, &'static str)> {
    LICENSES.iter().copied()
}
