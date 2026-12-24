#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("webrogue_launcher_logger"),
    );

    use winit_android::EventLoopBuilderExtAndroid as _;

    let mut event_loop_builder = winit::event_loop::EventLoopBuilder::default();
    event_loop_builder.with_android_app(app.clone());

    let event_loop = event_loop_builder.build().unwrap();

    let mut gfx_builder = webrogue_gfx_winit::SimpleWinitBuilder::with_event_loop(event_loop);
    #[cfg(feature = "launcher")]
    let app_1 = app.clone();
    gfx_builder = gfx_builder.with_on_surface_teardown_timeout(Box::new(move || unsafe {
        #[cfg(feature = "launcher")]
        finish_and_remove_current_task(&app_1);
        ndk_sys::quick_exit(42);
    }));

    #[cfg(feature = "runner")]
    {
        let graphics_requirements = webrogue_common::GraphicsRequirements {
            gfx: true,
            webgpu: cfg!(feature = "webgpu"),
            vulkan: cfg!(feature = "vulkan"),
            software_rendering: true,
        };
        use std::{ffi::CString, str::FromStr as _};
        let asset: ndk::asset::OpenedFileDescriptor = app
            .asset_manager()
            .open(&CString::from_str("aot.swrapp").unwrap())
            .unwrap()
            .open_file_descriptor()
            .unwrap();

        let vfs =
            webrogue_vfs::VFS::build_from_wrapp_blob(Box::new(webrogue_common::RangeReader::new(
                std::fs::File::from(asset.fd),
                asset.offset as u64,
                asset.size as u64,
            )))
            .unwrap();
        let config = vfs.config().clone();

        let data_dir = app.internal_data_path().unwrap();

        let vulkan_rendering_requirement = if cfg!(feature = "vulkan") {
            config.vulkan_rendering_requirement().to_bool_option()
        } else {
            Some(false)
        };

        let result = gfx_builder.run(
            move |gfx_system| {
                webrogue_wasmtime::block_on_default_executor(
                    webrogue_wasmtime::Runtime::new(vfs, &data_dir, graphics_requirements)
                        .use_gfx(gfx_system)
                        .aot()
                        .run(),
                )
                .unwrap();
            },
            vulkan_rendering_requirement,
        );
        match result {
            Ok(_) => {}
            Err(err) => panic!("Error running runtime: {:#}", err),
        }

        unsafe {
            ndk_sys::quick_exit(0);
        }
    };

    #[cfg(feature = "launcher")]
    {
        use jni::objects::JString;
        use std::str::FromStr as _;

        let activity = app.activity_as_ptr() as jni::sys::jobject;

        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) };
        let mut scope = jni::ScopeToken::default();
        let mut env = unsafe {
            vm.attach_current_thread_guard(|| jni::vm::AttachConfig::new(), &mut scope)
                .unwrap()
        };

        let activity = unsafe { jni::objects::JObject::from_raw(env.borrow_env_mut(), activity) };

        let intent = env
            .borrow_env_mut()
            .call_method(
                &activity,
                jni::jni_str!("getIntent"),
                jni::jni_sig!(() -> android.content.Intent),
                &[],
            )
            .unwrap()
            .l()
            .unwrap();

        let extra = env
            .borrow_env_mut()
            .call_method(
                intent,
                jni::jni_str!("getExtras"),
                jni::jni_sig!(() -> android.os.Bundle),
                &[],
            )
            .unwrap()
            .l()
            .unwrap();

        let key = env.borrow_env_mut().new_string("data").unwrap();
        let default_value = env.borrow_env_mut().new_string("default_value").unwrap();
        let data_object = env
            .borrow_env_mut()
            .call_method(
                extra,
                jni::jni_str!("getString"),
                jni::jni_sig!((key: JString, default_value: JString) -> JString),
                &[(&key).into(), (&default_value).into()],
            )
            .unwrap()
            .l()
            .unwrap();

        let data = JString::cast_local(env.borrow_env_mut(), data_object).unwrap();

        // Keep in sync with android/runtime/launcher/src/lib.rs
        #[derive(serde::Serialize, serde::Deserialize)]
        struct LaunchIntentData {
            pub storage_path: String,
            pub sdp_offer: String,
        }

        let launch_intent_data: LaunchIntentData =
            serde_json::from_str(&data.try_to_string(env.borrow_env_mut()).unwrap()).unwrap();

        let vm = env.borrow_env_mut().get_java_vm().unwrap();
        let activity = env.borrow_env_mut().new_global_ref(activity).unwrap();

        gfx_builder
            .run(
                move |gfx_system| {
                    webrogue_wasmtime::block_on_default_executor(async {
                        webrogue_hub_debuggee::HubDebuggee::new(
                            std::path::PathBuf::from_str(&launch_intent_data.storage_path).unwrap(),
                            gfx_system,
                        )
                        .launch(
                            launch_intent_data.sdp_offer,
                            Box::new(|sdp_answer| {
                                on_sdp_answer(sdp_answer, vm, activity);
                            }),
                        )
                        .await
                        .unwrap();
                    });
                },
                Some(cfg!(feature = "vulkan")),
            )
            .unwrap();

        finish_and_remove_current_task(&app);

        unsafe {
            ndk_sys::quick_exit(0);
        }
    };
}

