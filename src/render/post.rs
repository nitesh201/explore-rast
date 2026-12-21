//! Screen-space passes after the scene: Canny edge detection on depth and on normals,
//! then a composite that draws styled lines over the shaded image. See post.wgsl.
//!
//! Adding a pass: write its fragment entry point in post.wgsl, add any new texture as
//! a `Target` (binding, format, label), and add a row to `PASSES`. Passes run in order.
use super::uniforms::PostUniforms;
use crate::settings::Settings;

/// Every texture the scene and post passes write or read. All are canvas-sized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Shaded scene (linear, float so the composite reads unclamped values).
    SceneColor,
    /// World-space normal in xyz; w = 1 on geometry, 0 on background.
    SceneNormals,
    SceneDepth,
    LinearDepth,
    SmoothNormals,
    /// Edge class per source: r = depth, g = normals (0, 0.5 weak, 1 strong); ba =
    /// edge tangent.
    EdgeClasses,
    /// Edges kept by hysteresis: r = depth, g = normals (0 or 1); ba = edge tangent.
    KeptLines,
    /// The canvas; owned by the renderer, never read.
    Output,
}

impl Target {
    /// The targets this module allocates, in `PostProcess::views` order.
    const OWNED: [Target; 7] = [
        Target::SceneColor,
        Target::SceneNormals,
        Target::SceneDepth,
        Target::LinearDepth,
        Target::SmoothNormals,
        Target::EdgeClasses,
        Target::KeptLines,
    ];

    /// `@binding` in post.wgsl when read as a texture.
    fn binding(self) -> u32 {
        match self {
            Target::SceneDepth => 1,
            Target::LinearDepth => 2,
            Target::SceneColor => 3,
            Target::EdgeClasses => 4,
            Target::SceneNormals => 5,
            Target::SmoothNormals => 6,
            Target::KeptLines => 7,
            Target::Output => unreachable!("the canvas is never read"),
        }
    }

