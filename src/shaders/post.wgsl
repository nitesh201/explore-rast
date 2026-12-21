// Screen-space passes after the scene, each a full-screen triangle:
//   fs_blur       depth -> linear depth, plus normals; Gaussian-smoothed    (Canny step 1)
//   fs_canny      gradient, non-maximum suppression, thresholds; once for
//                 depth and once for normals; also the edge tangent         (Canny steps 2-4)
//   fs_hysteresis keeps weak edges touching strong ones, per source          (Canny step 5)
//   fs_composite  styled screen lines over the shaded scene, or a debug view
// Every pass reads with textureLoad at its own pixel, so all targets share one size.

// Mirrors render::uniforms::PostUniforms (a test checks the layout).
struct PostUniforms {
    depth_range: vec4<f32>, // x = near, y = far
    thresholds: vec4<f32>,  // x, y = depth low, high · z, w = normal low, high
    flags: vec4<u32>,       // x = depth lines on · y = normal lines on · w = view
    search: vec4<u32>,      // x = pixels searched around each pixel for a line
    style: LineStyle,
};
@group(0) @binding(0) var<uniform> post: PostUniforms;
// Distinct bindings per texture (render::post::Target::binding); each pass's layout
// lists only the ones it reads.
@group(0) @binding(1) var scene_depth: texture_depth_2d;
@group(0) @binding(2) var linear_depth: texture_2d<f32>;
@group(0) @binding(3) var scene_color: texture_2d<f32>;
// Edge classes per source (r = depth, g = normals) and the edge tangent (ba).
@group(0) @binding(4) var edge_classes: texture_2d<f32>;
// World-space normal in xyz; w = 1 on geometry, 0 on background.
@group(0) @binding(5) var scene_normals: texture_2d<f32>;
@group(0) @binding(6) var smooth_normals: texture_2d<f32>;
// Kept lines per source (r = depth, g = normals; 0 or 1) and the edge tangent (ba).
@group(0) @binding(7) var kept_lines: texture_2d<f32>;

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

// An edge class (`kind`: 0, WEAK, or STRONG) and the gradient direction in radians.
struct Edge {
    kind: f32,
    direction: f32,
};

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

fn depth_edge(p: vec2<i32>) -> Edge {
    let g = depth_gradient(p);
    let m = length(g) / max(depth_at(p), 1e-4);
    let direction = atan2(g.y, g.x);
    if m < post.thresholds.x {
        return Edge(0.0, direction); // Skip the neighbour work for most pixels.
    }
    let step = step_along(direction);
    let kind = classify(
        m,
        depth_magnitude(p + step),
        depth_magnitude(p - step),
        post.thresholds.x,
        post.thresholds.y,
    );
    return Edge(kind, direction);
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

fn normal_edge(p: vec2<i32>) -> Edge {
    let g = normal_gradient(p);
    if g.magnitude < post.thresholds.z {
        return Edge(0.0, g.direction);
    }
    let step = step_along(g.direction);
    let kind = classify(
        g.magnitude,
        normal_gradient(p + step).magnitude,
        normal_gradient(p - step).magnitude,
        post.thresholds.z,
        post.thresholds.w,
    );
    return Edge(kind, g.direction);
}

// Unit direction along an edge, across the gradient. Its sign is arbitrary (normal
// gradients are only defined up to sign), so it is made to point right (x >= 0), which
// keeps dash patterns aligned between neighbouring pixels except near vertical lines.
fn edge_tangent(direction: f32) -> vec2<f32> {
    let t = vec2(-sin(direction), cos(direction));
    return select(t, -t, t.x < 0.0 || (t.x == 0.0 && t.y < 0.0));
}

// rg = class per source (depth, normals) · ba = tangent of the depth edge if there is
// one, else of the normal edge.
@fragment
fn fs_canny(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(frag.xy);
    var depth = Edge(0.0, 0.0);
    var normal = Edge(0.0, 0.0);
    if post.flags.x == 1u {
        depth = depth_edge(p);
    }
    if post.flags.y == 1u {
        normal = normal_edge(p);
    }
    let direction = select(normal.direction, depth.direction, depth.kind > 0.0);
    return vec4(depth.kind, normal.kind, edge_tangent(direction));
}

// --- Hysteresis -----------------------------------------------------------------------

fn edges_at(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(edge_classes, clamp_to(p, textureDimensions(edge_classes)), 0);
}

// Step 5: hysteresis, per source. Strong edges stay; weak ones stay only when touching a
// strong one. A single pass, so weak chains propagate one pixel from a strong edge, not
// along their full length; iterating would need ping-pong passes.
// rg = kept per source (0 or 1) · ba = the edge tangent, passed through.
@fragment
fn fs_hysteresis(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(frag.xy);
    let e = edges_at(p);
    var strong_near = e.rg > vec2(0.75);
    let weak = (e.rg > vec2(0.25)) & !strong_near;
    if any(weak) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                strong_near |= edges_at(p + vec2(x, y)).rg > vec2(0.75);
            }
        }
    }
    let kept = (e.rg > vec2(0.75)) | (weak & strong_near);
    return vec4(select(vec2(0.0), vec2(1.0), kept), e.ba);
}

// --- Line style -----------------------------------------------------------------------

