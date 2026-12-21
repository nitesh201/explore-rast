//! Edit/Walk mode switch, seed controls, and the overhead tile map painter.
use winit::window::Window;

use crate::{
    input,
    scene::{Scene, Stage},
    world::{SIZE, World},
};

#[derive(Clone, Copy, PartialEq)]
enum Brush {
    Floor,
    Wall,
    Spawn,
}

pub struct Editor {
    seed: u32,
    /// Seed field of the procedural stages, applied by Generate.
    stage_seed: u32,
    props: usize,
    prop_seed: u32,
    brush: Brush,
    last_tile: Option<(usize, usize)>,
}

impl Editor {
    pub fn new(world: &World) -> Self {
        Self {
            seed: world.seed,
            stage_seed: world.seed,
            props: world.prop_count,
            prop_seed: world.prop_seed,
            brush: Brush::Floor,
            last_tile: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, window: &Window, scene: &mut Scene) {
        ui.horizontal(|ui| {
            ui.label("Stage");
            for stage in Stage::ALL {
                if ui
                    .selectable_label(scene.stage == stage, stage.name())
                    .clicked()
                {
                    scene.set_stage(stage);
                }
            }
        });
        if !scene.can_walk() {
            ui.horizontal(|ui| {
                if ui.button("Reset view").clicked() {
                    scene.reset_camera();
                }
                ui.label("Left-drag to orbit · scroll to zoom");
            });
            if scene.stage.is_procedural() {
                ui.horizontal(|ui| {
                    ui.label("Seed");
                    ui.add(egui::DragValue::new(&mut self.stage_seed));
                    if ui.button("Generate").clicked() {
                        scene.reseed(self.stage_seed);
                    }
                    if ui.button("Next seed").clicked() {
                        self.stage_seed = self.stage_seed.wrapping_add(1);
                        scene.reseed(self.stage_seed);
                    }
                });
            }
            ui.small(match scene.stage {
                Stage::Terrain => {
                    "Hills, ridges, and terraced mesas: grazing silhouettes and creases"
                }
                Stage::City => {
                    "Stepped towers on a street grid: creases at many scales, long lines"
                }
                Stage::Forest => "Branching trees and conifers: many thin, overlapping silhouettes",
                _ => "Smooth shapes for line art on curved silhouettes",
            });
            return;
        }
        ui.horizontal(|ui| {
            if ui.selectable_label(!scene.playing, "Edit").clicked() {
                scene.playing = false;
                scene.keys = [false; 4];
            }
            if ui.selectable_label(scene.playing, "Walk").clicked() {
                scene.respawn();
                scene.playing = true;
                // This click is the user gesture browsers require for capture, so the
                // view tracks the mouse immediately.
                input::capture_pointer(window);
            }
            if ui.button("Reset view").clicked() {
                scene.reset_camera();
                scene.respawn();
            }
        });
        if scene.playing {
            ui.label("Move the mouse to look · WASD / arrows to move");
            ui.label("Esc frees the cursor (view still follows it over the scene)");
            ui.label("Click the scene to recapture · Esc again returns to editing");
        } else {
            ui.label("Left-drag the scene to orbit · scroll to zoom");
            ui.label("Paint the map below, then choose Walk");
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Seed");
            ui.add(egui::DragValue::new(&mut self.seed));
            if ui.button("Generate").clicked() {
                self.prop_seed = self.seed;
                scene.regenerate(self.seed, self.props);
            }
            if ui.button("Next seed").clicked() {
                self.seed = self.seed.wrapping_add(1);
                self.prop_seed = self.seed;
                scene.regenerate(self.seed, self.props);
            }
        });
        ui.horizontal(|ui| {
            let count = ui.add(egui::Slider::new(&mut self.props, 0..=80).text("Props"));
            let scatter = ui.button("Scatter").clicked();
            if scatter {
                self.prop_seed = self.prop_seed.wrapping_add(1);
            }
            if scatter || count.changed() {
                scene.world.scatter_props(self.prop_seed, self.props);
            }
        });
        ui.add_enabled_ui(!scene.playing, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.brush, Brush::Floor, "Floor");
                ui.selectable_value(&mut self.brush, Brush::Wall, "Wall");
                ui.selectable_value(&mut self.brush, Brush::Spawn, "Spawn");
            });
        });
        self.map(ui, scene);
        ui.small("Green: spawn · yellow: player · dots: props · outer walls are fixed");
        ui.small("Props never block a path; walls painted beside one remove it.");
        ui.small("Edits stay in memory; Generate replaces the layout.");
    }

    fn map(&mut self, ui: &mut egui::Ui, scene: &mut Scene) {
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
                let x = (from.0 as f32 + (tile.0 as f32 - from.0 as f32) * t).round() as usize;
                let z = (from.1 as f32 + (tile.1 as f32 - from.1 as f32) * t).round() as usize;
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
        for prop in &scene.world.props {
            let [r, g, b] = prop.color.map(|c| c.min(1.0));
            painter.circle_filled(
                map_point(prop.position),
                cell * prop.radius,
                egui::Rgba::from_rgb(r, g, b),
            );
        }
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
    }
}
