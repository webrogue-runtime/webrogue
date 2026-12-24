use crate::{LauncherConfig, WinitMailbox};
use dpi::{PhysicalPosition, PhysicalSize};
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use webrogue_gfx_winit::{ProxiedWinitBuilder, WindowRegistry, WinitProxy};
use webrogue_hub_debuggee::HubDebuggee;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Window, WindowAttributes, WindowId},
};
use wry::Rect;

use crate::build_webview;

struct LauncherConfigImpl {
    storage_path: PathBuf,
    hub_debuggee: HubDebuggee,
    event_loop_proxy: EventLoopProxy,
    launch_finish_indicator: Arc<Mutex<Option<()>>>,
}

impl LauncherConfigImpl {
    fn new(
        gfx_system: webrogue_gfx::System,
        storage_path: PathBuf,
        event_loop_proxy: EventLoopProxy,
        launch_finish_indicator: Arc<Mutex<Option<()>>>,
    ) -> Self {
        Self {
            storage_path: storage_path.clone(),
            hub_debuggee: HubDebuggee::new(storage_path, gfx_system),
            event_loop_proxy,
            launch_finish_indicator,
        }
    }
}

struct DropCallback<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for DropCallback<F> {
    fn drop(&mut self) {
        (self.0.take().unwrap())();
    }
}

#[async_trait::async_trait]
impl LauncherConfig for LauncherConfigImpl {
    fn storage_path(&self) -> PathBuf {
        self.storage_path.clone()
    }

    async fn launch(
        &self,
        sdp_offer: String,
        on_sdp_answer: Box<dyn FnOnce(String) + Send>,
    ) -> anyhow::Result<()> {
        let drop_callback = DropCallback(Some(move || {
            let old_indicator = self.launch_finish_indicator.lock().unwrap().replace(());
            debug_assert!(
                old_indicator.is_none(),
                "Trying to set launch_finish_indicator, but it's already set"
            );
            self.event_loop_proxy.wake_up();
        }));
        let result = self.hub_debuggee.launch(sdp_offer, on_sdp_answer).await;
        drop(drop_callback);
        result
    }
}

pub struct App {
    window: Option<Box<dyn Window>>,
    webview: Option<wry::WebView>,
    mailbox: Option<WinitMailbox>,
    as_child: bool,
    storage_path: PathBuf,
    #[cfg(target_os = "linux")]
    should_quit: Arc<AtomicBool>,
    proxies: Arc<Mutex<Vec<WinitProxy>>>,
    window_registry: WindowRegistry,
    launch_finish_indicator: Arc<Mutex<Option<()>>>,
    #[cfg(target_os = "linux")]
    is_gtk_initialized: bool,
}

impl App {
    pub fn new(as_child: bool, storage_path: PathBuf) -> Self {
        Self {
            window: None,
            webview: None,
            mailbox: None,
            as_child,
            storage_path,
            #[cfg(target_os = "linux")]
            should_quit: Arc::new(AtomicBool::new(false)),
            proxies: Arc::new(Mutex::new(Vec::new())),
            window_registry: WindowRegistry::new(),
            launch_finish_indicator: Arc::new(Mutex::new(None)),
            #[cfg(target_os = "linux")]
            is_gtk_initialized: false,
        }
    }

    #[cfg(target_os = "linux")]
    fn initialize_gtk_if_needed(&mut self) {
        if self.is_gtk_initialized {
            return;
        }

        unsafe { std::env::set_var("GDK_BACKEND", "x11") };
        unsafe { std::env::set_var("NO_AT_BRIDGE", "1") };
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") }; // Prevents a segfault somehow

        gtk::init().unwrap();
        self.is_gtk_initialized = true;
    }
}

impl ApplicationHandler for App {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        #[cfg(target_os = "linux")]
        self.initialize_gtk_if_needed();

        let event_loop_proxy = event_loop.create_proxy();

        let (builder, proxy) = ProxiedWinitBuilder::new(event_loop_proxy.clone());
        self.proxies.lock().unwrap().push(proxy);
        let gfx_system = builder.to_system(None).unwrap();
        if let Some(proxy) = self.proxies.lock().unwrap().last() {
            proxy.can_create_surfaces(event_loop, &mut self.window_registry);
        }

        let window = event_loop
            .create_window(WindowAttributes::default().with_title("Webrogue"))
            .unwrap();
        let (webview, mailbox) = build_webview(
            &window,
            self.as_child,
            Arc::new(LauncherConfigImpl::new(
                gfx_system,
                self.storage_path.clone(),
                event_loop.create_proxy(),
                self.launch_finish_indicator.clone(),
            )),
            |internal| WinitMailbox::new(event_loop_proxy, internal),
        )
        .unwrap();
        self.window = Some(window);
        self.webview = Some(webview);
        self.mailbox = Some(mailbox);

        self.resize_webview(self.window.as_ref().unwrap().surface_size());

