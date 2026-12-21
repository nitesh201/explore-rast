//! Collapsible panels, one per group of tunables.
use crate::scene::RenderSettings;

pub fn lighting(ui: &mut egui::Ui, settings: &mut RenderSettings) {
    ui.label("Wall color (linear RGB)");
    ui.color_edit_button_rgb(&mut settings.object_color);
    ui.label("Direction toward light");
    for (axis, value) in ["X", "Y", "Z"]
        .into_iter()
        .zip(&mut settings.light_direction)
    {
        ui.add(egui::Slider::new(value, -1.0..=1.0).text(axis));
    }
    ui.add(egui::Slider::new(&mut settings.light_intensity, 0.0..=3.0).text("Intensity"));
    ui.label("Background (linear RGB)");
    ui.color_edit_button_rgb(&mut settings.background);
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
