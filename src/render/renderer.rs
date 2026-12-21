//! GPU device and canvas surface ownership, resizing, and per-frame submission.
use std::sync::Arc;

use winit::{dpi::PhysicalSize, window::Window};

use super::{
    post::{PostProcess, Target},
    scene_pass::ScenePass,
};
use crate::{app, scene::Scene, settings::Settings, ui::UiFrame};

pub struct Renderer {
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    pub adapter_label: String,
    scene_pass: ScenePass,
    post: PostProcess,
    ui_painter: egui_wgpu::Renderer,
    size: PhysicalSize<u32>,
    /// Frames drawn; re-seeds stroke noise when the style boils.
    frame: u32,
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
        let scene_pass = ScenePass::new(&device);
        let post = PostProcess::new(&device, view_format, config.width, config.height);
        let ui_painter = egui_wgpu::Renderer::new(&device, view_format, Default::default());
        Ok(Self {
            instance,
            surface,
            device,
            queue,
            config,
            view_format,
            adapter_label,
            scene_pass,
            post,
            ui_painter,
            size,
            frame: 0,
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
        self.post.resize(&self.device, size.width, size.height);
    }

    /// Draws `scene` with `ui` on top and presents. Skips drawing (not the UI's texture
    /// updates) while the canvas is zero-sized or its surface is being recovered.
    pub fn render(
        &mut self,
        window: &Arc<Window>,
        scene: &Scene,
        settings: &Settings,
        ui: UiFrame,
    ) -> Result<(), String> {
        let UiFrame {
            paint_jobs,
            mut textures_delta,
            pixels_per_point,
        } = ui;
        // Font and image uploads must not be lost on skipped frames.
        for (id, deltas) in textures_delta.set.drain() {
            for delta in deltas {
                self.ui_painter
                    .update_texture(&self.device, &self.queue, id, &delta);
            }
        }
        let result = self.draw(window, scene, settings, &paint_jobs, pixels_per_point);
        for id in textures_delta.free.drain() {
            self.ui_painter.free_texture(&id);
        }
        result
    }

    fn draw(
        &mut self,
        window: &Arc<Window>,
        scene: &Scene,
        settings: &Settings,
        paint_jobs: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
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
        self.scene_pass
            .rebuild_world(&self.device, &self.queue, scene);
        let aspect = self.config.width as f32 / self.config.height as f32;
        self.scene_pass
            .update_uniforms(&self.queue, scene, settings, aspect);
        self.frame = self.frame.wrapping_add(1);
        self.post.update(&self.queue, settings, self.frame);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let callbacks = self.ui_painter.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            paint_jobs,
            &screen,
        );
        // Future compute work can be encoded here, before the scene render pass.
        self.scene_pass.encode(
            &mut encoder,
            self.post.view(Target::SceneColor),
            self.post.view(Target::SceneNormals),
            self.post.view(Target::SceneDepth),
            settings.clear_color(),
        );
        // Edge detection and composite write the final image into the canvas.
        self.post.encode(&mut encoder, &view);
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
            self.ui_painter
                .render(&mut pass.forget_lifetime(), paint_jobs, &screen);
        }
        self.queue
            .submit(callbacks.into_iter().chain([encoder.finish()]));
        self.queue.present(frame);
        Ok(())
    }
}
