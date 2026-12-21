//! The debug window: egui plumbing plus the editor and settings panels.
mod editor;
mod panels;

use winit::window::Window;

use crate::scene::Scene;
use editor::Editor;

pub struct DebugUi {
    pub context: egui::Context,
    pub input: egui_winit::State,
    pub painter: egui_wgpu::Renderer,
    frame_seconds: f32,
    editor: Editor,
}

impl DebugUi {
    pub fn new(window: &Window, device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let context = egui::Context::default();
        let input = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let painter = egui_wgpu::Renderer::new(device, format, Default::default());
        Self {
            context,
            input,
            painter,
            frame_seconds: 1.0 / 60.0,
            editor: Editor::default(),
        }
    }

    pub fn prepare(
        &mut self,
        window: &Window,
        scene: &mut Scene,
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
                    ui.collapsing("Lighting & diagnostics", |ui| {
                        panels::lighting(ui, &mut scene.settings);
                        panels::diagnostics(ui, self.frame_seconds, resolution, adapter);
                    });
                });
        })
    }
}
