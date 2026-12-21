//! The debug window: egui plumbing plus the editor and settings panels.
mod editor;
mod panels;

use winit::window::Window;

use crate::{
    config::{self, Mode, StartOptions},
    scene::Scene,
    settings::Settings,
    world::World,
};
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
    pub fn new(window: &Window, max_texture_side: usize, world: &World) -> Self {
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
            editor: Editor::new(world),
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
                    self.editor.show(ui, window, scene);
                    ui.horizontal(|ui| {
                        if ui.button("Link to this setup").clicked() {
                            link_to_setup(scene, settings);
                        }
                        ui.small("puts it in the address bar");
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Reset settings").clicked() {
                            *settings = Settings::default();
                        }
                        ui.small("every panel below; keeps the layout and edits");
                    });
                    ui.collapsing("Lighting", |ui| {
                        panels::lighting(ui, &mut settings.lighting)
                    });
                    ui.collapsing("Colors", |ui| panels::look(ui, &mut settings.look));
                    ui.collapsing("Stylization", |ui| {
                        panels::stylization(ui, &mut settings.stylization);
                    });
                    ui.collapsing("Line art", |ui| {
                        panels::line_art(ui, &mut settings.line_art);
                    });
                    ui.collapsing("Stroke style", |ui| {
                        panels::stroke_style(ui, &mut settings.stroke_style);
                    });
                    ui.collapsing("Debug views", |ui| panels::debug(ui, &mut settings.debug));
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

/// Rewrites the address bar so reloading or sharing the URL starts this setup.
/// Manual tile edits are not included: the link regenerates from the seed. On a
/// procedural stage the seed is that stage's, and dungeon props are left out.
fn link_to_setup(scene: &Scene, settings: &Settings) {
    let world = &scene.world;
    let start = if scene.stage.is_procedural() {
        StartOptions {
            stage: scene.stage,
            seed: scene.seed,
            ..StartOptions::default()
        }
    } else {
        StartOptions {
            stage: scene.stage,
            seed: world.seed,
            mode: if scene.playing {
                Mode::Walk
            } else {
                Mode::Edit
            },
            props: world.prop_count,
            prop_seed: Some(world.prop_seed),
        }
    };
    let url = format!("?{}", config::to_query(settings, &start));
    if let Some(history) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
    }
}
