// Mirrors render::uniforms::SceneUniforms (a test checks the layout).
struct SceneUniforms {
    view_projection: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    light: vec4<f32>,  // xyz = direction toward light, w = intensity
    params: vec4<f32>, // x = ambient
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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // The UI allows a zero direction: keep it finite and let ambient light dominate.
    let direction = uniforms.light.xyz / max(length(uniforms.light.xyz), 0.0001);
    let diffuse = max(dot(normalize(in.normal), direction), 0.0);
    let linear_color = uniforms.color.rgb * in.color * (uniforms.params.x + diffuse * uniforms.light.w);
    return vec4(linear_color, 1.0);
}
