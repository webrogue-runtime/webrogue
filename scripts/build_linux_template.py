#!/usr/bin/env python3

from __future__ import annotations

import argparse
import glob
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LINUX_DIR = REPO_ROOT / "linux"
SCRIPTS_DIR = Path(__file__).resolve().parent

# ``tree_shake`` lives next to this script; make the import work however
# this file was invoked (running it as a script already puts its directory
# on sys.path, but be explicit).
sys.path.insert(0, str(SCRIPTS_DIR))
import tree_shake  # noqa: E402

# (artifact directory suffix, cargo features) per built variant.
FEATURE_SETS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("nogfx", ()),
    ("gfx-novulkan-nowebgpu", ("gfx",)),
    ("gfx-vulkan-nowebgpu", ("gfx", "vulkan")),
    ("gfx-novulkan-webgpu", ("gfx", "webgpu")),
    ("gfx-vulkan-webgpu", ("gfx", "vulkan", "webgpu")),
)

# Dynamic-linker path per arch, as in the shell scripts' `case "$ARCH"`.
INTERPRETERS: dict[str, dict[str, str]] = {
    "musl": {
        "x86_64": "/lib/ld-musl-x86_64.so.1",
        "aarch64": "/lib/ld-musl-aarch64.so.1",
    },
    "gnu": {
        "x86_64": "/lib64/ld-linux-x86_64.so.2",
        "aarch64": "/lib/ld-linux-aarch64.so.1",
    },
}


def run(cmd: list[str | Path], *, cwd: Path = LINUX_DIR) -> None:
    """Run a command with tracing, like ``set -x``; fail on nonzero exit."""
    parts = [str(part) for part in cmd]
    print("+ " + shlex.join(parts), file=sys.stderr)
    subprocess.run(parts, cwd=cwd, check=True)


def expand(patterns: list[str]) -> list[Path]:
    """Expand shell-style glob patterns, failing on an empty match.

    The shell scripts relied on the shell expanding e.g.
    ``/usr/lib/gcc/$ARCH-alpine-linux-musl/*/crtbeginT.o`` and on ``cp``
    failing (``set -e``) when a pattern matched nothing.
    """
    paths: list[Path] = []
    for pattern in patterns:
        matches = sorted(glob.glob(pattern))
        if not matches:
            raise FileNotFoundError(f"no file matches pattern: {pattern}")
        paths.extend(Path(match) for match in matches)
    return paths


def copy_many(patterns: list[str], dest_dir: Path) -> None:
    for source in expand(patterns):
        print(f"+ cp {source} {dest_dir}/", file=sys.stderr)
        shutil.copy2(source, dest_dir)


LICENSE_FILES = ("LICENSE", "NOTICE")


def copy_license_files(
    dest_dir: Path,
    features: tuple[str, ...],
    variant_name: str,
    target_triple: str,
) -> None:
    """Ship LICENSE/NOTICE plus a per-variant third-party inventory.

    The inventory is generated for exactly this artifact variant
    (root package + features + target), so e.g. the nogfx artifact
    does not list virglrenderer.
    """
    for name in LICENSE_FILES:
        shutil.copy2(REPO_ROOT / name, dest_dir)
    cmd = [
        "cargo", "run", "-q", "-p", "webrogue-licenses-gen", "--",
        "--root", "webrogue-aot-lib",
        "--target", target_triple,
        "--variant", variant_name,
        "--output", str(dest_dir / "THIRD_PARTY_LICENSES.txt"),
    ]
    if features:
        cmd += ["--features", ",".join(features)]
    result = subprocess.run(cmd, cwd=REPO_ROOT, capture_output=True, text=True)
    if result.returncode != 0:
        print(
            f"WARNING: failed to generate THIRD_PARTY_LICENSES.txt for "
            f"{dest_dir}:\n{result.stderr}",
            file=sys.stderr,
        )
        fallback = REPO_ROOT / "THIRD_PARTY_LICENSES.txt"
        if fallback.is_file():
            shutil.copy2(fallback, dest_dir / fallback.name)


