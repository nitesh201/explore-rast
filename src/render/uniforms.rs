//! CPU mirrors of the WGSL uniform structs in `src/shaders/`. Compiled natively so the
//! tests below can check each one against the WGSL struct of the same name.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use glam::Mat4;

use crate::{
    scene::camera::{FAR, NEAR},
    settings::{Lighting, LineArt, StrokeStyle, Stylization, View},
};

/// `View` as numbered in the WGSL (`VIEW_*` constants).
fn view_index(view: View) -> u32 {
    match view {
        View::Shaded => 0,
        View::Edges => 1,
        View::Depth => 2,
        View::Normals => 3,
    }
}

/// `LineStyle` in post.wgsl: `StrokeStyle` in shader units.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineStyle {
    /// x = width (px) · y = crease weight · z = calligraphy · w = nib angle (radians).
    pub shape: [f32; 4],
    /// x = dash (px, 0 = solid) · y = gap (px) · z = dash jitter · w unused.
    pub dash: [f32; 4],
    /// x = amplitude (px) · y = wavelength (px) · z = noise mix · w = noise seed.
    pub wobble: [f32; 4],
    /// Linear RGB; w unused.
    pub color: [f32; 4],
}

impl LineStyle {
    /// `frame` counts rendered frames; with `boil` set, it re-seeds the noise.
    pub fn new(style: &StrokeStyle, frame: u32) -> Self {
        let seed = match style.boil {
            0 => 0.0,
            boil => ((frame / boil) % 997) as f32,
        };
        let [r, g, b] = style.color;
        Self {
            shape: [
                style.width.max(0.0),
                style.crease_weight.max(0.0),
                style.calligraphy.clamp(0.0, 1.0),
                style.nib_angle.to_radians(),
            ],
            dash: [
                style.dash.max(0.0),
                style.gap.max(0.0),
                style.dash_jitter.clamp(0.0, 1.0),
                0.0,
            ],
            wobble: [
                style.wobble.max(0.0),
                style.wavelength.max(1.0),
                style.wobble_noise.clamp(0.0, 1.0),
                seed,
            ],
            color: [r, g, b, 1.0],
        }
    }
}

/// `SceneUniforms` in scene.wgsl; field meanings are documented there.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SceneUniforms {
    pub view_projection: [[f32; 4]; 4],
    pub model: [[f32; 4]; 4],
    pub color: [f32; 3],
    pub ambient: f32,
    pub light_direction: [f32; 3],
    pub light_intensity: f32,
    /// `Shading::index`.
    pub shading: u32,
    pub bands: u32,
    /// Rounds the size up to WGSL's 16-byte struct alignment; not in the WGSL.
    pub _padding: [u32; 2],
}

impl SceneUniforms {
    pub fn new(
        view_projection: Mat4,
        model: Mat4,
        color: [f32; 3],
        lighting: &Lighting,
        stylization: &Stylization,
    ) -> Self {
        Self {
            view_projection: view_projection.to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            color,
            ambient: lighting.ambient,
            light_direction: lighting.direction,
            light_intensity: lighting.intensity,
            shading: stylization.shading.index(),
            bands: stylization.bands.max(2),
            _padding: [0; 2],
        }
    }
}

/// `PostUniforms` in post.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PostUniforms {
    /// x = near, y = far clip plane.
    pub depth_range: [f32; 4],
    /// x, y = depth low, high · z, w = normal low, high.
    pub thresholds: [f32; 4],
    /// x = depth lines on · y = normal lines on · w = view (z unused).
    pub flags: [u32; 4],
    /// x = pixels searched around each pixel for a line to cover it.
    pub search: [u32; 4],
    pub style: LineStyle,
}

/// Search radius cap for screen lines: lines up to twice this wide draw fully.
pub const MAX_SEARCH: u32 = 8;