// Mirrors render::uniforms::LineStyle (a test checks the layout).
struct LineStyle {
    shape: vec4<f32>,  // x = width (px) · y = crease weight · z = calligraphy · w = nib angle
    dash: vec4<f32>,   // x = dash (px, 0 = solid) · y = gap (px) · z = jitter
    wobble: vec4<f32>, // x = amplitude (px) · y = wavelength (px) · z = noise mix · w = seed
    color: vec4<f32>,  // linear RGB
};

const TAU: f32 = 6.28318531;

// PCG hash: well mixed, and integer-only, so it is the same on every GPU.
fn hash(n: u32) -> u32 {
    let state = n * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// Uniform in [0, 1) for an integer lattice point.
fn hash_unit(n: i32, salt: u32) -> f32 {
    return f32(hash(bitcast<u32>(n) ^ hash(salt)) >> 8u) / 16777216.0;
}

fn hash_unit2(p: vec2<i32>, salt: u32) -> f32 {
    return hash_unit(p.x, hash(bitcast<u32>(p.y) ^ salt));
}

// Smooth value noise in [-1, 1].
fn noise2(p: vec2<f32>, salt: u32) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let t = f * f * (3.0 - 2.0 * f);
    let bottom = mix(hash_unit2(i, salt), hash_unit2(i + vec2(1, 0), salt), t.x);
    let top = mix(hash_unit2(i + vec2(0, 1), salt), hash_unit2(i + vec2(1, 1), salt), t.x);
    return mix(bottom, top, t.y) * 2.0 - 1.0;
}

fn seed_salt(style: LineStyle) -> u32 {
    return u32(style.wobble.w);
}

// Width multiplier for a line running along `tangent` (unit, screen pixels, y down):
// lines along the nib are thinnest, as with a broad pen.
fn nib_factor(style: LineStyle, tangent: vec2<f32>) -> f32 {
    let nib = vec2(cos(style.shape.w), -sin(style.shape.w));
    let across = abs(tangent.x * nib.y - tangent.y * nib.x);
    return mix(1.0, 0.15 + 0.85 * across, style.shape.z);
}

// Whether arc length `s` (px) falls in a dash. `phase` (in periods) shifts the pattern;
// jitter shortens each dash by a random amount.
fn dash_on(style: LineStyle, s: f32, phase: f32) -> bool {
    let dash = style.dash.x;
    if dash <= 0.0 {
        return true;
    }
    let period = dash + style.dash.y;
    let u = s / period + phase;
    let index = i32(floor(u));
    let length = dash * (1.0 - style.dash.z * hash_unit(index, seed_salt(style) + 5u));
    return fract(u) * period < length;
}

// Antialiased coverage of a pixel `distance` px from a line of `width` px.
fn line_coverage(distance: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width * 0.5 - 0.5, width * 0.5 + 0.5, distance);
}

// --- Composite -----------------------------------------------------------------------

fn lines_at(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(kept_lines, clamp_to(p, textureDimensions(kept_lines)), 0);
}

// Sideways displacement (px) applied before looking for lines, so lines wave: rows are
// displaced vertically by their x and columns horizontally by their y.
fn screen_wobble(q: vec2<f32>) -> vec2<f32> {
    let style = post.style;
    let amplitude = style.wobble.x;
    if amplitude <= 0.0 {
        return vec2(0.0);
    }
    let x = q / style.wobble.y;
    let sine = vec2(sin(TAU * x.y), sin(TAU * x.x + 1.7));
    let salt = seed_salt(style);
    let noise = vec2(noise2(x * 2.0, salt + 31u), noise2(x * 2.0, salt + 67u));
    return amplitude * mix(sine, noise, style.wobble.z);
}

// Coverage of pixel `p` by styled screen lines: the most any kept line pixel within the
// search radius gives it. Each line pixel draws a disc as wide as its line, so width,
// nib angle, and source weight are per line pixel. Dashes use the position along the
// line pixel's tangent as arc length, which is only coherent along straight edges.
fn screen_lines(p: vec2<i32>) -> f32 {
    let style = post.style;
    let center = vec2<f32>(p) + 0.5;
    let q = center + screen_wobble(center);
    let origin = vec2<i32>(floor(q));
    let radius = i32(post.search.x);
    var coverage = 0.0;
    for (var y = -radius; y <= radius; y++) {
        for (var x = -radius; x <= radius; x++) {
            let at = origin + vec2(x, y);
            let line = lines_at(at);
            if !any(line.rg > vec2(0.5)) {
                continue;
            }
            let tangent = line.ba;
            // Depth lines are silhouettes; normal lines alone are creases.
            let weight = select(style.shape.y, 1.0, line.r > 0.5);
            let width = style.shape.x * weight * nib_factor(style, tangent);
            var c = line_coverage(distance(q, vec2<f32>(at) + 0.5), width);
            if !dash_on(style, dot(q, tangent), 0.0) {
                c = 0.0;
            }
            coverage = max(coverage, c);
        }
    }
    return coverage;
}

@fragment
fn fs_composite(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(frag.xy);
    let view = post.flags.w;
    if view == VIEW_EDGES {
        // Depth lines red, normal lines cyan (both: white); dropped weak edges gray.
        let kept = lines_at(p).rg > vec2(0.5);
        let dropped = any(edges_at(p).rg > vec2(0.25)) && !any(kept);
        let color = vec3(select(0.0, 1.0, kept.x), vec2(select(0.0, 1.0, kept.y)));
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
    let color = textureLoad(scene_color, p, 0).rgb;
    return vec4(mix(color, post.style.color.rgb, screen_lines(p)), 1.0);
}
