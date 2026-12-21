//! The lit scene: pipeline, world mesh buffers, per-draw uniforms, and draw calls.
use std::ops::Range;

use glam::Mat4;

use super::uniforms::SceneUniforms;
use crate::{
    scene::{
        Scene,
        mesh::{self, Vertex},
    },
    settings::Settings,
};

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

pub struct ScenePass {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    mesh_revision: u64,
    /// Walls, floor, props: index ranges drawn with the matching uniforms.
    ranges: [Range<u32>; 3],
    uniforms: [wgpu::Buffer; 3],
    bind_groups: [wgpu::BindGroup; 3],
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
                    min_binding_size: wgpu::BufferSize::new(size_of::<SceneUniforms>() as u64),
                },
                count: None,
            }],
        });
        // Separate uniforms avoid overwriting one object's data before submission.
        let uniforms = ["wall uniforms", "ground uniforms", "prop uniforms"].map(|label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<SceneUniforms>() as u64,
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
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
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
        // Fixed map bounds let wall edits reuse GPU allocations, including an all-wall
        // map; props are unbounded, so `rebuild_world` grows the buffers if needed.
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
            mesh_revision: u64::MAX,
            ranges: [0..0, 0..0, 0..0],
            uniforms,
            bind_groups,
        }
    }

    /// Uploads the world mesh if it changed since the last call.
    pub fn rebuild_world(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        if self.mesh_revision == scene.world.revision {
            return;
        }
        let geometry = mesh::geometry(&scene.world);
        for (buffer, bytes, usage, label) in [
            (
                &mut self.vertices,
                bytemuck::cast_slice::<_, u8>(&geometry.vertices),
                wgpu::BufferUsages::VERTEX,
                "dungeon vertices",
            ),
            (
                &mut self.indices,
                bytemuck::cast_slice(&geometry.indices),
                wgpu::BufferUsages::INDEX,
                "dungeon indices",
            ),
        ] {
            if bytes.len() as u64 > buffer.size() {
                *buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: (bytes.len() as u64).next_power_of_two(),
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            queue.write_buffer(buffer, 0, bytes);
        }
        self.ranges = [geometry.walls, geometry.floor, geometry.props];
        self.mesh_revision = scene.world.revision;
    }

    pub fn update_uniforms(
        &self,
        queue: &wgpu::Queue,
        scene: &Scene,
        settings: &Settings,
        aspect: f32,
    ) {
        let view_projection = scene.view_projection(aspect);
        // Props carry their own colors per vertex.
        let colors = [
            settings.look.wall_color,
            settings.look.floor_color,
            [1.0; 3],
        ];
        for (buffer, color) in self.uniforms.iter().zip(colors) {
            let uniforms = SceneUniforms::new(
                view_projection,
                Mat4::IDENTITY,
                color,
                &settings.lighting,
                &settings.stylization,
            );
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniforms));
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
        for (bind_group, range) in self.bind_groups.iter().zip(&self.ranges) {
            if !range.is_empty() {
                pass.set_bind_group(0, bind_group, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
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
