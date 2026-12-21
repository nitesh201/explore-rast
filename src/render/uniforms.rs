//! CPU mirrors of the WGSL uniform structs in `src/shaders/`. Compiled natively so the
//! tests below can check each one against the WGSL struct of the same name.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use glam::Mat4;

use crate::{
    scene::camera::{FAR, NEAR},
    settings::{Lighting, LineArt, Stylization, View},
};

/// `SceneUniforms` in scene.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SceneUniforms {
    pub view_projection: [[f32; 4]; 4],
    pub model: [[f32; 4]; 4],
    /// rgb = surface color, a unused.
    pub color: [f32; 4],
    /// xyz = direction toward the light, w = intensity.
    pub light: [f32; 4],
    /// x = ambient.
    pub params: [f32; 4],
    /// x = cel shading on (1) or off (0), y = band count.
    pub shading: [u32; 4],
}

impl SceneUniforms {
    pub fn new(
        view_projection: Mat4,
        model: Mat4,
        color: [f32; 3],
        lighting: &Lighting,
        stylization: &Stylization,
    ) -> Self {
        let [x, y, z] = lighting.direction;
        Self {
            view_projection: view_projection.to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            color: [color[0], color[1], color[2], 1.0],
            light: [x, y, z, lighting.intensity],
            params: [lighting.ambient, 0.0, 0.0, 0.0],
            shading: [u32::from(stylization.cel), stylization.bands.max(2), 0, 0],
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
    /// x = depth lines on · y = normal lines on · w = view (`View` order).
    pub flags: [u32; 4],
}

impl PostUniforms {
    pub fn new(line_art: &LineArt, view: View) -> Self {
        let (depth, normals) = (line_art.depth, line_art.normals);
        let view = match view {
            View::Shaded => 0,
            View::Edges => 1,
            View::Depth => 2,
            View::Normals => 3,
        };
        Self {
            depth_range: [NEAR, FAR, 0.0, 0.0],
            thresholds: [depth.low, depth.high, normals.low, normals.high],
            flags: [
                u32::from(depth.enabled),
                u32::from(normals.enabled),
                0,
                view,
            ],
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
                light,
                params,
                shading,
            }),
            layout!(PostUniforms {
                depth_range,
                thresholds,
                flags,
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
}
