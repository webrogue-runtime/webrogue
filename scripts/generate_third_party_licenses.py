#!/usr/bin/env python3
"""Generate THIRD_PARTY_LICENSES.txt for a Webrogue release archive.

Builds the inventory from `cargo metadata` (the full resolved Cargo
graph, all targets/features in Cargo.lock), so every crates.io / git
dependency of the shipped artifacts is listed with its SPDX license
expression, authors and extracted copyright lines. License *texts*
found in each package are de-duplicated into a shared appendix.

Part C additionally lists the non-Cargo components that are compiled
into, downloaded by, or redistributed with Webrogue artifacts
(virglrenderer/Mesa, MoltenVK, LLD/LLVM, Binaryen, zstd C library,
musl/glibc/bionic, libgcc, Microsoft CRT). Their texts come from the
checked-in copies in crates/licenses/licenses/ -- the same curated
set embedded in the binary behind `webrogue licenses` -- so this
script works in a plain checkout without submodules initialized.

Usage:
    python3 scripts/generate_third_party_licenses.py \
        [--output THIRD_PARTY_LICENSES.txt] [--manifest-path Cargo.toml]

Exits non-zero if any package in the graph declares neither a license
expression nor a license file. Pair with `cargo deny check licenses`
(deny.toml) in CI to fail when a new dependency brings a license
outside the audited allowlist.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LICENSES_DIR = REPO_ROOT / "crates" / "licenses" / "licenses"

LICENSE_FILE_GLOBS = ("LICENSE*", "LICENCE*", "COPYING*", "NOTICE*")
MAX_TEXT_FILES_PER_PACKAGE = 4

# Non-Cargo components shipped/embedded by Webrogue artifacts, mapped to
# the checked-in license text that describes them. Keep in sync with
# crates/licenses/src/lib.rs.
NON_CARGO_COMPONENTS = [
    (
        "Webrogue itself",
        "crates/licenses/src/lib.rs (WEBROGUE_LICENSE = root LICENSE)",
        "NOTICE + LICENSE at the repository root",
    ),
    (
        "wasmtime / cranelift (Webrogue fork, external/wasmtime)",
        "Apache-2.0 WITH LLVM-exception",
        "LICENSES_DIR/apache-2.0-llvm-extension.txt",
    ),
    (
        "wasi-gfx-runtime (external/wasi-gfx-runtime)",
        "Apache-2.0 WITH LLVM-exception",
        "LICENSES_DIR/apache-2.0-llvm-extension.txt",
    ),
    (
        "LLVM / LLD (lld.wasm embedded via crates/lld)",
        "Apache-2.0 WITH LLVM-exception",
        "LICENSES_DIR/apache-2.0-llvm-extension.txt",
    ),
    (
        "Binaryen (via the wasm-opt crate / wasm-opt tool)",
        "Apache-2.0",
        "LICENSES_DIR/apache-2.0.txt",
    ),
    (
        "virglrenderer + Mesa-derived C sources (external/virglrenderer)",
        "MIT (per-file Mesa headers retained upstream); Khronos epoxy headers Apache-2.0",
        "LICENSES_DIR/virglrenderer.txt",
    ),
    (
        "MoltenVK (macOS: statically linked; Apple templates: bundled)",
        "Apache-2.0, Copyright (c) The Brenwill Workshop Ltd. and contributors",
        "LICENSES_DIR/apache-2.0.txt",
    ),
    (
        "zstd Rust wrapper + Zstandard C library (external/zstd-rs fork)",
        "Wrapper BSD-3-Clause; C library BSD-2-Clause (GPL-2.0 alternative not used)",
        "LICENSES_DIR/zstd.txt",
    ),
    (
        "musl libc (musl targets, dynamically linked)",
        "MIT, Copyright (c) 2005-2020 Rich Felker, et al.",
        "LICENSES_DIR/musl.txt",
    ),
    (
        "glibc (GNU targets; linked dynamically on end systems)",
        "LGPL-2.1-only (library); see text",
        "LICENSES_DIR/lgpl-2.1.txt",
    ),
    (
        "Android bionic (system library on Android, dynamically linked)",
        "Apache-2.0",
        "LICENSES_DIR/apache-2.0.txt",
    ),
    (
        "libgcc (statically linked into generated Linux apps)",
        "GPL-3.0-only WITH GCC Runtime Library Exception",
        "LICENSES_DIR/gpl-3.0.txt + gcc-exception-for-gpl-3-0.txt",
    ),
    (
        "Microsoft Visual C++ Runtime / Universal CRT (Windows artifacts)",
        "Microsoft Visual Studio 2022 Distributable Code terms (summary in text)",
        "LICENSES_DIR/microsoft-crt.txt",
    ),
]


def load_cargo_metadata(manifest_path: Path) -> dict:
    cmd = [
        "cargo", "metadata", "--format-version", "1",
        "--manifest-path", str(manifest_path),
    ]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"error: {' '.join(cmd)} failed:\n{result.stderr}")
    return json.loads(result.stdout)


def find_license_texts(pkg: dict) -> list[Path]:
    pkg_dir = Path(pkg["manifest_path"]).parent
    paths: list[Path] = []
    license_file = pkg.get("license_file")
    if license_file:
        candidate = pkg_dir / license_file
        if candidate.is_file():
            paths.append(candidate)
    if not paths:
        for pattern in LICENSE_FILE_GLOBS:
            for candidate in sorted(pkg_dir.glob(pattern)):
                if candidate.is_file() and candidate not in paths:
                    paths.append(candidate)
                if len(paths) >= MAX_TEXT_FILES_PER_PACKAGE:
                    break
    return paths


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace").strip()


COPYRIGHT_LINE_RE = re.compile(r"^(Copyright\b|©|Portions?\b.*Copyright\b)")
COPYRIGHT_NOTICE_RE = re.compile(
    r"copyright\s*(\([cC]\)|©|\d{4})|©\s*\d{4}", re.IGNORECASE
)


def extract_copyright_lines(texts: list[str]) -> list[str]:
    """Keep actual copyright notice lines, not body text mentioning the word."""
    lines: list[str] = []
    for text in texts:
        for line in text.splitlines():
            stripped = line.strip().lstrip("*/#; ").strip()
            if "[yyyy]" in stripped:
                continue
            if COPYRIGHT_LINE_RE.match(stripped) or COPYRIGHT_NOTICE_RE.search(
                stripped[:40]
            ):
                if stripped not in lines:
                    lines.append(stripped)
    return lines[:20]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default="THIRD_PARTY_LICENSES.txt")
    parser.add_argument(
        "--manifest-path",
        default=str(REPO_ROOT / "Cargo.toml"),
        help="manifest of the workspace whose graph to inventory",
    )
    args = parser.parse_args()

    metadata = load_cargo_metadata(Path(args.manifest_path))
    workspace_ids = set(metadata["workspace_members"])

    # De-duplicated license texts: sha256(normalized) -> (id, text)
    text_ids: dict[str, str] = {}
    texts: dict[str, str] = {}

    def register_text(text: str) -> str:
        key = hashlib.sha256(text.encode()).hexdigest()
        if key not in texts:
            text_ids[key] = f"T{len(texts) + 1}"
            texts[key] = text
        return text_ids[key]

    # Pre-register the curated non-Cargo texts so Part C can reference them.
    curated: dict[str, str] = {}
    for path in sorted(LICENSES_DIR.glob("*.txt")):
        curated[path.name] = register_text(read_text(path))
    # libgcc entry combines two files.
    gpl = (LICENSES_DIR / "gpl-3.0.txt")
    gcc_exc = (LICENSES_DIR / "gcc-exception-for-gpl-3-0.txt")
    if gpl.is_file() and gcc_exc.is_file():
        curated["gpl-3.0.txt + gcc-exception-for-gpl-3-0.txt"] = register_text(
            read_text(gpl) + "\n\n" + read_text(gcc_exc)
        )

    packages = [
        p for p in metadata["packages"] if p["id"] not in workspace_ids
    ]
    packages.sort(key=lambda p: (p["name"].lower(), p["version"]))

    missing: list[str] = []
    entries: list[str] = []
    for pkg in packages:
        license_expr = pkg.get("license") or (
            f"LicenseRef(file:{pkg['license_file']})" if pkg.get("license_file") else None
        )
        text_paths = find_license_texts(pkg)
        if not license_expr and not text_paths:
            missing.append(f"{pkg['name']} {pkg['version']}")
        pkg_texts = [read_text(p) for p in text_paths]
        text_refs = ", ".join(register_text(t) for t in pkg_texts if t)
        copyright_lines = extract_copyright_lines(pkg_texts)

        lines = [f"{pkg['name']} {pkg['version']}"]
        if license_expr:
            lines.append(f"  License: {license_expr}")
        if pkg.get("authors"):
            lines.append(f"  Authors: {', '.join(pkg['authors'])}")
        if pkg.get("repository"):
            lines.append(f"  Source: {pkg['repository']}")
        elif pkg.get("source"):
            lines.append(f"  Source: {pkg['source']}")
        for line in copyright_lines:
            lines.append(f"  {line}")
        if text_refs:
            lines.append(f"  License text: Appendix {text_refs}")
        else:
            lines.append("  License text: see SPDX license expression above")
        entries.append("\n".join(lines))

    if missing:
        print("error: packages without any license information:", file=sys.stderr)
        for name in missing:
            print(f"  {name}", file=sys.stderr)
        return 2

    out: list[str] = []
    out.append("THIRD-PARTY LICENSES FOR WEBROGUE")
    out.append("==================================")
    out.append("")
    out.append(
        "Generated by scripts/generate_third_party_licenses.py from the resolved\n"
        "Cargo dependency graph (Cargo.lock), plus the non-Cargo components in\n"
        "Part C. Webrogue itself is Apache-2.0 WITH LLVM-exception (see LICENSE\n"
        "and NOTICE). Audit policy: deny.toml (`cargo deny check licenses`)."
    )
    out.append("")
    out.append(f"Part A: Cargo dependencies ({len(entries)} packages)")
    out.append("-" * 70)
    out.append("\n\n".join(entries))
    out.append("")
    out.append("Part B: License texts referenced above")
    out.append("-" * 70)
    # Emit in id order.
    for key in sorted(texts, key=lambda k: int(text_ids[k][1:])):
        out.append(f"[{text_ids[key]}]")
        out.append(texts[key])
        out.append("")
    out.append("Part C: Non-Cargo components in Webrogue artifacts")
    out.append("-" * 70)
    for name, license_desc, ref in NON_CARGO_COMPONENTS:
        if ref.startswith("LICENSES_DIR/"):
            file_name = ref[len("LICENSES_DIR/"):]
            text_id = curated.get(file_name, "(missing)")
            out.append(f"{name}\n  {license_desc}\n  License text: Appendix {text_id}\n")
        else:
            out.append(f"{name}\n  {license_desc}\n  {ref}\n")

    output_path = Path(args.output)
    output_path.write_text("\n".join(out).rstrip() + "\n", encoding="utf-8")
    print(
        f"wrote {output_path} ({len(entries)} Cargo packages, "
        f"{len(texts)} unique license texts, {len(NON_CARGO_COMPONENTS)} non-Cargo components)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
