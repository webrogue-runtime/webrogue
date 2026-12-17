# apple/template
cd $(dirname $0)
set -e
REPO_ROOT="$(pwd)/../.."
# apple/runtime
cd ../runtime

# Ship LICENSE/NOTICE plus a per-variant third-party inventory
# (generated for exactly this artifact variant/target).
# Usage: copy_license_files <dest> <variant> <features-csv-or-empty> <target-triple>
copy_license_files() {
    local dest="$1" variant="$2" features="$3" target="$4"
    mkdir -p "$dest"
    cp "$REPO_ROOT/LICENSE" "$REPO_ROOT/NOTICE" "$dest/"
    # POSIX sh has no arrays; build the argument list in "$@" instead.
    set -- --root webrogue-aot-lib --variant "$variant" --target "$target" --output "$dest/THIRD_PARTY_LICENSES.txt"
    if [ -n "$features" ]; then
        set -- "$@" --features "$features"
    fi
    if ! (cd "$REPO_ROOT" && cargo run -q -p webrogue-licenses-gen -- "$@"); then
        echo "WARNING: failed to generate THIRD_PARTY_LICENSES.txt for $dest" >&2
        if [ -f "$REPO_ROOT/THIRD_PARTY_LICENSES.txt" ]; then
            cp "$REPO_ROOT/THIRD_PARTY_LICENSES.txt" "$dest/"
        else
            echo "WARNING: THIRD_PARTY_LICENSES.txt missing in artifact dir $dest" >&2
        fi
    fi
}

sh setup.command