    pub fn format(self) -> wgpu::TextureFormat {
        use wgpu::TextureFormat as F;
        match self {
            Target::SceneColor
            | Target::SceneNormals
            | Target::SmoothNormals
            | Target::EdgeClasses
            | Target::KeptLines => F::Rgba16Float,
            Target::SceneDepth => F::Depth24Plus,
            Target::LinearDepth => F::R32Float,
            Target::Output => unreachable!("the canvas format comes from the surface"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Target::SceneColor => "scene color",
            Target::SceneNormals => "scene normals",
            Target::SceneDepth => "scene depth",
            Target::LinearDepth => "linear depth",
            Target::SmoothNormals => "smoothed normals",
            Target::EdgeClasses => "edge classes",
            Target::KeptLines => "kept lines",
            Target::Output => "canvas",
        }
    }

    fn index(self) -> usize {
        Self::OWNED
            .iter()
            .position(|&t| t == self)
            .expect("an owned target")
    }
}

struct PassDesc {
    label: &'static str,
    entry_point: &'static str,
    inputs: &'static [Target],
    outputs: &'static [Target],
}

const PASSES: [PassDesc; 4] = [
    // Canny step 1: linearize depth and smooth depth and normals.
    PassDesc {
        label: "blur",
        entry_point: "fs_blur",
        inputs: &[Target::SceneDepth, Target::SceneNormals],
        outputs: &[Target::LinearDepth, Target::SmoothNormals],
    },
    // Canny steps 2-4 for each source: gradient, thinning, double threshold.
    PassDesc {
        label: "canny",
        entry_point: "fs_canny",
        inputs: &[Target::LinearDepth, Target::SmoothNormals],
        outputs: &[Target::EdgeClasses],
    },
    // Canny step 5: hysteresis.
    PassDesc {
        label: "hysteresis",
        entry_point: "fs_hysteresis",
        inputs: &[Target::EdgeClasses],
        outputs: &[Target::KeptLines],
    },
    // Styled lines over the scene, or a debug view.
    PassDesc {
        label: "composite",
        entry_point: "fs_composite",
        inputs: &[
            Target::SceneColor,
            Target::EdgeClasses,
            Target::KeptLines,
            Target::LinearDepth,
            Target::SmoothNormals,
        ],
        outputs: &[Target::Output],
    },
];

struct Pass {
    desc: &'static PassDesc,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
}

pub struct PostProcess {
    uniforms: wgpu::Buffer,
    /// One per `Target::OWNED`, recreated on resize.
    views: Vec<wgpu::TextureView>,
    passes: Vec<Pass>,
}

impl PostProcess {
    pub fn new(
        device: &wgpu::Device,
        output_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post uniforms"),
            size: size_of::<PostUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let views = create_views(device, width, height);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/post.wgsl").into()),
        });
        let passes = PASSES
            .iter()
            .map(|desc| {
                let mut entries = vec![wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<PostUniforms>() as u64),
                    },
                    count: None,
                }];
                entries.extend(desc.inputs.iter().map(|&input| wgpu::BindGroupLayoutEntry {
                    binding: input.binding(),
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        // Everything is read with textureLoad, so nothing needs filtering.
                        sample_type: if input == Target::SceneDepth {
                            wgpu::TextureSampleType::Depth
                        } else {
                            wgpu::TextureSampleType::Float { filterable: false }
                        },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }));
                let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(desc.label),
                    entries: &entries,
                });
                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(desc.label),
                        bind_group_layouts: &[Some(&layout)],
                        immediate_size: 0,
                    });
                let targets: Vec<_> = desc
                    .outputs
                    .iter()
                    .map(|&output| {
                        Some(wgpu::ColorTargetState {
                            format: if output == Target::Output {
                                output_format
                            } else {
                                output.format()
                            },
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })
                    })
                    .collect();
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(desc.label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_fullscreen"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(desc.entry_point),
                        compilation_options: Default::default(),
                        targets: &targets,
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                });
                let bind_group = bind_group(device, desc, &layout, &uniforms, &views);
                Pass {
                    desc,
                    layout,
                    pipeline,
                    bind_group,
                }
            })
            .collect();
        Self {
            uniforms,
            views,
            passes,
        }
    }

    pub fn view(&self, target: Target) -> &wgpu::TextureView {
        &self.views[target.index()]
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.views = create_views(device, width, height);
        for pass in &mut self.passes {
            pass.bind_group =
                bind_group(device, pass.desc, &pass.layout, &self.uniforms, &self.views);
        }
    }

    pub fn update(&self, queue: &wgpu::Queue, settings: &Settings, frame: u32) {
        let uniforms = PostUniforms::new(
            &settings.line_art,
            &settings.stroke_style,
            settings.debug.view,
            frame,
        );
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }

    /// Runs every pass. The scene pass must already have filled the scene targets.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView) {
        for pass in &self.passes {
            let attachments: Vec<_> = pass
                .desc
                .outputs
                .iter()
                .map(|&target| {
                    Some(wgpu::RenderPassColorAttachment {
                        view: if target == Target::Output {
                            output
                        } else {
                            self.view(target)
                        },
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Every pixel is overwritten.
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                })
                .collect();
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(pass.desc.label),
                color_attachments: &attachments,
                ..Default::default()
            });
            render_pass.set_pipeline(&pass.pipeline);
            render_pass.set_bind_group(0, &pass.bind_group, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

fn create_views(device: &wgpu::Device, width: u32, height: u32) -> Vec<wgpu::TextureView> {
    Target::OWNED
        .iter()
        .map(|&target| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(target.label()),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: target.format(),
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        })
        .collect()
}

fn bind_group(
    device: &wgpu::Device,
    desc: &PassDesc,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    views: &[wgpu::TextureView],
) -> wgpu::BindGroup {
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: uniforms.as_entire_binding(),
    }];
    entries.extend(desc.inputs.iter().map(|&input| wgpu::BindGroupEntry {
        binding: input.binding(),
        resource: wgpu::BindingResource::TextureView(&views[input.index()]),
    }));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(desc.label),
        layout,
        entries: &entries,
    })
}
