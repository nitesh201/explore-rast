// Screen-space passes after the scene, each a full-screen triangle:
//   fs_blur      depth -> linear depth, plus normals; Gaussian-smoothed     (Canny step 1)
//   fs_canny     gradient, non-maximum suppression, thresholds; once for
//                depth and once for normals                                 (Canny steps 2-4)
//   fs_composite hysteresis per source, then lines over the shaded scene    (Canny step 5)
// Every pass reads with textureLoad at its own pixel, so all targets share one size.

// Mirrors render::uniforms::PostUniforms (a test checks the layout).
struct PostUniforms {
    depth_range: vec4<f32>, // x = near, y = far
    thresholds: vec4<f32>,  // x, y = depth low, high · z, w = normal low, high
    flags: vec4<u32>,       // x = depth lines on (1) · y = normal lines on (1) · w = view
};
@group(0) @binding(0) var<uniform> post: PostUniforms;
// Distinct bindings per texture (render::post::Target::binding); each pass's layout
// lists only the ones it reads.
@group(0) @binding(1) var scene_depth: texture_depth_2d;
@group(0) @binding(2) var linear_depth: texture_2d<f32>;
@group(0) @binding(3) var scene_color: texture_2d<f32>;
// Edge classes per source: r = depth, g = normals.
@group(0) @binding(4) var edge_classes: texture_2d<f32>;
// World-space normal in xyz; w = 1 on geometry, 0 on background.
@group(0) @binding(5) var scene_normals: texture_2d<f32>;
@group(0) @binding(6) var smooth_normals: texture_2d<f32>;

const PI: f32 = 3.14159265;
// Edge classes written by fs_canny (Rg8Unorm).
const WEAK: f32 = 0.5;
const STRONG: f32 = 1.0;
// settings::View as numbered in render::uniforms.
const VIEW_EDGES: u32 = 1u;
const VIEW_DEPTH: u32 = 2u;
const VIEW_NORMALS: u32 = 3u;

@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // (0,0), (2,0), (0,2) in UV: one triangle that covers the screen.
    let uv = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn clamp_to(p: vec2<i32>, size: vec2<u32>) -> vec2<i32> {
    return clamp(p, vec2(0), vec2<i32>(size) - 1);
}

// Must match scene::linear_depth.
fn linearize(depth: f32) -> f32 {
    let near = post.depth_range.x;
    let far = post.depth_range.y;
    return near * far / (far - depth * (far - near));
}

struct Smoothed {
    @location(0) depth: f32,
    @location(1) normal: vec4<f32>,
};

// Step 1: noise reduction. The inputs are noise-free, but smoothing gives the gradient
// a single peak across each discontinuity for non-maximum suppression to keep.
@fragment
fn fs_blur(@builtin(position) frag: vec4<f32>) -> Smoothed {
    let size = textureDimensions(scene_depth);
    let center = vec2<i32>(frag.xy);
    // 5x5 binomial kernel, a close fit to a Gaussian with sigma = 1.
    var weights = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    var out: Smoothed;
    out.depth = 0.0;
    out.normal = vec4(0.0);
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let p = clamp_to(center + vec2(x, y), size);
            let w = weights[x + 2] * weights[y + 2] / 256.0;
            out.depth += w * linearize(textureLoad(scene_depth, p, 0));
            // Left unnormalized: averaging across a crease shortens the vector, which
            // is fine, since only differences matter downstream.
            out.normal += w * textureLoad(scene_normals, p, 0);
        }
    }
    return out;
}

// Steps 3-4, shared: non-maximum suppression along the rounded gradient direction
// (0/45/90/135 degrees), then the double threshold. `ahead`/`behind` are the gradient
// magnitudes one pixel either way along `direction`, as returned by `step_along`.
// Ties keep exactly one side, and smooth ramps (a receding floor) are suppressed.
fn step_along(direction: f32) -> vec2<i32> {
    let sector = ((i32(round(direction / (PI / 4.0))) % 4) + 4) % 4;
    var steps = array<vec2<i32>, 4>(vec2(1, 0), vec2(1, 1), vec2(0, 1), vec2(-1, 1));
    return steps[sector];
}

fn classify(m: f32, ahead: f32, behind: f32, low: f32, high: f32) -> f32 {
    if m < low || m < ahead || m <= behind {
        return 0.0;
    }
    return select(WEAK, STRONG, m >= high);
}

// --- Depth ---------------------------------------------------------------------------

fn depth_at(p: vec2<i32>) -> f32 {
    return textureLoad(linear_depth, clamp_to(p, textureDimensions(linear_depth)), 0).r;
}

// Step 2: Sobel gradient in distance per pixel (+y is down the screen).
fn depth_gradient(p: vec2<i32>) -> vec2<f32> {
    let tl = depth_at(p + vec2(-1, -1));
    let t = depth_at(p + vec2(0, -1));
    let tr = depth_at(p + vec2(1, -1));
    let l = depth_at(p + vec2(-1, 0));
    let r = depth_at(p + vec2(1, 0));
    let bl = depth_at(p + vec2(-1, 1));
    let b = depth_at(p + vec2(0, 1));
    let br = depth_at(p + vec2(1, 1));
    let gx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
    let gy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
    // The kernels sum to 8x a one-pixel difference.
    return vec2(gx, gy) / 8.0;
}

