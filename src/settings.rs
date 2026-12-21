//! Every runtime tunable, grouped by what it affects. Defaults are the startup values;
//! URL parameters (`config`) and the UI panels (`ui::panels`) change them.
//!
//! Adding a tunable: add the field and its default here, a widget in the group's
//! panel, and, if a shader reads it, a field in the uniform struct in
//! `render::uniforms` and the WGSL struct of the same name (a test checks they agree).
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[derive(Default)]
pub struct Settings {
    pub lighting: Lighting,
    pub look: Look,
    pub stylization: Stylization,
}

impl Settings {
    /// The color the scene is cleared to: the background, gray under monochrome
    /// cel shading (linear-light luminance, Rec. 709 weights).
    pub fn clear_color(&self) -> [f32; 3] {
        let [r, g, b] = self.look.background;
        if self.stylization.cel {
            [0.2126 * r + 0.7152 * g + 0.0722 * b; 3]
        } else {
            [r, g, b]
        }
    }
}

pub struct Lighting {
    /// Direction toward the light; any length (zero leaves only ambient).
    pub direction: [f32; 3],
    pub intensity: f32,
    /// Light reaching surfaces facing away from the light.
    pub ambient: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            direction: [0.5, 1.0, 0.3],
            intensity: 1.0,
            ambient: 0.15,
        }
    }
}

/// Surface and background colors, in linear RGB.
pub struct Look {
    pub wall_color: [f32; 3],
    pub floor_color: [f32; 3],
    pub background: [f32; 3],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            wall_color: [0.85, 0.35, 0.16],
            floor_color: [0.3, 0.36, 0.42],
            background: [0.035, 0.05, 0.08],
        }
    }
}

/// Non-photorealistic shading.
pub struct Stylization {
    /// Monochrome cel shading: lighting snapped to bands, surface colors ignored.
    pub cel: bool,
    /// Number of light levels, from unlit to fully lit (at least 2).
    pub bands: u32,
}

impl Default for Stylization {
    fn default() -> Self {
        Self {
            cel: true,
            bands: 3,
        }
    }
}