impl PostUniforms {
    pub fn new(line_art: &LineArt, style: &StrokeStyle, view: View, frame: u32) -> Self {
        let (depth, normals) = (line_art.depth, line_art.normals);
        // Coverage reaches half a width plus half a pixel of antialiasing.
        let radius = (style.max_width() * 0.5 + 0.5).ceil() as u32;
        Self {
            depth_range: [NEAR, FAR, 0.0, 0.0],
            thresholds: [depth.low, depth.high, normals.low, normals.high],
            flags: [
                u32::from(depth.enabled),
                u32::from(normals.enabled),
                0,
                view_index(view),
            ],
            search: [radius.min(MAX_SEARCH), 0, 0, 0],
            style: LineStyle::new(style, frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// Every `src/shaders/*.wgsl`, parsed and validated.
    fn shaders() -> Vec<(String, naga::Module)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders");
        let mut shaders = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "wgsl") {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let source = std::fs::read_to_string(&path).unwrap();
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
            shaders.push((name, module));
        }
        assert!(!shaders.is_empty(), "no shaders found in {dir}");
        shaders
    }

    /// Note: naga is more lenient than Chrome's WGSL compiler (Tint), so a shader that
    /// passes here can still fail in the browser; scripts/smoke.sh catches those.
    #[test]
    fn shaders_parse_and_validate() {
        shaders();
    }

    /// (Rust type name, size, [(field, offset)]) for a uniform struct.
    macro_rules! layout {
        ($ty:ident { $($field:ident),* $(,)? }) => {
            (
                stringify!($ty),
                size_of::<$ty>(),
                vec![$((stringify!($field), offset_of!($ty, $field))),*],
            )
        };
    }

    #[test]
    fn uniform_layouts_match_wgsl() {
        let rust = [
            layout!(SceneUniforms {
                view_projection,
                model,
                color,
                ambient,
                light_direction,
                light_intensity,
                shading,
                bands,
            }),
            layout!(PostUniforms {
                depth_range,
                thresholds,
                flags,
                search,
                style,
            }),
            layout!(LineStyle {
                shape,
                dash,
                wobble,
                color,
            }),
        ];
        let shaders = shaders();
        for (name, size, fields) in rust {
            let mut found = false;
            for (file, module) in &shaders {
                for (_, ty) in module.types.iter() {
                    let naga::TypeInner::Struct { members, span } = &ty.inner else {
                        continue;
                    };
                    if ty.name.as_deref() != Some(name) {
                        continue;
                    }
                    found = true;
                    let wgsl: Vec<_> = members
                        .iter()
                        .map(|m| (m.name.as_deref().unwrap_or("?"), m.offset as usize))
                        .collect();
                    assert_eq!(wgsl, fields, "{name} fields/offsets in {file} vs Rust");
                    assert_eq!(*span as usize, size, "{name} size in {file} vs Rust");
                }
            }
            assert!(found, "no WGSL struct named {name}");
        }
    }

    /// Default settings draw plain 1-pixel lines, as Canny did before styling: the
    /// one-pixel search finds only the pixel itself, and every effect is off.
    #[test]
    fn default_style_draws_plain_lines() {
        let settings = crate::settings::Settings::default();
        let post = PostUniforms::new(
            &settings.line_art,
            &settings.stroke_style,
            settings.debug.view,
            123,
        );
        assert_eq!(post.search[0], 1);
        let style = post.style;
        assert_eq!(style.shape[0], 1.0);
        assert_eq!(style.shape[1], 1.0);
        assert_eq!(style.shape[2], 0.0, "calligraphy");
        assert_eq!(style.dash[0], 0.0, "solid");
        assert_eq!(style.wobble[0], 0.0, "wobble");
        assert_eq!(style.wobble[3], 0.0, "still noise");
        assert_eq!(style.color, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn view_constants_match_wgsl() {
        for (file, module) in shaders() {
            for (_, constant) in module.constants.iter() {
                let Some(name) = constant
                    .name
                    .as_deref()
                    .and_then(|n| n.strip_prefix("VIEW_"))
                else {
                    continue;
                };
                let naga::Expression::Literal(naga::Literal::U32(value)) =
                    module.global_expressions[constant.init]
                else {
                    panic!("VIEW_{name} in {file} is not a u32 literal");
                };
                let view = View::ALL
                    .into_iter()
                    .find(|v| v.name().eq_ignore_ascii_case(name))
                    .unwrap_or_else(|| panic!("VIEW_{name} in {file} names no View"));
                assert_eq!(view_index(view), value, "VIEW_{name} in {file}");
            }
        }
    }

    #[test]
    fn shading_constants_match_wgsl() {
        use crate::settings::Shading;
        let shaders = shaders();
        let (_, module) = shaders
            .iter()
            .find(|(file, _)| file == "scene.wgsl")
            .expect("scene.wgsl");
        let wgsl: Vec<(String, u32)> = module
            .constants
            .iter()
            .filter_map(|(_, constant)| {
                let name = constant.name.as_deref()?.strip_prefix("SHADING_")?;
                let naga::Expression::Literal(naga::Literal::U32(value)) =
                    module.global_expressions[constant.init]
                else {
                    panic!("SHADING_{name} is not a u32 literal");
                };
                Some((name.to_lowercase(), value))
            })
            .collect();
        let rust: Vec<(String, u32)> = Shading::ALL
            .iter()
            .map(|s| (s.name().to_owned(), s.index()))
            .collect();
        assert_eq!(wgsl, rust, "SHADING_* constants in scene.wgsl vs Shading");
        for (i, shading) in Shading::ALL.iter().enumerate() {
            assert_eq!(shading.index() as usize, i, "Shading::ALL order");
        }
    }
}
