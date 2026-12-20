use winit::window::Window;

use crate::scene::{Camera, Scene};

pub struct DebugUi {
    pub context: egui::Context,
    pub input: egui_winit::State,
    pub painter: egui_wgpu::Renderer,
    frame_seconds: f32,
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
            egui::Window::new("Rendering testbed")
                .default_pos([12.0, 12.0])
                .default_width(265.0)
                .resizable(false)
                .show(root.ctx(), |ui| {
                    ui.label("Left-drag to orbit · scroll to zoom");
                    if ui.button("Reset camera").clicked() {
                        scene.camera = Camera::default();
                    }
                    ui.separator();
                    let settings = &mut scene.settings;
                    ui.label("Object color (linear RGB)");
                    ui.color_edit_button_rgb(&mut settings.object_color);
                    ui.checkbox(&mut settings.rotate, "Rotate cube");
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
                    ui.separator();
                    ui.label(format!(
                        "Browser frame: {:.1} ms · {:.0} FPS",
                        self.frame_seconds * 1000.0,
                        1.0 / self.frame_seconds.max(0.000_001)
                    ));
                    ui.small("Frame intervals, not GPU execution time");
                    ui.label(format!("Canvas: {} × {} px", resolution[0], resolution[1]));
                    ui.small(adapter);
                });
        })
    }
}