        #[cfg(target_os = "linux")]
        {
            let proxy = event_loop.create_proxy();
            let should_quit = self.should_quit.clone();

            std::thread::Builder::new()
                .name("gtk-ticker".to_string())
                .spawn(move || {
                    use std::time::Duration;

                    while !should_quit.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                        proxy.wake_up();
                    }
                })
                .unwrap();
        }
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        for proxy in self.proxies.lock().unwrap().iter() {
            proxy.destroy_surfaces(event_loop, &mut self.window_registry);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        #[cfg(target_os = "linux")]
        self.initialize_gtk_if_needed();
        for proxy in self.proxies.lock().unwrap().iter() {
            proxy.window_event(&mut self.window_registry, window_id, event.clone());
        }
        if Some(window_id) == self.window.as_ref().map(|window| window.id()) {
            match event {
                // WindowEvent::ActivationTokenDone { serial, token } => todo!(),
                WindowEvent::SurfaceResized(physical_size) => {
                    self.resize_webview(physical_size);
                }
                // WindowEvent::Moved(physical_position) => todo!(),
                WindowEvent::CloseRequested => {
                    #[cfg(target_os = "linux")]
                    self.should_quit.store(true, Ordering::Relaxed);
                    event_loop.exit();
                }
                WindowEvent::Destroyed => {}
                // WindowEvent::DragEntered { paths, position } => todo!(),
                // WindowEvent::DragMoved { position } => todo!(),
                // WindowEvent::DragDropped { paths, position } => todo!(),
                // WindowEvent::DragLeft { position } => todo!(),
                // WindowEvent::Focused(_) => todo!(),
                // WindowEvent::KeyboardInput { device_id, event, is_synthetic } => todo!(),
                // WindowEvent::ModifiersChanged(modifiers) => todo!(),
                // WindowEvent::Ime(ime) => todo!(),
                // WindowEvent::PointerMoved { device_id, position, primary, source } => todo!(),
                // WindowEvent::PointerEntered { device_id, position, primary, kind } => todo!(),
                // WindowEvent::PointerLeft { device_id, position, primary, kind } => todo!(),
                // WindowEvent::MouseWheel { device_id, delta, phase } => todo!(),
                // WindowEvent::PointerButton { device_id, state, position, primary, button } => todo!(),
                // WindowEvent::PinchGesture { device_id, delta, phase } => todo!(),
                // WindowEvent::PanGesture { device_id, delta, phase } => todo!(),
                // WindowEvent::DoubleTapGesture { device_id } => todo!(),
                // WindowEvent::RotationGesture { device_id, delta, phase } => todo!(),
                // WindowEvent::TouchpadPressure { device_id, pressure, stage } => todo!(),
                // WindowEvent::ScaleFactorChanged { scale_factor, surface_size_writer } => todo!(),
                // WindowEvent::ThemeChanged(theme) => todo!(),
                // WindowEvent::Occluded(_) => todo!(),
                // WindowEvent::RedrawRequested => todo!(),
                _ => {}
            }
        }

        // todo!()
        #[cfg(target_os = "linux")]
        gtk::main_iteration_do(false);
    }

    fn device_event(
        &mut self,
        _event_loop: &dyn ActiveEventLoop,
        _device_id: Option<winit::event::DeviceId>,
        event: winit::event::DeviceEvent,
    ) {
        #[cfg(target_os = "linux")]
        self.initialize_gtk_if_needed();
        for proxy in self.proxies.lock().unwrap().iter() {
            proxy.device_event(&mut self.window_registry, event);
        }
        #[cfg(target_os = "linux")]
        gtk::main_iteration_do(false);
    }

    fn about_to_wait(&mut self, _event_loop: &dyn ActiveEventLoop) {
        #[cfg(target_os = "linux")]
        self.initialize_gtk_if_needed();
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        #[cfg(target_os = "linux")]
        self.initialize_gtk_if_needed();
        #[cfg(target_os = "linux")]
        gtk::main_iteration_do(false);

        for proxy in self.proxies.lock().unwrap().iter() {
            proxy.proxy_wake_up(event_loop, &mut self.window_registry);
        }
        if let Some(mailbox) = self.mailbox.as_ref()
            && let Some(webview) = self.webview.as_ref()
        {
            mailbox.proxy_wake_up(webview);
        }
        if self
            .launch_finish_indicator
            .lock()
            .unwrap()
            .take()
            .is_some()
        {
            self.window_registry.clean();
        }
    }
}

impl App {
    fn resize_webview(&mut self, physical_size: winit::dpi::PhysicalSize<u32>) {
        if !self.as_child {
            return;
        }
        self.webview
            .as_ref()
            .unwrap()
            .set_bounds(Rect {
                position: dpi::Position::Physical(PhysicalPosition::new(0, 0)),
                size: dpi::Size::Physical(PhysicalSize::new(
                    physical_size.width,
                    physical_size.height,
                )),
            })
            .unwrap();
    }
}
