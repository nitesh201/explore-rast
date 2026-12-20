use winit::window::Window;

use crate::{
    scene::{Camera, Scene},
    world::SIZE,
};

#[derive(Clone, Copy, PartialEq)]
enum Brush {
    Floor,
    Wall,
    Spawn,
}

pub struct DebugUi {
    pub context: egui::Context,
    pub input: egui_winit::State,
    pub painter: egui_wgpu::Renderer,
    frame_seconds: f32,
    seed: u32,
    brush: Brush,
    last_tile: Option<(usize, usize)>,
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
            seed: 1,
            brush: Brush::Floor,
            last_tile: None,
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
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!scene.playing, "Edit").clicked() {
                            scene.playing = false;
                            scene.keys = [false; 4];
                        }
                        if ui.selectable_label(scene.playing, "Walk").clicked() {
                            scene.respawn();
                            scene.playing = true;
                        }
                        if ui.button("Reset view").clicked() {
                            scene.camera = Camera::default();
                            scene.respawn();
                        }
                    });
                    if scene.playing {
                        ui.label("WASD / arrows to move · left-drag to look");
                        ui.label("Esc returns to editing · map shows your position");
                    } else {
                        ui.label("Left-drag the scene to orbit · scroll to zoom");
                        ui.label("Paint the map below, then choose Walk");
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Seed");
                        ui.add(egui::DragValue::new(&mut self.seed));
                        if ui.button("Generate").clicked() {
                            scene.regenerate(self.seed);
                        }
                        if ui.button("Next seed").clicked() {
                            self.seed = self.seed.wrapping_add(1);
                            scene.regenerate(self.seed);
                        }
                    });
                    ui.add_enabled_ui(!scene.playing, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.brush, Brush::Floor, "Floor");
                            ui.selectable_value(&mut self.brush, Brush::Wall, "Wall");
                            ui.selectable_value(&mut self.brush, Brush::Spawn, "Spawn");
                        });
                    });
                    let side = ui.available_width().min(320.0);
                    let (response, painter) =
                        ui.allocate_painter(egui::vec2(side, side), egui::Sense::click_and_drag());
                    let rect = response.rect;
                    let cell = side / SIZE as f32;
                    if !scene.playing
                        && (response.is_pointer_button_down_on()
                            || response.clicked()
                            || response.drag_stopped())
                        && let Some(pointer) = response.interact_pointer_pos()
                        && rect.contains(pointer)
                    {
                        let tile = (
                            ((pointer.x - rect.left()) / cell) as usize,
                            ((pointer.y - rect.top()) / cell) as usize,
                        );
                        // Interpolate brush strokes so fast drags do not skip tiles.
                        let from = self.last_tile.unwrap_or(tile);
                        let steps = from.0.abs_diff(tile.0).max(from.1.abs_diff(tile.1)).max(1);
                        for i in 0..=steps {
                            let t = i as f32 / steps as f32;
                            let x = (from.0 as f32 + (tile.0 as f32 - from.0 as f32) * t).round()
                                as usize;
                            let z = (from.1 as f32 + (tile.1 as f32 - from.1 as f32) * t).round()
                                as usize;
                            match self.brush {
                                Brush::Floor => scene.world.paint(x, z, true),
                                Brush::Wall => scene.world.paint(x, z, false),
                                Brush::Spawn => scene.world.set_spawn(x, z),
                            }
                        }
                        self.last_tile = Some(tile);
                    } else {
                        self.last_tile = None;
                    }
                    for z in 0..SIZE {
                        for x in 0..SIZE {
                            let min = rect.min + egui::vec2(x as f32 * cell, z as f32 * cell);
                            let color = if scene.world.is_floor(x as i32, z as i32) {
                                egui::Color32::from_rgb(155, 169, 182)
                            } else {
                                egui::Color32::from_rgb(37, 43, 54)
                            };
                            painter.rect_filled(
                                egui::Rect::from_min_size(min, egui::vec2(cell - 0.5, cell - 0.5)),
                                0.0,
                                color,
                            );
                        }
                    }
                    let map_point = |p: glam::Vec2| rect.min + egui::vec2(p.x * cell, p.y * cell);
                    painter.circle_filled(
                        map_point(scene.world.spawn),
                        cell * 0.38,
                        egui::Color32::LIGHT_GREEN,
                    );
                    if scene.playing {
                        let center = map_point(scene.position);
                        painter.circle_filled(center, cell * 0.35, egui::Color32::YELLOW);
                        painter.line_segment(
                            [
                                center,
                                center + egui::vec2(scene.yaw.sin(), -scene.yaw.cos()) * cell * 1.5,
                            ],
                            egui::Stroke::new(2.0, egui::Color32::YELLOW),
                        );
                    }
                    ui.small("Green: spawn · yellow: player · outer walls are fixed");
                    ui.small("Edits stay in memory; Generate replaces the layout.");
                    ui.collapsing("Lighting & diagnostics", |ui| {
                        let settings = &mut scene.settings;
                        ui.label("Wall color (linear RGB)");
                        ui.color_edit_button_rgb(&mut settings.object_color);
                        ui.label("Direction toward light");
                        for (axis, value) in ["X", "Y", "Z"]
                            .into_iter()
                            .zip(&mut settings.light_direction)
                        {
                            ui.add(egui::Slider::new(value, -1.0..=1.0).text(axis));
                        }
                        ui.add(
                            egui::Slider::new(&mut settings.light_intensity, 0.0..=3.0)
                                .text("Intensity"),
                        );
                        ui.label("Background (linear RGB)");
                        ui.color_edit_button_rgb(&mut settings.background);
                        ui.label(format!(
                            "Browser frame: {:.1} ms · {:.0} FPS",
                            self.frame_seconds * 1000.0,
                            1.0 / self.frame_seconds.max(0.000_001)
                        ));
                        ui.small("Frame intervals, not GPU execution time");
                        ui.label(format!("Canvas: {} × {} px", resolution[0], resolution[1]));
                        ui.small(adapter);
                    });
                });
        })
    }
}
