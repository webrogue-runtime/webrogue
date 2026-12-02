//! Android manifest model for the no-Gradle APK path.

use crate::axml::{ANDROID_NS, Element, Encoding, Value};

/// Resource ID of `mipmap/ic_launcher` in the minimal resource table.
pub const ICON_RESOURCE_ID: u32 = 0x7f01_0000;
/// Resource ID of `string/app_name` in the minimal resource table.
pub const APP_NAME_RESOURCE_ID: u32 = 0x7f02_0000;
/// Resource ID of `mipmap/ic_launcher` in the Gradle-like resource table.
pub const GRADLE_ICON_RESOURCE_ID: u32 = 0x7f03_0000;
/// Resource ID of `string/app_name` in the Gradle-like resource table.
pub const GRADLE_APP_NAME_RESOURCE_ID: u32 = 0x7f04_0000;

const ANDROID_THEME_NO_TITLE_BAR_FULLSCREEN: u32 = 0x0103_0007;
const COMPILE_SDK_VERSION: i32 = 36;
const COMPILE_SDK_CODENAME: &str = "16";
const COMPILE_SDK_CODENAME_INT: i32 = 16;

// Line numbers from AGP's merged release manifest. aapt2 stores them in the
// binary XML node headers, so they participate in byte-for-byte reproducibility.
const LINE_MANIFEST: u32 = 2;
const LINE_USES_SDK: u32 = 8;
const LINE_USES_FEATURE_GLES: u32 = 12;
const LINE_USES_FEATURE_TOUCHSCREEN: u32 = 13;
const LINE_USES_FEATURE_BLUETOOTH: u32 = 16;
const LINE_USES_FEATURE_GAMEPAD: u32 = 19;
const LINE_USES_FEATURE_USB_HOST: u32 = 22;
const LINE_USES_FEATURE_TYPE_PC: u32 = 25;
const LINE_USES_PERMISSION: u32 = 41;
const LINE_APPLICATION: u32 = 43;
const LINE_ACTIVITY: u32 = 50;
const LINE_INTENT_FILTER_MAIN: u32 = 58;
const LINE_ACTION_MAIN: u32 = 59;
const LINE_CATEGORY_LAUNCHER: u32 = 61;
const LINE_INTENT_FILTER_USB: u32 = 64;
const LINE_ACTION_USB: u32 = 65;
const LINE_META_DATA: u32 = 75;

pub struct ManifestParams<'a> {
    pub package: &'a str,
    pub version_code: u32,
    pub version_name: &'a str,
    pub debug: bool,
    pub min_sdk: u32,
    pub target_sdk: u32,
    /// Emit the extra platform attributes and resource IDs used by a Gradle
    /// release build.
    pub gradle_like: bool,
}