#[cfg(all(target_os = "android", feature = "launcher"))]
fn finish_and_remove_current_task(app: &android_activity::AndroidApp) {
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) };
    let mut scope = jni::ScopeToken::default();
    let mut env = unsafe {
        vm.attach_current_thread_guard(|| jni::vm::AttachConfig::new(), &mut scope)
            .unwrap()
    };
    let activity = unsafe {
        jni::objects::JObject::from_raw(
            env.borrow_env_mut(),
            app.activity_as_ptr() as jni::sys::jobject,
        )
    };

    env.borrow_env_mut()
        .call_method(
            &activity,
            jni::jni_str!("finishAndRemoveTask"),
            jni::jni_sig!(()),
            &[],
        )
        .unwrap();
}

#[cfg(all(target_os = "android", feature = "launcher"))]
fn on_sdp_answer(
    sdp_answer: String,
    vm: jni::JavaVM,
    activity: jni::objects::Global<jni::objects::JObject<'_>>,
) {
    let mut scope = jni::ScopeToken::default();
    let mut env = unsafe {
        vm.attach_current_thread_guard(|| jni::vm::AttachConfig::new(), &mut scope)
            .unwrap()
    };
    let intent_class = env
        .borrow_env_mut()
        .find_class(jni::jni_str!("android/content/Intent"))
        .unwrap();
    let class_name = env
        .borrow_env_mut()
        .new_string("dev.webrogue.launcher.DEBUG_EVENT")
        .unwrap();
    let intent = env
        .borrow_env_mut()
        .new_object(
            &intent_class,
            jni::jni_sig!((className: JString)),
            &[(&class_name).into()],
        )
        .unwrap();

    let key = env.borrow_env_mut().new_string("data").unwrap();
    let value = env.borrow_env_mut().new_string(sdp_answer).unwrap();
    env.borrow_env_mut()
        .call_method(
            &intent,
            jni::jni_str!("putExtra"),
            jni::jni_sig!((key: JString, value: JString) -> android.content.Intent),
            &[(&key).into(), (&value).into()],
        )
        .unwrap();
    let package_name = env
        .borrow_env_mut()
        .new_string("dev.webrogue.launcher")
        .unwrap();
    // env.borrow_env_mut().call_method(
    //     &intent,
    //     "setPackage",
    //     "(Ljava/lang/String;)Landroid/content/Intent;",
    //     &[(&package_name).into()],
    // )
    // .unwrap();
    let component_class = env
        .borrow_env_mut()
        .new_string("dev.webrogue.launcher.DebugEventBroadcastReceiver")
        .unwrap();
    let component_name = env
        .borrow_env_mut()
        .new_object(
            jni::jni_str!("android/content/ComponentName"),
            jni::jni_sig!((packageName: JString, componentClass: JString)),
            &[(&package_name).into(), (&component_class).into()],
        )
        .unwrap();
    env.borrow_env_mut()
        .call_method(
            &intent,
            jni::jni_str!("setComponent"),
            jni::jni_sig!((componentName: android.content.ComponentName) -> android.content.Intent),
            &[(&component_name).into()],
        )
        .unwrap();
    env.borrow_env_mut()
        .call_method(
            &activity,
            jni::jni_str!("sendBroadcast"),
            jni::jni_sig!((intent: android.content.Intent)),
            &[(&intent).into()],
        )
        .unwrap();
}
