# It might be needed to set LongPathsEnabled registry key to let MSVC function properly with CMake. Try this PowerShell command:
# New-ItemProperty -Path "HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem" -Name "LongPathsEnabled" -Value 1 -PropertyType DWORD -Force

import os
import shutil
import sys
import subprocess
# import json
# import requests
# import zipfile

repo_dir = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
template_dir = os.path.join(repo_dir, "windows")

import tree_shake

rust_arch = sys.argv[1]
win_arch = sys.argv[2]

sdk_dir = os.environ["WindowsSdkDir"]
sdk_version = os.environ["WindowsSDKVersion"].removesuffix("\\")
vc_tools_install_dir = os.environ["VCToolsInstallDir"]

# Record the exact MSVC toolset version used: the Microsoft CRT license
# text shipped with the artifacts (crates/licenses/licenses/microsoft-crt.txt)
# is written against the Visual Studio 2022 (v143 / 14.x) REDIST list, so
# the version that was actually used must travel with the artifacts.
vc_tools_version = os.path.basename(os.path.normpath(vc_tools_install_dir))
print(f"VCToolsInstallDir={vc_tools_install_dir} (version {vc_tools_version})")
if not vc_tools_version.startswith("14."):
    print(
        "WARNING: MSVC toolset version is not 14.x (Visual Studio 2022/v143); "
        "the bundled microsoft-crt.txt summary may not match this toolset"
    )

# virgl doesn't seem to support MSVC
os.environ["CC"] = "clang-cl"
os.environ["CXX"] = "clang-cl"
os.environ["RUSTUP_TOOLCHAIN"] = "nightly"

empty_wrapp = os.path.join(repo_dir, "tests", "fixtures", "empty", "webrogue.json")
subprocess.run(
    [
        "cargo",
        "run",
        "--no-default-features",
        "--features=internal-compile-object",
        "--release",
        "--",
        "internal",
        "compile-object",
        str(empty_wrapp),
        f"windows\\empty-{rust_arch}.obj",
        f"{rust_arch}-windows-msvc",
    ],
    cwd=str(repo_dir),
).check_returncode()

def copy_license_files(dest_dir, features, variant_name):
    """Ship LICENSE/NOTICE plus a per-variant third-party inventory.

    The inventory is generated for exactly this artifact variant
    (root package + features + target), so e.g. the nogfx artifact
    does not list virglrenderer.
    """
    for name in ("LICENSE", "NOTICE"):
        shutil.copy2(os.path.join(repo_dir, name), dest_dir)
    target_triple = f"{rust_arch}-pc-windows-msvc"
    cmd = [
        "cargo", "run", "-q", "-p", "webrogue-licenses-gen", "--",
        "--root", "webrogue-aot-lib",
        "--target", target_triple,
        "--variant", variant_name,
        "--output", os.path.join(dest_dir, "THIRD_PARTY_LICENSES.txt"),
    ]
    if features:
        cmd += ["--features", ",".join(features)]
    result = subprocess.run(cmd, cwd=repo_dir, capture_output=True, text=True)
    if result.returncode != 0:
        print(
            f"WARNING: failed to generate THIRD_PARTY_LICENSES.txt for "
            f"{dest_dir}:\n{result.stderr}"
        )
        fallback = os.path.join(repo_dir, "THIRD_PARTY_LICENSES.txt")
        if os.path.exists(fallback):
            shutil.copy2(fallback, dest_dir)


def batched(iterable, n):
    l = len(iterable)
    for ndx in range(0, l, n):
        yield iterable[ndx : min(ndx + n, l)]

common_out_dir = os.path.join(repo_dir, "aot_artifacts", f"windows-{rust_arch}cpu")
if not os.path.exists(common_out_dir):
    os.makedirs(common_out_dir)
with open(os.path.join(common_out_dir, "VCToolsVersion.txt"), "w") as f:
    f.write(vc_tools_version + "\n")
copy_license_files(common_out_dir, (), "aot-nogfx")

feature_sets = [
    ("nogfx", ()),
    ("gfx-novulkan-nowebgpu", ("gfx",)),
    ("gfx-vulkan-nowebgpu", ("gfx", "vulkan")),
    ("gfx-novulkan-webgpu", ("gfx", "webgpu")),
    ("gfx-vulkan-webgpu", ("gfx", "vulkan", "webgpu")),
]

