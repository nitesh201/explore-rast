// Mirrors render::uniforms::SceneUniforms (a test checks the layout).
struct SceneUniforms {
    view_projection: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    light: vec4<f32>,  // xyz = direction toward light, w = intensity
    params: vec4<f32>, // x = ambient
    shading: vec4<u32>, // x = cel shading on (1) or off (0), y = band count (>= 2)
};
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

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    let normal = normalize(in.normal);
    // The UI allows a zero direction: keep it finite and let ambient light dominate.
    let direction = uniforms.light.xyz / max(length(uniforms.light.xyz), 0.0001);
    let diffuse = max(dot(normal, direction), 0.0);
    let ambient = uniforms.params.x;
    var out: FragmentOutput;
    out.normal = vec4(normal, 1.0);
    if uniforms.shading.x == 1u {
        // Cel shading: snap light to evenly spaced bands from unlit (0) to fully lit (1).
        // Monochrome: surface colors are ignored.
        let bands = f32(uniforms.shading.y);
        let lit = clamp(diffuse * uniforms.light.w, 0.0, 1.0);
        let band = min(floor(lit * bands), bands - 1.0) / (bands - 1.0);
        out.color = vec4(vec3(ambient + (1.0 - ambient) * band), 1.0);
    } else {
        let lighting = ambient + diffuse * uniforms.light.w;
        out.color = vec4(uniforms.color.rgb * in.color * lighting, 1.0);
    }
    return out;
}
