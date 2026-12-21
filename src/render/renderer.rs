//! GPU device and canvas surface ownership, resizing, and per-frame submission.
use std::sync::Arc;

use winit::{dpi::PhysicalSize, window::Window};

use super::scene_pass::{self, ScenePass};
use crate::{app, scene::Scene, ui::DebugUi};

pub struct Renderer {
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub view_format: wgpu::TextureFormat,
    pub adapter_label: String,
    depth: wgpu::TextureView,
    scene_pass: ScenePass,
    size: PhysicalSize<u32>,
}

impl Renderer {
    pub async fn new(window: Arc<Window>) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("No WebGPU adapter available: {e}"))?;
        let info = adapter.get_info();
        let adapter_label = format!("WebGPU · {} · {}", info.name, info.driver_info);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("testbed device"),
                required_features: wgpu::Features::empty(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Could not initialize GPU: {e}"))?;
        device.on_uncaptured_error(Arc::new(|error| app::fail(&format!("GPU error: {error}"))));
        device.set_device_lost_callback(|reason, message| {
            if reason != wgpu::DeviceLostReason::Destroyed {
                app::fail(&format!("GPU device lost ({reason:?}): {message}"));
            }
        });
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("No supported canvas configuration")?;
        // WebGPU canvases use an unorm base format. An sRGB *view* encodes our
        // linear scene output; the same view is used by egui's linear pipeline.
        let view_format = config.format.add_srgb_suffix();
        config.view_formats = vec![view_format];
        surface.configure(&device, &config);
        let depth = scene_pass::depth_view(&device, config.width, config.height);
        let scene_pass = ScenePass::new(&device, view_format);
        Ok(Self {
            instance,
            surface,
            device,
            queue,
            config,
            view_format,
            adapter_label,
            depth,
            scene_pass,
            size,
        })
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.size = size;
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        self.depth = scene_pass::depth_view(&self.device, size.width, size.height);
    }

    pub fn frame(
        &mut self,
        window: &Arc<Window>,
        scene: &mut Scene,
        ui: &mut DebugUi,
        dt: f32,
    ) -> Result<(), String> {
        if self.size.width == 0 || self.size.height == 0 {
            return Ok(());
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Release the old frame before reconfiguring.
                drop(frame);
                self.resize(self.size);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.resize(self.size);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = self
                    .instance
                    .create_surface(window.clone())
                    .map_err(|e| e.to_string())?;
                self.resize(self.size);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("Canvas texture validation failed".into());
            }
        };
        let output = ui.prepare(
            window,
            scene,
            dt,
            [self.config.width, self.config.height],
            &self.adapter_label,
        );
        self.scene_pass.rebuild_world(&self.queue, scene);
        if ui.context.egui_wants_keyboard_input() {
            scene.keys = [false; 4];
        }
        scene.update(dt.min(0.1)); // Limit movement jumps when returning from a background tab.
        let aspect = self.config.width as f32 / self.config.height as f32;
        self.scene_pass.update_uniforms(&self.queue, scene, aspect);
        let egui::FullOutput {
            platform_output,
            mut textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = output;
        ui.input.handle_platform_output(window, platform_output);
        let paint_jobs = ui.context.tessellate(shapes, pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        // egui asserts that applied texture commands are consumed before drop.
        for (id, deltas) in textures_delta.set.drain() {
            for delta in deltas {
                ui.painter
                    .update_texture(&self.device, &self.queue, id, &delta);
            }
        }
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let callbacks = ui.painter.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &paint_jobs,
            &screen,
        );
        // Future compute work can be encoded here, before the scene render pass.
        self.scene_pass
            .encode(&mut encoder, &view, &self.depth, scene.settings.background);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("debug UI pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            // egui requires a static pass; drop it before touching the encoder again.
            ui.painter
                .render(&mut pass.forget_lifetime(), &paint_jobs, &screen);
        }
        self.queue
            .submit(callbacks.into_iter().chain([encoder.finish()]));
        self.queue.present(frame);
        for id in textures_delta.free.drain() {
            ui.painter.free_texture(&id);
        }
        Ok(())
    }
}