for variant, features in feature_sets:
    out_dir = os.path.join(repo_dir, "aot_artifacts", f"windows-{rust_arch}cpu-{variant}")
    if not os.path.exists(out_dir):
        os.makedirs(out_dir)
    with open(os.path.join(out_dir, "VCToolsVersion.txt"), "w") as f:
        f.write(vc_tools_version + "\n")
    copy_license_files(out_dir, features, f"aot-{variant}")

    cargo_flags = [
        f"--target={rust_arch}-pc-windows-msvc",
        "--profile=aot",
        "-Z",
        "build-std",
    ]
    if features:
        cargo_flags.append(f"--features={','.join(features)}")

    subprocess.run(
        [
            "cargo",
            "build",
            "--manifest-path=../crates/aot-lib/Cargo.toml",
            "--target-dir=./target",
        ] + cargo_flags,
        cwd=str(template_dir),
    ).check_returncode()

    for win_type in ["gui", "console"]:
        subprocess.run(
            [
                "clang",
                "-target",
                f"{rust_arch}-pc-win32",
                "-c",
                "main.c",
                "-o",
                f"{win_type}.obj",
                "-fms-compatibility-version=19",
                "-fms-extensions",
                "-fdelayed-template-parsing",
                "-fexceptions",
                "-mthread-model",
                "posix",
                "-fno-threadsafe-statics",
                "-Wno-msvc-not-found",
                "-DWIN32",
                "-D_WIN32",
                "-D_MT",
                "-D_DLL",
                "-Xclang",
                "-disable-llvm-verifier",
                "-D_CRT_SECURE_NO_WARNINGS",
                "-D_CRT_NONSTDC_NO_DEPRECATE",
                "-U__GNUC__",
                "-U__gnu_linux__",
                "-U__GNUC_MINOR__",
                "-U__GNUC_PATCHLEVEL__",
                "-U__GNUC_STDC_INLINE__",
                f"-I{os.path.join(sdk_dir, 'Include', sdk_version , 'um')}",
                f"-I{os.path.join(sdk_dir, 'Include', sdk_version , 'shared')}",
                # "-I$XWIN_PATH/crt/include",
                f"-I{os.path.join(sdk_dir, 'Include', sdk_version , 'ucrt')}",
                f"-DWR_WIN_TYPE_{win_type}",
            ],
            cwd=str(template_dir),
        ).check_returncode()
        obj_out_path = os.path.join(common_out_dir, f"{win_type}.obj")
        if os.path.exists(obj_out_path):
            os.remove(obj_out_path)
        os.rename(
            os.path.join(template_dir, f"{win_type}.obj"),
            obj_out_path,
        )
    um_lib_dir = os.path.join(sdk_dir, "Lib", sdk_version, "um", win_arch)

    webrogue_aot_lib_path = os.path.join(template_dir, "webrogue_aot_lib.lib")
    if os.path.exists(webrogue_aot_lib_path):
        os.remove(webrogue_aot_lib_path)
    os.rename(
        os.path.join(
            template_dir,
            "target",
            f"{rust_arch}-pc-windows-msvc",
            "aot",
            "webrogue_aot_lib.lib",
        ),
        webrogue_aot_lib_path,
    )

    subprocess.run(
        [
            "llvm-ar",
            "qLs",
            webrogue_aot_lib_path,
            os.path.join(vc_tools_install_dir, "lib", win_arch, "libcpmt.lib"),
            os.path.join(vc_tools_install_dir, "lib", win_arch, "libvcruntime.lib"),
            os.path.join(vc_tools_install_dir, "lib", win_arch, "oldnames.lib"),
            os.path.join(vc_tools_install_dir, "lib", win_arch, "libcmt.lib"),
            os.path.join(sdk_dir, "Lib", sdk_version, "ucrt", win_arch, "libucrt.lib"),
            # os.path.join(um_lib_dir, "ws2_32.lib"),
            os.path.join(um_lib_dir, "ntdll.lib"),
            os.path.join(um_lib_dir, "AdvAPI32.Lib"),
            os.path.join(um_lib_dir, "bcrypt.lib"),
            os.path.join(um_lib_dir, "kernel32.lib"),
            # os.path.join(um_lib_dir, "UserEnv.Lib"),
            # os.path.join(um_lib_dir, "oleaut32.lib"),
            os.path.join(um_lib_dir, "ole32.lib"),
            os.path.join(um_lib_dir, "gdi32.lib"),
            os.path.join(um_lib_dir, "user32.lib"),
            os.path.join(um_lib_dir, "imm32.lib"),
            # os.path.join(um_lib_dir, "version.lib"),
            # os.path.join(um_lib_dir, "setupapi.lib"),
            # os.path.join(um_lib_dir, "winmm.lib"),
            # os.path.join(um_lib_dir, "shell32.lib"),
            # os.path.join(um_lib_dir, "uuid.lib"),
            os.path.join(um_lib_dir, "Uxtheme.lib"),
            os.path.join(um_lib_dir, "dwmapi.lib"),
        ],
        cwd=str(template_dir),
    ).check_returncode()

    lib_content_result = subprocess.run(
        ["llvm-ar", "t", webrogue_aot_lib_path],
        cwd=str(template_dir),
        stdout=subprocess.PIPE,
    )
    if lib_content_result.returncode:
        print(lib_content_result.stdout.decode())
        sys.exit(1)
    lib_content = lib_content_result.stdout.decode()

    lld_outputs: list[str] = []

    # Stage 1: use lld-link's verbose output to find objects that are never
    # referenced. This is fast but conservative, especially on AArch64.
    for win_type in ["gui", "console"]:
        obj_out_path = os.path.join(common_out_dir, f"{win_type}.obj")
        exe_path = os.path.join(template_dir, "aot.exe")
        lld_content_result = subprocess.run(
            [
                "lld-link",
                f"-out:{exe_path}",
                "-nologo",
                f"-machine:{win_arch}",
                os.path.join(template_dir, f"empty-{rust_arch}.obj"),
                obj_out_path,
                webrogue_aot_lib_path,
                "/nodefaultlib",
                "/threads:1",
                "/verbose",
            ],
            stderr=subprocess.PIPE,
            cwd=str(template_dir),
        )
        if lld_content_result.returncode:
            print(lld_content_result.stderr.decode())
            sys.exit(1)
        lld_outputs.append(lld_content_result.stderr.decode())

    prefix_str_1 = "lld-link: Loaded webrogue_aot_lib.lib("
    prefix_str_2 = "lld-link: Reading webrogue_aot_lib.lib("
    visited = set()

    for lld_output in lld_outputs:
        for line in lld_output.splitlines():
            if line.startswith(prefix_str_1):
                line = line[len(prefix_str_1) : line.find(")", len(prefix_str_1))]
                visited.add(line)
            elif line.startswith(prefix_str_2):
                line = line[len(prefix_str_2) : -2]
                visited.add(line)

    objects_to_remove = []

    for line in lib_content.splitlines():
        line = line.strip()
        if line.endswith(".dll"):
            continue
        if [1 for o in visited if line.endswith(o)]:
            continue
        objects_to_remove.append(line)


    for object_batch_to_remove in batched(objects_to_remove, 128):
        subprocess.run(
            ["llvm-ar", "d", webrogue_aot_lib_path] + list(object_batch_to_remove),
            cwd=str(template_dir),
        ).check_returncode()

    # Stage 2: use the linker as an oracle to remove the objects that stage 1 kept
    # conservatively. This is slower, but it finds many more dead objects.
    webrogue_aot_lib_out_path = os.path.join(out_dir, "webrogue_aot_lib.lib")
    tree_shake.tree_shake(
        archive=webrogue_aot_lib_path,
        objects=[
            os.path.join(common_out_dir, "gui.obj"),
            os.path.join(common_out_dir, "console.obj"),
        ],
        output=webrogue_aot_lib_out_path,
        machine=win_arch,
        app_obj=os.path.join(template_dir, f"empty-{rust_arch}.obj"),
    )
    os.remove(webrogue_aot_lib_path)

