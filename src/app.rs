//! Browser lifecycle and input. GPU work stays in `renderer`.
use std::{cell::Cell, sync::Arc};

use wasm_bindgen::JsCast;
use web_time::Instant;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{KeyCode, PhysicalKey},
    platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys},
    window::{Window, WindowId},
};

use crate::{renderer::Renderer, scene::Scene, ui::DebugUi};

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
    FAILED.set(true);
    web_sys::console::error_1(&message.into());
    status(&format!(
        "{message}\nSee the browser console for details. Reload to retry."
    ));
}

enum UserEvent {
    GpuReady(Result<Renderer, String>),
}

struct Running {
    renderer: Renderer,
    ui: DebugUi,
    scene: Scene,
    last_frame: Instant,
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    running: Option<Running>,
    cursor: Option<PhysicalPosition<f64>>,
    dragging: bool,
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
        cursor: None,
        dragging: false,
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
            let canvas = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("viewport"))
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
                let ui = DebugUi::new(window, &renderer.device, renderer.view_format);
                self.running = Some(Running {
                    renderer,
                    ui,
                    scene: Scene::default(),
                    last_frame: Instant::now(),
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
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let index = match code {
                        KeyCode::KeyW | KeyCode::ArrowUp => Some(0),
                        KeyCode::KeyS | KeyCode::ArrowDown => Some(1),
                        KeyCode::KeyA | KeyCode::ArrowLeft => Some(2),
                        KeyCode::KeyD | KeyCode::ArrowRight => Some(3),
                        _ => None,
                    };
                    if let Some(index) = index {
                        running.scene.keys[index] = event.state == ElementState::Pressed
                            && !consumed
                            && !running.ui.context.egui_wants_keyboard_input();
                    }
                    if code == KeyCode::Escape && event.state == ElementState::Pressed {
                        running.scene.playing = false;
                        running.scene.keys = [false; 4];
                        self.dragging = false;
                    }
                }
            }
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
                let now = Instant::now();
                let dt = (now - running.last_frame).as_secs_f32();
                running.last_frame = now;
                if let Err(error) =
                    running
                        .renderer
                        .frame(window, &mut running.scene, &mut running.ui, dt)
                {
                    fail(&error);
                }
                if !FAILED.get() {
                    window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                self.dragging = state == ElementState::Pressed
                    && !consumed
                    && !running.ui.context.egui_wants_pointer_input();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.dragging
                    && !consumed
                    && !running.ui.context.egui_wants_pointer_input()
                    && let Some(previous) = self.cursor
                {
                    let scale = window.scale_factor();
                    running.scene.look([
                        ((position.x - previous.x) / scale) as f32,
                        ((position.y - previous.y) / scale) as f32,
                    ]);
                }
                self.cursor = Some(position);
            }
            WindowEvent::MouseWheel { delta, .. }
                if !consumed && !running.ui.context.egui_wants_pointer_input() =>
            {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / window.scale_factor() / 60.0) as f32,
                };
                if !running.scene.playing {
                    running.scene.camera.zoom(amount);
                }
            }
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.dragging = false;
                self.cursor = None;
                running.scene.keys = [false; 4];
            }
            _ => {}
        }
    }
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