XC_FLAGS="-destination generic/platform=macOS -project webrogue.xcodeproj -scheme MacOS_Runner_ReleaseLocal -configuration ReleaseLocal"
XC_BUILD_DIR=$(xcodebuild $XC_FLAGS -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
xcodebuild $XC_FLAGS -parallelizeTargets -allowProvisioningUpdates

XC_FLAGS="-destination generic/platform=macOS -project webrogue.xcodeproj -scheme VirGLStub_macOS -configuration ReleaseLocal"
XC_BUILD_DIR=$(xcodebuild $XC_FLAGS -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
xcodebuild $XC_FLAGS -parallelizeTargets -allowProvisioningUpdates

rm -rf ../template/bin
mkdir -p ../template/bin
mkdir -p ../template/bin/macos
cp $XC_BUILD_DIR/rust_artifacts/runner/ReleaseLocal/macosx/libwebrogue_macos.a ../template/bin/macos/libwebrogue_macos.a
cp $XC_BUILD_DIR/ReleaseLocal/libVirGLImpl.a ../template/bin/macos/libVirGLImpl.a
cp $XC_BUILD_DIR/ReleaseLocal/libVirGLStub.a ../template/bin/macos/libVirGLStub.a
cp ../template/bin/macos/libVirGLImpl.a ../template/bin/macos/libVirGL.a
cp external/MoltenVK/MoltenVK/dylib/macOS/libMoltenVK.dylib ../template/bin/macos/libMoltenVK.dylib

# XC_FLAGS="-project webrogue.xcodeproj -scheme iOS_Runner_ReleaseLocal -configuration ReleaseLocal -destination"
# XC_DESTINATION_FLAG="generic/platform=iOS Simulator"
# XC_BUILD_DIR=$(xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
# xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -parallelizeTargets -allowProvisioningUpdates


for IOS_ENV in iphoneos iphonesimulator
do
    mkdir -p ../template/bin/$IOS_ENV
    case "$IOS_ENV" in
        iphonesimulator)
            XC_DESTINATION_FLAG="generic/platform=iOS Simulator"
            ;;
        iphoneos)
            XC_DESTINATION_FLAG="generic/platform=iOS"
            ;;
        *)
            exit 1
            ;;
    esac
    XC_FLAGS="-project webrogue.xcodeproj -scheme Cargo_iOS_runner -configuration ReleaseLocal -destination"
    XC_BUILD_DIR=$(xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
    xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -parallelizeTargets -allowProvisioningUpdates
    cp $XC_BUILD_DIR/rust_artifacts/ios_runner/ReleaseLocal/$IOS_ENV/libwebrogue_ios.a ../template/bin/$IOS_ENV/libwebrogue_ios.a

    XC_FLAGS="-project webrogue.xcodeproj -scheme runnerlib -configuration ReleaseLocal -destination"
    XC_BUILD_DIR=$(xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
    xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -parallelizeTargets -allowProvisioningUpdates
    cp $XC_BUILD_DIR/ReleaseLocal-$IOS_ENV/librunnerlib.a ../template/bin/$IOS_ENV/librunnerlib.a

    XC_FLAGS="-project webrogue.xcodeproj -scheme VirGLImpl_iOS -configuration ReleaseLocal -destination"
    XC_BUILD_DIR=$(xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
    xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -parallelizeTargets -allowProvisioningUpdates
    cp $XC_BUILD_DIR/ReleaseLocal-$IOS_ENV/libVirGLImpl.a ../template/bin/$IOS_ENV/libVirGLImpl.a
    cp ../template/bin/$IOS_ENV/libVirGLImpl.a ../template/bin/$IOS_ENV/libVirGL.a

    XC_FLAGS="-project webrogue.xcodeproj -scheme VirGLStub_iOS -configuration ReleaseLocal -destination"
    XC_BUILD_DIR=$(xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -showBuildSettings | grep -m 1 "BUILD_DIR =" | grep -oEi "\/.*" || exit 3)
    xcodebuild $XC_FLAGS "$XC_DESTINATION_FLAG" -parallelizeTargets -allowProvisioningUpdates
    cp $XC_BUILD_DIR/ReleaseLocal-$IOS_ENV/libVirGLStub.a ../template/bin/$IOS_ENV/libVirGLStub.a
done

# apple
cd ..
rm -rf template/aot
mkdir -p template/aot
cp runtime/macos/runner/aot.arm64.macosx.o template/aot/aot.arm64.macosx.o
cp runtime/macos/runner/aot.x86_64.macosx.o template/aot/aot.x86_64.macosx.o
cp runtime/ios/runner/aot.x86_64.iphonesimulator.o template/aot/aot.x86_64.iphonesimulator.o
cp runtime/ios/runner/aot.arm64.iphonesimulator.o template/aot/aot.arm64.iphonesimulator.o
cp runtime/ios/runner/aot.arm64.iphoneos.o template/aot/aot.arm64.iphoneos.o
cp runtime/macos/runner/aot.swrapp template/aot.swrapp

cp runtime/scripts/lipo_object_combiner.sh template/scripts/lipo_object_combiner.sh

mkdir -p template/macos
cp runtime/macos/runner/main.m template/macos/main.m
cp runtime/macos/runner/runner.entitlements template/macos/runner.entitlements

mkdir -p template/ios
cp runtime/ios/runner/main.m template/ios/main.m
cp runtime/ios/runner/Info.plist template/ios/Info.plist
cp runtime/ios/runner/ios.entitlements template/ios/ios.entitlements
cp -r runtime/external/MoltenVK/MoltenVK/static/MoltenVK.xcframework template/bin/MoltenVK.xcframework

rm -rf template/AppIcon.icon
cp -r runtime/AppIcon.icon template/AppIcon.icon
# apple/template
cd template
xcodegen
# a strange bug in xcconfig. TODO remove this line when it works without it
sed -i '' 's/..\/aot.xcconfig/aot.xcconfig/g' webrogue.xcodeproj/project.pbxproj

OUT_PATH=../../aot_artifacts/xcode
rm -rf $OUT_PATH
mkdir -p $OUT_PATH
mkdir -p $OUT_PATH/template
OUT_PATH="$(realpath $OUT_PATH)"
# The Xcode template carries both Vulkan and stub libraries -> gfx+vulkan superset.
copy_license_files "$OUT_PATH" aot-gfx-vulkan-webgpu gfx,vulkan,webgpu aarch64-apple-darwin
copy_license_files "$OUT_PATH/template" aot-gfx-vulkan-webgpu gfx,vulkan,webgpu aarch64-apple-darwin

TARGET_FILES=$(cat template_files.txt)

for TARGET_FILE in $TARGET_FILES; do
    TARGET_DIR=$(dirname $TARGET_FILE)
    mkdir -p $OUT_PATH/template/$TARGET_DIR
    cp ../../apple/template/$TARGET_FILE $OUT_PATH/template/$TARGET_FILE
done
echo "*" > $OUT_PATH/template/.gitignore

cat /dev/urandom | head -c 32 > $OUT_PATH/template_id
