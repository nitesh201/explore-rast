//! Turns window events into scene input: movement keys, Esc, orbit drags and zoom in
//! Edit mode, and mouse look (with pointer capture) in Walk mode.
use std::cell::Cell;

use wasm_bindgen::JsCast;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window},
};

use crate::scene::Scene;

thread_local! {
    /// Mouse movement (CSS pixels) accumulated while the pointer is locked.
    static MOUSE_DELTA: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
}

fn pointer_locked() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.pointer_lock_element())
        .is_some()
}

/// Reads `movementX/Y` directly: under pointer lock the cursor position is frozen, and
/// winit's position-derived deltas are zero on some engines (Firefox).
pub fn install_mouse_look_listener(document: &web_sys::Document) {
    let listener = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::MouseEvent)>::new(
        |event: web_sys::MouseEvent| {
            if pointer_locked() {
                let (x, y) = MOUSE_DELTA.get();
                MOUSE_DELTA.set((x + event.movement_x() as f64, y + event.movement_y() as f64));
            }
        },
    );
    if document
        .add_event_listener_with_callback("mousemove", listener.as_ref().unchecked_ref())
        .is_ok()
    {
        // Lives for the page's lifetime, like the app itself.
        listener.forget();
    }
}

/// Captures the mouse for first-person look. Browsers only allow this in response to
/// a user gesture such as a click.
pub fn capture_pointer(window: &Window) {
    let _ = window.set_cursor_grab(CursorGrabMode::Locked);
}

/// Whether the debug UI claimed this event (or wants that input device right now).
pub struct UiCapture {
    pub pointer: bool,
    pub keyboard: bool,
}

#[derive(Default)]
pub struct Input {
    cursor: Option<PhysicalPosition<f64>>,
    dragging: bool,
}

impl Input {
    /// Once per frame: Walk mode turns with the mouse while the pointer is captured;
    /// leaving Walk mode (Edit button or Esc) releases the capture.
    pub fn frame(&mut self, window: &Window, scene: &mut Scene) {
        let (dx, dy) = MOUSE_DELTA.replace((0.0, 0.0));
        if pointer_locked() {
            if scene.playing {
                scene.look([dx as f32, dy as f32]);
            } else {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
            }
        }
    }

    pub fn handle(
        &mut self,
        event: &WindowEvent,
        window: &Window,
        scene: &mut Scene,
        ui: UiCapture,
    ) {
        let scale = window.scale_factor();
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
                        scene.keys[index] = event.state == ElementState::Pressed && !ui.keyboard;
                    }
                    if code == KeyCode::Escape && event.state == ElementState::Pressed {
                        scene.playing = false;
                        scene.keys = [false; 4];
                        self.dragging = false;
                    }
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let on_scene = *state == ElementState::Pressed && !ui.pointer;
                if scene.playing {
                    // Capture the mouse so the first-person view tracks it; Esc releases it.
                    if on_scene && !pointer_locked() {
                        capture_pointer(window);
                    }
                    self.dragging = false;
                } else {
                    self.dragging = on_scene;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // Edit mode orbits while dragging. Walk mode follows plain cursor movement
                // whenever the mouse is not captured (captured movement arrives per frame).
                let looking = if scene.playing {
                    !pointer_locked()
                } else {
                    self.dragging
                };
                if looking
                    && !ui.pointer
                    && let Some(previous) = self.cursor
                {
                    scene.look([
                        ((position.x - previous.x) / scale) as f32,
                        ((position.y - previous.y) / scale) as f32,
                    ]);
                }
                self.cursor = Some(*position);
            }
            WindowEvent::MouseWheel { delta, .. } if !ui.pointer => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / scale / 60.0) as f32,
                };
                if !scene.playing {
                    scene.camera.zoom(amount);
                }
            }
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.dragging = false;
                self.cursor = None;
                scene.keys = [false; 4];
            }
            _ => {}
        }
    }
}