// Relative to distance, so one threshold suits near and far geometry alike.
fn depth_magnitude(p: vec2<i32>) -> f32 {
    return length(depth_gradient(p)) / max(depth_at(p), 1e-4);
}

fn depth_edge(p: vec2<i32>) -> f32 {
    let g = depth_gradient(p);
    let m = length(g) / max(depth_at(p), 1e-4);
    if m < post.thresholds.x {
        return 0.0; // Skip the neighbour work for most pixels.
    }
    let step = step_along(atan2(g.y, g.x));
    return classify(
        m,
        depth_magnitude(p + step),
        depth_magnitude(p - step),
        post.thresholds.x,
        post.thresholds.y,
    );
}

// --- Normals -------------------------------------------------------------------------

fn normal_at(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(smooth_normals, clamp_to(p, textureDimensions(smooth_normals)), 0).xyz;
}

// Step 2 for a 3-channel image (Di Zenzo): Sobel per channel, summed into a structure
// tensor whose largest eigenvalue and eigenvector give the strength and direction of
// the steepest change across all channels together.
struct Gradient {
    magnitude: f32,
    direction: f32,
};

fn normal_gradient(p: vec2<i32>) -> Gradient {
    let tl = normal_at(p + vec2(-1, -1));
    let t = normal_at(p + vec2(0, -1));
    let tr = normal_at(p + vec2(1, -1));
    let l = normal_at(p + vec2(-1, 0));
    let r = normal_at(p + vec2(1, 0));
    let bl = normal_at(p + vec2(-1, 1));
    let b = normal_at(p + vec2(0, 1));
    let br = normal_at(p + vec2(1, 1));
    let gx = ((tr + 2.0 * r + br) - (tl + 2.0 * l + bl)) / 8.0;
    let gy = ((bl + 2.0 * b + br) - (tl + 2.0 * t + tr)) / 8.0;
    let jxx = dot(gx, gx);
    let jyy = dot(gy, gy);
    let jxy = dot(gx, gy);
    let lambda = 0.5 * (jxx + jyy + sqrt((jxx - jyy) * (jxx - jyy) + 4.0 * jxy * jxy));
    return Gradient(sqrt(lambda), 0.5 * atan2(2.0 * jxy, jxx - jyy));
}

fn normal_edge(p: vec2<i32>) -> f32 {
    let g = normal_gradient(p);
    if g.magnitude < post.thresholds.z {
        return 0.0;
    }
    let step = step_along(g.direction);
    return classify(
        g.magnitude,
        normal_gradient(p + step).magnitude,
        normal_gradient(p - step).magnitude,
        post.thresholds.z,
        post.thresholds.w,
    );
}

@fragment
fn fs_canny(@builtin(position) frag: vec4<f32>) -> @location(0) vec2<f32> {
    let p = vec2<i32>(frag.xy);
    var edges = vec2(0.0);
    if post.flags.x == 1u {
        edges.x = depth_edge(p);
    }
    if post.flags.y == 1u {
        edges.y = normal_edge(p);
    }
    return edges;
}

// --- Composite -----------------------------------------------------------------------

fn edges_at(p: vec2<i32>) -> vec2<f32> {
    return textureLoad(edge_classes, clamp_to(p, textureDimensions(edge_classes)), 0).rg;
}

// Step 5: hysteresis, per source. Strong edges stay; weak ones stay only when touching a
// strong one. A single pass, so weak chains propagate one pixel from a strong edge, not
// along their full length; iterating would need ping-pong passes.
fn lines_at(p: vec2<i32>) -> vec2<bool> {
    let e = edges_at(p);
    var strong_near = e > vec2(0.75);
    let weak = (e > vec2(0.25)) & !strong_near;
    if any(weak) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                strong_near |= edges_at(p + vec2(x, y)) > vec2(0.75);
            }
        }
    }
    return (e > vec2(0.75)) | (weak & strong_near);
}

@fragment
fn fs_composite(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(frag.xy);
    let view = post.flags.w;
    if view == VIEW_EDGES {
        // Depth lines red, normal lines cyan (both: white); dropped weak edges gray.
        let lines = lines_at(p);
        let dropped = any(edges_at(p) > vec2(0.25)) && !any(lines);
        let color = vec3(select(0.0, 1.0, lines.x), vec2(select(0.0, 1.0, lines.y)));
        return vec4(select(color, vec3(0.3), dropped), 1.0);
    }
    if view == VIEW_DEPTH {
        let near = post.depth_range.x;
        let far = post.depth_range.y;
        let shade = log(depth_at(p) / near) / log(far / near);
        return vec4(vec3(1.0 - shade), 1.0);
    }
    if view == VIEW_NORMALS {
        let normal = textureLoad(smooth_normals, p, 0);
        return vec4(select(vec3(0.0), normal.xyz * 0.5 + 0.5, normal.w > 0.5), 1.0);
    }
    var color = textureLoad(scene_color, p, 0).rgb;
    if any(lines_at(p)) {
        color = vec3(0.0);
    }
    return vec4(color, 1.0);
}
