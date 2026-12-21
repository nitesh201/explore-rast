//! One function per settings group (see `settings`); each draws that group's widgets.
use crate::settings::{Debug, EdgeSettings, Lighting, LineArt, Look, Shading, Stylization, View};

pub fn lighting(ui: &mut egui::Ui, lighting: &mut Lighting) {
    ui.label("Direction toward light");
    for (axis, value) in ["X", "Y", "Z"].into_iter().zip(&mut lighting.direction) {
        ui.add(egui::Slider::new(value, -1.0..=1.0).text(axis));
    }
    ui.add(egui::Slider::new(&mut lighting.intensity, 0.0..=3.0).text("Intensity"));
    ui.add(egui::Slider::new(&mut lighting.ambient, 0.0..=1.0).text("Ambient"));
}

pub fn look(ui: &mut egui::Ui, look: &mut Look) {
    ui.small("Linear RGB");
    for (label, color) in [
        ("Walls", &mut look.wall_color),
        ("Floor", &mut look.floor_color),
        ("Background", &mut look.background),
    ] {
        ui.horizontal(|ui| {
            ui.color_edit_button_rgb(color);
            ui.label(label);
        });
    }
}

pub fn stylization(ui: &mut egui::Ui, stylization: &mut Stylization) {
    ui.horizontal(|ui| {
        ui.label("Shading");
        for shading in Shading::ALL {
            ui.selectable_value(&mut stylization.shading, shading, shading.name());
        }
    });
    match stylization.shading {
        Shading::Lambert => {
            ui.small("Diffuse light times surface color");
        }
        Shading::Cel => {
            ui.small("Monochrome: light snapped to bands, colors ignored");
            ui.add(egui::Slider::new(&mut stylization.bands, 2..=6).text("Bands"));
        }
    }
}

pub fn line_art(ui: &mut egui::Ui, line_art: &mut LineArt) {
    ui.small("Canny edge detection, drawn over the scene in black");
    edge_controls(
        ui,
        &mut line_art.depth,
        "Depth: silhouettes",
        "Δ depth per pixel ÷ distance",
    );
    edge_controls(
        ui,
        &mut line_art.normals,
        "Normals: creases",
        "Δ normal per pixel",
    );
}

/// Toggle and low/high hysteresis thresholds for one Canny detector.
fn edge_controls(ui: &mut egui::Ui, edges: &mut EdgeSettings, name: &str, unit: &str) {
    ui.checkbox(&mut edges.enabled, name);
    ui.add_enabled_ui(edges.enabled, |ui| {
        ui.small(unit);
        for (label, value) in [("Low", &mut edges.low), ("High", &mut edges.high)] {
            ui.add(
                egui::Slider::new(value, 0.002..=1.0)
                    .logarithmic(true)
                    .text(label),
            );
        }
    });
    edges.low = edges.low.min(edges.high);
}

pub fn debug(ui: &mut egui::Ui, debug: &mut Debug) {
    ui.horizontal(|ui| {
        ui.label("View");
        for view in View::ALL {
            ui.selectable_value(&mut debug.view, view, view.name());
        }
    });
    match debug.view {
        View::Edges => {
            ui.small("Red: depth · cyan: normals · white: both");
            ui.small("Gray: weak edges dropped by hysteresis");
        }
        View::Depth => {
            ui.small("Blurred distance, log-scaled: near is white");
        }
        View::Normals => {
            ui.small("Blurred world-space normals as RGB");
        }
        View::Shaded => {}
    }
}

pub fn diagnostics(ui: &mut egui::Ui, frame_seconds: f32, resolution: [u32; 2], adapter: &str) {
    ui.label(format!(
        "Browser frame: {:.1} ms · {:.0} FPS",
        frame_seconds * 1000.0,
        1.0 / frame_seconds.max(0.000_001)
    ));
    ui.small("Frame intervals, not GPU execution time");
    ui.label(format!("Canvas: {} × {} px", resolution[0], resolution[1]));
    ui.small(adapter);
}