pub fn build(params: &ManifestParams<'_>) -> Vec<u8> {
    let (icon_resource_id, app_name_resource_id) = if params.gradle_like {
        (GRADLE_ICON_RESOURCE_ID, GRADLE_APP_NAME_RESOURCE_ID)
    } else {
        (ICON_RESOURCE_ID, APP_NAME_RESOURCE_ID)
    };

    let mut application = Element::new("application")
        .line(LINE_APPLICATION)
        .android_attr("label", Value::Reference(app_name_resource_id))
        .android_attr("icon", Value::Reference(icon_resource_id))
        .android_attr("hasCode", Value::Bool(false))
        .android_attr("allowBackup", Value::Bool(true))
        .android_attr("hardwareAccelerated", Value::Bool(true))
        .android_attr("extractNativeLibs", Value::Bool(false));
    if params.debug {
        application = application.android_attr("debuggable", Value::Bool(true));
    }
    application = application.child(
        Element::new("activity")
            .line(LINE_ACTIVITY)
            .android_attr(
                "theme",
                Value::Reference(ANDROID_THEME_NO_TITLE_BAR_FULLSCREEN),
            )
            .android_attr(
                "name",
                Value::String("android.app.NativeActivity".to_owned()),
            )
            .android_attr("exported", Value::Bool(true))
            .android_attr("taskAffinity", Value::String(String::new()))
            .android_attr("launchMode", Value::Int(4)) // singleInstancePerTask
            .android_attr("configChanges", Value::Hex(0x0000_2ff4))
            .android_attr("alwaysRetainTaskState", Value::Bool(true))
            .child(
                Element::new("intent-filter")
                    .line(LINE_INTENT_FILTER_MAIN)
                    .child(Element::new("action").line(LINE_ACTION_MAIN).android_attr(
                        "name",
                        Value::String("android.intent.action.MAIN".to_owned()),
                    ))
                    .child(
                        Element::new("category")
                            .line(LINE_CATEGORY_LAUNCHER)
                            .android_attr(
                                "name",
                                Value::String("android.intent.category.LAUNCHER".to_owned()),
                            ),
                    ),
            )
            .child(
                Element::new("intent-filter")
                    .line(LINE_INTENT_FILTER_USB)
                    .child(Element::new("action").line(LINE_ACTION_USB).android_attr(
                        "name",
                        Value::String("android.hardware.usb.action.USB_DEVICE_ATTACHED".to_owned()),
                    )),
            )
            .child(
                Element::new("meta-data")
                    .line(LINE_META_DATA)
                    .android_attr("name", Value::String("android.app.lib_name".to_owned()))
                    .android_attr("value", Value::String("webrogue".to_owned())),
            ),
    );

    let mut root = Element::new("manifest").line(LINE_MANIFEST);
    if params.gradle_like {
        root = root
            .android_attr("versionCode", Value::Int(params.version_code as i32))
            .android_attr("versionName", Value::String(params.version_name.to_owned()))
            .android_attr("installLocation", Value::Int(0))
            .android_attr("compileSdkVersion", Value::Int(COMPILE_SDK_VERSION))
            .android_attr(
                "compileSdkVersionCodename",
                Value::String(COMPILE_SDK_CODENAME.to_owned()),
            )
            .attr("package", Value::String(params.package.to_owned()))
            .attr("platformBuildVersionCode", Value::Int(COMPILE_SDK_VERSION))
            .attr(
                "platformBuildVersionName",
                Value::Int(COMPILE_SDK_CODENAME_INT),
            );
    } else {
        root = root
            .attr("package", Value::String(params.package.to_owned()))
            .android_attr("versionCode", Value::Int(params.version_code as i32))
            .android_attr("versionName", Value::String(params.version_name.to_owned()))
            .android_attr("installLocation", Value::Int(0));
    }
    root = root
        .child(
            Element::new("uses-sdk")
                .line(LINE_USES_SDK)
                .android_attr("minSdkVersion", Value::Int(params.min_sdk as i32))
                .android_attr("targetSdkVersion", Value::Int(params.target_sdk as i32)),
        )
        .child(
            Element::new("uses-feature")
                .line(LINE_USES_FEATURE_GLES)
                .android_attr("glEsVersion", Value::Hex(0x0002_0000)),
        )
        .child(uses_feature(
            "android.hardware.touchscreen",
            LINE_USES_FEATURE_TOUCHSCREEN,
        ))
        .child(uses_feature(
            "android.hardware.bluetooth",
            LINE_USES_FEATURE_BLUETOOTH,
        ))
        .child(uses_feature(
            "android.hardware.gamepad",
            LINE_USES_FEATURE_GAMEPAD,
        ))
        .child(uses_feature(
            "android.hardware.usb.host",
            LINE_USES_FEATURE_USB_HOST,
        ))
        .child(uses_feature(
            "android.hardware.type.pc",
            LINE_USES_FEATURE_TYPE_PC,
        ))
        .child(
            Element::new("uses-permission")
                .line(LINE_USES_PERMISSION)
                .android_attr(
                    "name",
                    Value::String("android.permission.VIBRATE".to_owned()),
                ),
        )
        .child(application);

    let namespaces = [("android", ANDROID_NS)];
    if params.gradle_like {
        crate::axml::write_with_encoding(&root, &namespaces, Encoding::Utf16)
    } else {
        crate::axml::write(&root, &namespaces)
    }
}

fn uses_feature(name: &str, line: u32) -> Element {
    Element::new("uses-feature")
        .line(line)
        .android_attr("name", Value::String(name.to_owned()))
        .android_attr("required", Value::Bool(false))
}
