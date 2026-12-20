use std::sync::Arc;

use glam::Mat4;
use winit::{dpi::PhysicalSize, window::Window};

use crate::{
    app,
    scene::{self, Scene, Vertex},
    ui::DebugUi,
};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

// Two matrices + two vec4s: matches WGSL alignment without implicit Rust padding.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_projection: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    color: [f32; 4],
    light: [f32; 4],
}

pub struct Renderer {
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub view_format: wgpu::TextureFormat,
    pub adapter_label: String,
    depth: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    wall_indices: u32,
    mesh_revision: u64,
    total_indices: u32,
    uniforms: [wgpu::Buffer; 2],
    bind_groups: [wgpu::BindGroup; 2],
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
        let depth = depth_view(&device, &config);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<Uniforms>() as u64),
                },
                count: None,
            }],
        });
        // Separate uniforms avoid overwriting one object's data before submission.
        let uniforms = ["wall uniforms", "ground uniforms"].map(|label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let bind_groups = uniforms.each_ref().map(|buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("object bind group"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            })
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lit scene"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: view_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Fixed map bounds let edits reuse GPU allocations, including an all-wall map.
        let max_walls = crate::world::SIZE.pow(2);
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dungeon vertices"),
            size: ((max_walls * 24 + 4) * size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let indices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dungeon indices"),
            size: ((max_walls * 36 + 6) * size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            instance,
            surface,
            device,
            queue,
            config,
            view_format,
            adapter_label,
            depth,
            pipeline,
            vertices,
            indices,
            wall_indices: 0,
            mesh_revision: u64::MAX,
            total_indices: 0,
            uniforms,
            bind_groups,
            size,
        })
    }

    fn rebuild_world(&mut self, scene: &Scene) {
        if self.mesh_revision == scene.world.revision {
            return;
        }
        let (vertices, indices, wall_indices) = scene::geometry(&scene.world);
        self.queue
            .write_buffer(&self.vertices, 0, bytemuck::cast_slice(&vertices));
        self.queue
            .write_buffer(&self.indices, 0, bytemuck::cast_slice(&indices));
        self.wall_indices = wall_indices;
        self.total_indices = indices.len() as u32;
        self.mesh_revision = scene.world.revision;
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.size = size;
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        self.depth = depth_view(&self.device, &self.config);
    }

    fn update_uniforms(&self, scene: &Scene) {
        let settings = &scene.settings;
        for (index, (model, color)) in [
            (Mat4::IDENTITY, settings.object_color),
            (Mat4::IDENTITY, [0.3, 0.36, 0.42]),
        ]
        .into_iter()
        .enumerate()
        {
            self.queue.write_buffer(
                &self.uniforms[index],
                0,
                bytemuck::bytes_of(&Uniforms {
                    view_projection: scene
                        .view_projection(self.config.width as f32 / self.config.height as f32)
                        .to_cols_array_2d(),
                    model: model.to_cols_array_2d(),
                    color: [color[0], color[1], color[2], 1.0],
                    light: [
                        settings.light_direction[0],
                        settings.light_direction[1],
                        settings.light_direction[2],
                        settings.light_intensity,
                    ],
                }),
            );
        }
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
        self.rebuild_world(scene);
        if ui.context.egui_wants_keyboard_input() {
            scene.keys = [false; 4];
        }
        scene.update(dt.min(0.1)); // Limit movement jumps when returning from a background tab.
        self.update_uniforms(scene);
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
        {
            let bg = scene.settings.background;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: bg[0] as f64,
                            g: bg[1] as f64,
                            b: bg[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_bind_group(0, &self.bind_groups[0], &[]);
            pass.draw_indexed(0..self.wall_indices, 0, 0..1);
            pass.set_bind_group(0, &self.bind_groups[1], &[]);
            pass.draw_indexed(self.wall_indices..self.total_indices, 0, 0..1);
        }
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

fn depth_view(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("scene depth"),
            size: wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}
