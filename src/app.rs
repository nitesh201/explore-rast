//! Browser lifecycle and event routing. Input handling is in `input`, GPU work in
//! `render`.
use std::{cell::Cell, sync::Arc};

use wasm_bindgen::JsCast;
use web_time::Instant;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys},
    window::{Window, WindowId},
};

use crate::{
    config::{self, Mode, StartOptions},
    input::{self, Input, UiCapture},
    render::Renderer,
    scene::Scene,
    settings::Settings,
    ui::DebugUi,
};

thread_local! { static FAILED: Cell<bool> = const { Cell::new(false) }; }

fn status(message: &str) {
    if let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("status"))
    {
        element.set_text_content(Some(message));
    }
}

pub fn fail(message: &str) {
    // Later GPU errors are usually knock-on effects ("invalid due to a previous error"),
    // so the status keeps the first one; the console still logs them all.
    let first = !FAILED.replace(true);
    web_sys::console::error_1(&message.into());
    if first {
        status(&format!(
            "{message}\nSee the browser console for details. Reload to retry."
        ));
    }
}

enum UserEvent {
    GpuReady(Result<Renderer, String>),
}

struct Running {
    renderer: Renderer,
    ui: DebugUi,
    scene: Scene,
    settings: Settings,
    last_frame: Instant,
    frames: u32,
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    running: Option<Running>,
    input: Input,
}

pub fn run() -> Result<(), String> {
    let browser = web_sys::window().ok_or("No browser window")?;
    if !browser.is_secure_context() {
        return Err(
            "WebGPU needs a secure context. Open http://localhost:8080 through the SSH tunnel."
                .into(),
        );
    }
    if !js_has_webgpu(&browser) {
        return Err(
            "WebGPU is unavailable. Check Chrome's hardware acceleration and chrome://gpu.".into(),
        );
    }
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let proxy = event_loop.create_proxy();
    event_loop.spawn_app(App {
        proxy,
        window: None,
        running: None,
        input: Input::default(),
    });
    Ok(())
}

fn js_has_webgpu(browser: &web_sys::Window) -> bool {
    // The generated Navigator::gpu binding is unstable; feature detection avoids it.
    js_sys_gpu_available(browser.navigator().as_ref())
}

#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function js_sys_gpu_available(navigator) { return !!navigator.gpu; }"
)]
extern "C" {
    fn js_sys_gpu_available(navigator: &wasm_bindgen::JsValue) -> bool;
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let result = (|| {
            let document = web_sys::window()
                .and_then(|w| w.document())
                .ok_or("Missing document")?;
            input::install_mouse_look_listener(&document);
            let canvas = document
                .get_element_by_id("viewport")
                .ok_or("Missing viewport canvas")?
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .map_err(|_| "Viewport is not a canvas")?;
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_canvas(Some(canvas))
                        .with_prevent_default(true),
                )
                .map(Arc::new)
                .map_err(|e| e.to_string())
        })();
        match result {
            Ok(window) => {
                fit_canvas(&window, 8192);
                self.window = Some(window.clone());
                let proxy = self.proxy.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let result = Renderer::new(window).await;
                    let _ = proxy.send_event(UserEvent::GpuReady(result));
                });
            }
            Err(error) => fail(&error),
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        if FAILED.get() {
            return;
        }
        match event {
            UserEvent::GpuReady(Ok(renderer)) => {
                let window = self
                    .window
                    .as_ref()
                    .expect("window created before GPU initialization");
                let (scene, settings) = configured_start();
                let ui = DebugUi::new(
                    window,
                    renderer.device.limits().max_texture_dimension_2d as usize,
                    &scene.world,
                );
                self.running = Some(Running {
                    renderer,
                    ui,
                    scene,
                    settings,
                    last_frame: Instant::now(),
                    frames: 0,
                });
                if !FAILED.get() {
                    status("");
                    window.request_redraw();
                }
            }
            UserEvent::GpuReady(Err(error)) => fail(&error),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if FAILED.get() {
            return;
        }
        let Some(window) = &self.window else {
            return;
        };
        let Some(running) = &mut self.running else {
            return;
        };
        let consumed = running.ui.input.on_window_event(window, &event).consumed;
        match event {
            WindowEvent::Resized(size) => running.renderer.resize(size),
            WindowEvent::RedrawRequested => {
                fit_canvas(
                    window,
                    running.renderer.device.limits().max_texture_dimension_2d,
                );
                // Resizes may have happened during asynchronous GPU initialization.
                if window.inner_size()
                    != PhysicalSize::new(
                        running.renderer.config.width,
                        running.renderer.config.height,
                    )
                {
                    running.renderer.resize(window.inner_size());
                }
                self.input.frame(window, &mut running.scene);
                let now = Instant::now();
                let dt = (now - running.last_frame).as_secs_f32();
                running.last_frame = now;
                // Frame order: UI (may edit the scene) → simulation → GPU.
                let output = running.ui.prepare(
                    window,
                    &mut running.scene,
                    &mut running.settings,
                    dt,
                    [
                        running.renderer.config.width,
                        running.renderer.config.height,
                    ],
                    &running.renderer.adapter_label,
                );
                if running.ui.context.egui_wants_keyboard_input() {
                    running.scene.keys = [false; 4];
                }
                // Limit movement jumps when returning from a background tab.
                running.scene.update(dt.min(0.1));
                let ui_frame = running.ui.finish(window, output);
                if let Err(error) =
                    running
                        .renderer
                        .render(window, &running.scene, &running.settings, ui_frame)
                {
                    fail(&error);
                }
                running.frames = running.frames.saturating_add(1);
                publish_frame_count(running.frames);
                if !FAILED.get() {
                    window.request_redraw();
                }
            }
            _ => self.input.handle(
                &event,
                window,
                &mut running.scene,
                UiCapture {
                    pointer: consumed || running.ui.context.egui_wants_pointer_input(),
                    keyboard: consumed || running.ui.context.egui_wants_keyboard_input(),
                },
            ),
        }
    }
}

/// Exposes the first frames on `<html data-frames>` so automated checks
/// (scripts/smoke.mjs) know rendering has started and settled.
fn publish_frame_count(frames: u32) {
    if frames <= 120
        && let Some(root) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute("data-frames", &frames.to_string());
    }
}

/// Scene and settings as requested by the page URL (see `config`).
fn configured_start() -> (Scene, Settings) {
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    let mut settings = Settings::default();
    let mut start = StartOptions::default();
    for warning in config::apply_query(&query, &mut settings, &mut start) {
        web_sys::console::warn_1(&warning.into());
    }
    let mut scene = Scene::new(start.seed, start.props);
    if let Some(prop_seed) = start.prop_seed {
        scene.world.scatter_props(prop_seed, start.props);
    }
    scene.set_stage(start.stage);
    if start.mode == Mode::Walk && !scene.can_walk() {
        web_sys::console::warn_1(&"ignored `mode=walk`: only the dungeon can be walked".into());
    } else if start.mode == Mode::Walk {
        scene.respawn();
        scene.playing = true;
    }
    (scene, settings)
}

fn fit_canvas(window: &Window, max_dimension: u32) {
    let browser = web_sys::window().expect("browser window");
    let scale = window.scale_factor();
    let width = browser
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    let height = browser
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    // Preserve device pixels for Retina displays while respecting device texture limits.
    let size = PhysicalSize::new(
        (width * scale).round().clamp(0.0, max_dimension as f64) as u32,
        (height * scale).round().clamp(0.0, max_dimension as f64) as u32,
    );
    if window.inner_size() != size {
        let _ = window.request_inner_size(size);
    }
}
