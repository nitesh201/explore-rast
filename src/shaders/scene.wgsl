// Mirrors render::uniforms::SceneUniforms (a test checks the layout). A scalar after a
// vec3 fills the vec3's fourth slot; the test catches orderings that would pad.
struct SceneUniforms {
    view_projection: mat4x4<f32>,
    model: mat4x4<f32>,
    // Linear RGB, multiplied by the vertex color.
    color: vec3<f32>,
    // Light reaching surfaces facing away from the light.
    ambient: f32,
    // Toward the light; any length, including zero.
    light_direction: vec3<f32>,
    light_intensity: f32,
    // One of the SHADING_* constants.
    shading: u32,
    // Cel shading: light levels from unlit to fully lit (>= 2).
    bands: u32,
};

// Lighting models: settings::Shading::index (a test checks they agree).
const SHADING_LAMBERT: u32 = 0u;
const SHADING_CEL: u32 = 1u;
@group(0) @binding(0) var<uniform> uniforms: SceneUniforms;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
) -> VertexOutput {
    var out: VertexOutput;
    out.color = color;
    out.position = uniforms.view_projection * uniforms.model * vec4(position, 1.0);
    // Models only rotate/translate; nonuniform scaling would need a normal matrix.
    out.normal = (uniforms.model * vec4(normal, 0.0)).xyz;
    return out;
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    // World-space normal for edge detection; w = 1 marks geometry (background is 0).
    @location(1) normal: vec4<f32>,
};

// Diffuse light and ambient, times the surface color.
fn lambert(surface: vec3<f32>, diffuse: f32) -> vec3<f32> {
    return surface * (uniforms.ambient + diffuse * uniforms.light_intensity);
}

// Monochrome cel shading: light snapped to evenly spaced bands from unlit (0) to fully
// lit (1). Surface colors are ignored.
fn cel(diffuse: f32) -> vec3<f32> {
    let bands = f32(uniforms.bands);
    let lit = clamp(diffuse * uniforms.light_intensity, 0.0, 1.0);
    let band = min(floor(lit * bands), bands - 1.0) / (bands - 1.0);
    return vec3(uniforms.ambient + (1.0 - uniforms.ambient) * band);
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    let normal = normalize(in.normal);
    // The UI allows a zero direction: keep it finite and let ambient light dominate.
    let direction =
        uniforms.light_direction / max(length(uniforms.light_direction), 0.0001);
    let diffuse = max(dot(normal, direction), 0.0);
    var out: FragmentOutput;
    out.normal = vec4(normal, 1.0);
    // Every pixel takes the same case (the mode is uniform), so cases may use
    // derivatives such as fwidth or textureSample.
    switch uniforms.shading {
        case SHADING_CEL: {
            out.color = vec4(cel(diffuse), 1.0);
        }
        case SHADING_LAMBERT, default: {
            out.color = vec4(lambert(uniforms.color * in.color, diffuse), 1.0);
        }
    }
    return out;
}