# mesa_version = "26.1.4"
# if not os.path.exists(os.path.join(template_dir, "lavapipe")):
#     os.makedirs(os.path.join(template_dir, "lavapipe"))
# lavapipe_archive_path = os.path.join(template_dir, "lavapipe", f"{win_arch}.7z")
# if not os.path.exists(os.path.join(template_dir, "lavapipe", f"{win_arch}.zip")):
#     response = requests.get(f"https://github.com/mmozeiko/build-mesa/releases/download/{mesa_version}/mesa-lavapipe-{win_arch}-{mesa_version}.7z")
#     with open(lavapipe_archive_path, "bw") as destination:
#         destination.write(response.content)
# subprocess.run(
#     [
#         "C:\\Program Files\\7-Zip\\7z.exe",
#         "e",
#         str(lavapipe_archive_path),
#         "-o" + str(out_dir),
#         "vulkan_lvp.dll"
#     ],
#     cwd=str(template_dir),
# ).check_returncode()
# if rust_arch == "x86_64":
#     if not os.path.exists(os.path.join(template_dir, "swiftshader")):
#         os.makedirs(os.path.join(template_dir, "swiftshader"))
#     if not os.path.exists(os.path.join(template_dir, "swiftshader", "x64.zip")):
#         response = requests.get("https://github.com/webrogue-runtime/swiftshader-builder/releases/download/latest_build/windows_x64.zip")
#         with open(os.path.join(template_dir, "swiftshader", "x64.zip"), "bw") as destination:
#             destination.write(response.content)
#     with zipfile.ZipFile(os.path.join(template_dir, "swiftshader", "x64.zip"), "r") as zip_ref:
#         with open(os.path.join(out_dir, "vk_swiftshader.dll"), "wb") as destination:
#             destination.write(zip_ref.read("x64/vk_swiftshader.dll"))