def reset_dir(path: Path) -> None:
    """``rm -rf`` then ``mkdir -p``."""
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)


def copy_stripped_so(source: Path, common_out_dir: Path) -> None:
    """Copy a shared library with its loadable sections emptied out.

    Port of the gnu script's ``copy_stripped_so``: sections that objdump
    reports as CONTENTS are blanked with objcopy so the shipped copies
    contain only the dynamic symbols the final link needs.  (The shell
    version also made a ``.u`` copy first and deleted it again without
    ever using it; that no-op is dropped.)
    """
    out_file = common_out_dir / source.name
    sections_to_shrink = (
        ".text",
        ".rodata",
        ".data",
        ".init",
        ".fini",
        ".plt",
        ".plt.sec",
    )
    # The shell version greps objdump output for a line containing both
    # " <section> " and CONTENTS; keep that exact test.
    objdump = subprocess.run(
        ["objdump", "-h", str(source)],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    lines = objdump.stdout.splitlines()
    objcopy_args: list[str] = []
    for section in sections_to_shrink:
        if any(f" {section} " in line and "CONTENTS" in line for line in lines):
            objcopy_args += ["--update-section", f"{section}=/dev/null"]

    if objcopy_args:
        run(["objcopy", *objcopy_args, str(source), str(out_file)])
    else:
        print(f"+ cp {source} {out_file}", file=sys.stderr)
        shutil.copy2(source, out_file)
    run(["strip", "--strip-unneeded", str(out_file)])


def prepare_common_out_dir(
    libc: str, arch: str, common_out_dir: Path, gcc_dir: str | None
) -> None:
    reset_dir(common_out_dir)
    if libc == "musl":
        copy_many(
            [
                "/usr/lib/crt1.o",
                "/usr/lib/crti.o",
                f"/usr/lib/gcc/{arch}-alpine-linux-musl/*/crtbeginT.o",
                f"/usr/lib/gcc/{arch}-alpine-linux-musl/*/crtend.o",
                "/usr/lib/crtn.o",
                "/usr/lib/libgcc_s.so.1",
                "/usr/lib/libc.so",
            ],
            common_out_dir,
        )
        run(
            [
                "strip",
                "--strip-debug",
                *[str(path) for path in sorted(common_out_dir.iterdir())],
            ]
        )
    else:
        assert gcc_dir is not None
        copy_many(
            [
                "/lib/../lib64/crt1.o",
                "/lib/../lib64/crti.o",
                f"{gcc_dir}/crtbegin.o",
                f"{gcc_dir}/libgcc.a",
                "/usr/lib64/libc_nonshared.a",
                f"{gcc_dir}/crtend.o",
                "/lib/../lib64/crtn.o",
            ],
            common_out_dir,
        )
        for name in (
            "libm.so.6",
            "libpthread.so",
            "libdl.so",
            "libgcc_s.so.1",
            "libc.so.6",
        ):
            copy_stripped_so(Path("/lib64") / name, common_out_dir)


def link_command(
    libc: str,
    arch: str,
    common_out_dir: Path,
    interpreter_path: str,
    lld_arch_args: list[str],
    archive: str,
    output: str,
) -> list[str]:
    """The final ``ld.lld`` command, with ``{archive}``/``{output}``
    placeholders when called for tree-shaking."""
    empty_obj = str(LINUX_DIR / f"empty.{libc}.{arch}.o")
    common = str(common_out_dir)
    if libc == "musl":
        return [
            "ld.lld",
            "-z",
            "now",
            "-z",
            "relro",
            "--hash-style=gnu",
            "--build-id",
            "--eh-frame-hdr",
            "-dynamic-linker",
            interpreter_path,
            "-o",
            output,
            "--no-as-needed",
            *lld_arch_args,
            f"{common}/crt1.o",
            f"{common}/crti.o",
            f"{common}/crtbeginT.o",
            archive,
            empty_obj,
            f"{common}/libgcc_s.so.1",
            f"{common}/libc.so",
            f"{common}/crtend.o",
            f"{common}/crtn.o",
        ]
    return [
        "ld.lld",
        "--hash-style=gnu",
        "--build-id",
        "--eh-frame-hdr",
        "-dynamic-linker",
        interpreter_path,
        "-o",
        output,
        *lld_arch_args,
        f"{common}/crt1.o",
        f"{common}/crti.o",
        f"{common}/crtbegin.o",
        archive,
        empty_obj,
        f"{common}/libm.so.6",
        f"{common}/libpthread.so",
        f"{common}/libdl.so",
        f"{common}/libgcc_s.so.1",
        f"{common}/libgcc.a",
        f"{common}/libc.so.6",
        f"{common}/libc_nonshared.a",
        f"{common}/crtend.o",
        f"{common}/crtn.o",
    ]


def build(libc: str, arch: str) -> None:
    if arch not in INTERPRETERS[libc]:
        raise ValueError(f"Unsupported ARCH: {arch}")

    gcc_dir: str | None = None
    if libc == "gnu":
        gcc_version = os.environ.get("GCC_VERSION")
        if not gcc_version:
            raise ValueError(
                "GCC_VERSION environment variable is not set "
                "(the gnu builder image sets it, see linux/gnu/Dockerfile)"
            )
        gcc_dir = (
            f"/opt/rh/gcc-toolset-{gcc_version}/root/usr/lib/gcc/"
            f"{arch}-redhat-linux/{gcc_version}"
        )

    target_triple = f"{arch}-unknown-linux-{libc}"
    target_dir = LINUX_DIR / libc / arch / "target"
    empty_obj = LINUX_DIR / f"empty.{libc}.{arch}.o"
    common_out_dir = REPO_ROOT / "aot_artifacts" / (
        f"linux-{arch}cpu-{'musllibc' if libc == 'musl' else 'gnulibc'}"
    )

    prepare_common_out_dir(libc, arch, common_out_dir, gcc_dir)

    os.environ["RUSTUP_TOOLCHAIN"] = "nightly"

    main_o = LINUX_DIR / "main.o"
    compile_main = ["clang"]
    if libc == "gnu":
        compile_main.append(f"--gcc-install-dir={gcc_dir}")
    compile_main += ["main.c", "-nostdlib", "-c", "-o", "main.o"]

    copy_license_files(common_out_dir, (), "aot-nogfx", target_triple)

    try:
        run(compile_main)

        for variant, features in FEATURE_SETS:
            out_dir = Path(f"{common_out_dir}-{variant}")
            reset_dir(out_dir)
            copy_license_files(out_dir, features, f"aot-{variant}", target_triple)

            cargo_flags = [
                "cargo",
                "build",
                f"--manifest-path={REPO_ROOT / 'crates/aot-lib/Cargo.toml'}",
                f"--target-dir={target_dir}",
                f"--target={target_triple}",
                "--profile",
                "aot",
                "-Z",
                "build-std",
            ]
            if features:
                cargo_flags.append(f"--features={','.join(features)}")
            run(cargo_flags)

            archive = out_dir / "libwebrogue_aot_lib.a"
            built = target_dir / target_triple / "aot" / "libwebrogue_aot_lib.a"
            print(f"+ cp {built} {archive}", file=sys.stderr)
            shutil.copy2(built, archive)

            for leftover in LINUX_DIR.glob("process_dump*"):
                if leftover.is_file() or leftover.is_symlink():
                    leftover.unlink()

            # Sanity-check that the raw archive links with clang/lld
            # before spending time tree-shaking it (and throw the
            # resulting executable away, as the shell scripts did).
            if libc == "musl":
                sanity_clang = [
                    "clang",
                    "main.o",
                    str(archive),
                    str(empty_obj),
                    "-o",
                    "a.out",
                    "-fuse-ld=lld",
                    "-Wl,--threads=1",
                ]
            else:
                sanity_clang = [
                    "clang",
                    "-v",
                    f"--gcc-install-dir={gcc_dir}",
                    "main.o",
                    str(archive),
                    str(empty_obj),
                    "-static-libstdc++",
                    "-lm",
                    "-lpthread",
                    "-ldl",
                    "-o",
                    "a.out",
                    "-fuse-ld=lld",
                    "-Wl,--threads=1",
                ]
            try:
                run(sanity_clang)
            finally:
                (LINUX_DIR / "a.out").unlink(missing_ok=True)

            interpreter_path = INTERPRETERS[libc][arch]
            if arch == "x86_64":
                lld_arch_args = ["-m", "elf_x86_64"]
            else:  # aarch64
                lld_arch_args = ["-m", "aarch64linux"]
                if libc == "musl":
                    # Shipped alongside the archive in the per-variant dir.
                    shutil.copy2(interpreter_path, out_dir)
                else:
                    # Shipped in the common dir and also fed to ld.lld
                    # as an input object (note the -EL flag).
                    shutil.copy2(interpreter_path, common_out_dir)
                    lld_arch_args = [
                        "-EL",
                        "-m",
                        "aarch64linux",
                        str(common_out_dir / "ld-linux-aarch64.so.1"),
                    ]

            run(["llvm-ar", "q", str(archive), "main.o"])
            if libc == "musl":
                run(
                    [
                        "llvm-ar",
                        "qLs",
                        str(archive),
                        "/usr/lib/libssp_nonshared.a",
                        *[
                            str(path)
                            for path in expand(
                                [
                                    f"/usr/lib/gcc/{arch}-alpine-linux-musl/"
                                    "*/libgcc.a"
                                ]
                            )
                        ],
                    ]
                )
            else:
                run(["strip", "--strip-debug", str(archive)])
                run(
                    [
                        "objcopy",
                        "--remove-section=.eh_frame",
                        "--remove-section=.eh_frame_hdr",
                        str(archive),
                    ]
                )

            # Use the final link command as an oracle to remove objects
            # that the linker does not need.
            probe = link_command(
                libc,
                arch,
                common_out_dir,
                interpreter_path,
                lld_arch_args,
                "{archive}",
                "{output}",
            )
            tree_shake.tree_shake(
                archive=archive,
                output=archive,
                machine=arch,
                probe_commands=[probe],
            )

            final_link = link_command(
                libc,
                arch,
                common_out_dir,
                interpreter_path,
                lld_arch_args,
                str(archive),
                "aot",
            )
            try:
                run(final_link)
            finally:
                (LINUX_DIR / "aot").unlink(missing_ok=True)
    finally:
        main_o.unlink(missing_ok=True)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Build the Linux AOT template artifacts for one libc. "
            "Normally invoked via linux/<libc>/build_template.sh by "
            "linux/build.sh, inside the builder container."
        )
    )
    parser.add_argument(
        "libc",
        choices=("gnu", "musl"),
        help="libc to build the template artifacts for",
    )
    parser.add_argument(
        "--arch",
        default=os.environ.get("ARCH"),
        help="target architecture, x86_64 or aarch64 (default: $ARCH)",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if not args.arch:
        print(
            "error: target architecture not given "
            "(pass --arch or set ARCH; linux/build.sh containers set it)",
            file=sys.stderr,
        )
        return 1
    try:
        build(args.libc, args.arch)
    except subprocess.CalledProcessError as exc:
        print(f"error: command failed with exit code {exc.returncode}", file=sys.stderr)
        return exc.returncode or 1
    except (OSError, ValueError, tree_shake.TreeShakeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
