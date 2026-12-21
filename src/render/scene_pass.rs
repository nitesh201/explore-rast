//! The lit scene: pipeline, world mesh buffers, per-draw uniforms, and draw calls.
use glam::Mat4;

use crate::scene::{
    Scene,
    mesh::{self, Vertex},
};

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

// Two matrices + two vec4s: matches WGSL alignment without implicit Rust padding.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_projection: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    color: [f32; 4],
    light: [f32; 4],
}

pub struct ScenePass {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    wall_indices: u32,
    mesh_revision: u64,
    total_indices: u32,
    uniforms: [wgpu::Buffer; 2],
    bind_groups: [wgpu::BindGroup; 2],
}

impl ScenePass {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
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
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/scene.wgsl").into()),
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
                    format: color_format,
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
        Self {
            pipeline,
            vertices,
            indices,
            wall_indices: 0,
            mesh_revision: u64::MAX,
            total_indices: 0,
            uniforms,
            bind_groups,
        }
    }

    /// Uploads the world mesh if it changed since the last call.
    pub fn rebuild_world(&mut self, queue: &wgpu::Queue, scene: &Scene) {
        if self.mesh_revision == scene.world.revision {
            return;
        }
        let geometry = mesh::geometry(&scene.world);
        queue.write_buffer(&self.vertices, 0, bytemuck::cast_slice(&geometry.vertices));
        queue.write_buffer(&self.indices, 0, bytemuck::cast_slice(&geometry.indices));
        self.wall_indices = geometry.walls.end;
        self.total_indices = geometry.floor.end;
        self.mesh_revision = scene.world.revision;
    }

    pub fn update_uniforms(&self, queue: &wgpu::Queue, scene: &Scene, aspect: f32) {
        let settings = &scene.settings;
        for (index, (model, color)) in [
            (Mat4::IDENTITY, settings.object_color),
            (Mat4::IDENTITY, [0.3, 0.36, 0.42]),
        ]
        .into_iter()
        .enumerate()
        {
            queue.write_buffer(
                &self.uniforms[index],
                0,
                bytemuck::bytes_of(&Uniforms {
                    view_projection: scene.view_projection(aspect).to_cols_array_2d(),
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

    /// Clears `color` and `depth`, then draws the world.
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        background: [f32; 3],
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: background[0] as f64,
                        g: background[1] as f64,
                        b: background[2] as f64,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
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
}

pub fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("scene depth"),
            size: wgpu::Extent3d {
                width,
                height,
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
