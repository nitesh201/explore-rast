//! The debug window: egui plumbing plus the editor and settings panels.
mod editor;
mod panels;

use winit::window::Window;

use crate::{scene::Scene, settings::Settings};
use editor::Editor;

/// One frame of UI, ready for the renderer to upload and draw.
pub struct UiFrame {
    pub paint_jobs: Vec<egui::ClippedPrimitive>,
    pub textures_delta: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

pub struct DebugUi {
    pub context: egui::Context,
    pub input: egui_winit::State,
    frame_seconds: f32,
    editor: Editor,
}

impl DebugUi {
    pub fn new(window: &Window, max_texture_side: usize) -> Self {
        let context = egui::Context::default();
        let input = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(max_texture_side),
        );
        Self {
            context,
            input,
            frame_seconds: 1.0 / 60.0,
            editor: Editor::default(),
        }
    }

    pub fn prepare(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        settings: &mut Settings,
        dt: f32,
        resolution: [u32; 2],
        adapter: &str,
    ) -> egui::FullOutput {
        self.frame_seconds += (dt - self.frame_seconds) * 0.05;
        let input = self.input.take_egui_input(window);
        self.context.run_ui(input, |root| {
            egui::Window::new("Dungeon workshop")
                .default_pos([12.0, 12.0])
                .default_width(330.0)
                .default_height(620.0)
                .resizable(false)
                .vscroll(true)
                .show(root.ctx(), |ui| {
                    self.editor.show(ui, scene);
                    ui.collapsing("Lighting", |ui| {
                        panels::lighting(ui, &mut settings.lighting)
                    });
                    ui.collapsing("Colors", |ui| panels::look(ui, &mut settings.look));
                    ui.collapsing("Diagnostics", |ui| {
                        panels::diagnostics(ui, self.frame_seconds, resolution, adapter);
                    });
                });
        })
    }

    /// Applies cursor and other platform requests, then tessellates for drawing.
    pub fn finish(&mut self, window: &Window, output: egui::FullOutput) -> UiFrame {
        self.input
            .handle_platform_output(window, output.platform_output);
        UiFrame {
            paint_jobs: self
                .context
                .tessellate(output.shapes, output.pixels_per_point),
            textures_delta: output.textures_delta,
            pixels_per_point: output.pixels_per_point,
        }
    }
}
