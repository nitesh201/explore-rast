//! One function per settings group (see `settings`); each draws that group's widgets.
use crate::settings::{Lighting, Look, Stylization};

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
    ui.checkbox(&mut stylization.cel, "Cel shading (monochrome)");
    ui.add_enabled(
        stylization.cel,
        egui::Slider::new(&mut stylization.bands, 2..=6).text("Bands"),
    );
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
