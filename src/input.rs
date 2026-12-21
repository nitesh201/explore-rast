//! Turns window events into scene input: movement keys, Esc, orbit/look drags, zoom.
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

use crate::scene::Scene;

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
    pub fn handle(&mut self, event: &WindowEvent, scale: f64, scene: &mut Scene, ui: UiCapture) {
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
                self.dragging = *state == ElementState::Pressed && !ui.pointer;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.dragging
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
