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
    pub line_art: LineArt,
    pub stroke_style: StrokeStyle,
    pub debug: Debug,
}

impl Settings {
    /// The color the scene is cleared to: the background, gray under a monochrome
    /// shading mode (linear-light luminance, Rec. 709 weights).
    pub fn clear_color(&self) -> [f32; 3] {
        let [r, g, b] = self.look.background;
        if self.stylization.shading.monochrome() {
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

/// How surfaces are shaded.
pub struct Stylization {
    pub shading: Shading,
    /// Cel shading: number of light levels, from unlit to fully lit (at least 2).
    pub bands: u32,
}

impl Default for Stylization {
    fn default() -> Self {
        Self {
            shading: Shading::Cel,
            bands: 3,
        }
    }
}

/// The scene shader's lighting model. Adding one: a variant here (and in `ALL`), a
/// `SHADING_<NAME>` constant equal to its `index` in scene.wgsl, and a case in
/// `fs_main`. A test checks that the constants and indices agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shading {
    /// Diffuse light and ambient, times the surface color.
    Lambert,
    /// Monochrome cel shading: diffuse light snapped to bands, surface colors ignored.
    Cel,
}

impl Shading {
    pub const ALL: [Shading; 2] = [Shading::Lambert, Shading::Cel];

    /// URL and UI name; the WGSL constant is `SHADING_` and this in upper case.
    pub fn name(self) -> &'static str {
        match self {
            Shading::Lambert => "lambert",
            Shading::Cel => "cel",
        }
    }

    /// The value the shader receives in `SceneUniforms::shading`.
    pub fn index(self) -> u32 {
        self as u32
    }

    /// Surface colors are ignored, so the background turns gray to match.
    pub fn monochrome(self) -> bool {
        self == Shading::Cel
    }
}

/// Line art from Canny edge detection, run separately on depth and on normals.
pub struct LineArt {
    /// Silhouettes and gaps. Thresholds are the depth change per pixel divided by
    /// distance, so they suit near and far geometry alike.
    pub depth: EdgeSettings,
    /// Creases, where depth is continuous. Thresholds are the change of the unit
    /// normal per pixel.
    pub normals: EdgeSettings,
}

impl Default for LineArt {
    fn default() -> Self {
        Self {
            // A 2-unit step seen from the default orbit distance (~55) peaks near 0.014.
            depth: EdgeSettings {
                enabled: true,
                low: 0.005,
                high: 0.01,
            },
            // A 90° crease peaks near 0.5 after blurring; curved props stay far below.
            normals: EdgeSettings {
                enabled: true,
                low: 0.1,
                high: 0.25,
            },
        }
    }
}

/// One Canny detector: on/off and its hysteresis thresholds (weak ≥ low, strong ≥ high).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSettings {
    pub enabled: bool,
    pub low: f32,
    pub high: f32,
}

/// How line art is drawn. The defaults draw plain 1-pixel lines; each effect is
/// off at 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    /// Line width in pixels.
    pub width: f32,
    /// Width of crease (and normal-edge) lines relative to silhouettes.
    pub crease_weight: f32,
    /// 0..1: how much width depends on direction, as with a broad nib.
    pub calligraphy: f32,
    /// Nib angle in degrees: lines along it are thinnest.
    pub nib_angle: f32,
    /// Dash length in pixels; 0 draws solid lines.
    pub dash: f32,
    /// Gap between dashes in pixels.
    pub gap: f32,
    /// 0..1: random shortening of each dash.
    pub dash_jitter: f32,
    /// Sideways displacement in pixels.
    pub wobble: f32,
    /// Wavelength of the displacement in pixels.
    pub wavelength: f32,
    /// 0..1: from a regular sine (0) to smooth noise (1).
    pub wobble_noise: f32,
    /// Re-seeds the noise every this many frames; 0 keeps it still.
    pub boil: u32,
    /// Linear RGB.
    pub color: [f32; 3],
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            crease_weight: 1.0,
            calligraphy: 0.0,
            nib_angle: 45.0,
            dash: 0.0,
            gap: 6.0,
            dash_jitter: 0.0,
            wobble: 0.0,
            wavelength: 40.0,
            wobble_noise: 0.0,
            boil: 0,
            color: [0.0; 3],
        }
    }
}

impl StrokeStyle {
    /// Widest line any source can draw, in pixels.
    pub fn max_width(&self) -> f32 {
        self.width * self.crease_weight.max(1.0)
    }
}

#[derive(Default)]
pub struct Debug {
    pub view: View,
}

/// What the final image shows; the views other than `Shaded` help tune line art.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    Shaded,
    /// Kept lines (depth red, normals cyan, both white); dropped weak edges gray.
    Edges,
    /// Blurred linear depth, log-scaled.
    Depth,
    /// Blurred world-space normals as RGB.
    Normals,
}

impl View {
    pub const ALL: [View; 4] = [View::Shaded, View::Edges, View::Depth, View::Normals];

    /// URL and UI name.
    pub fn name(self) -> &'static str {
        match self {
            View::Shaded => "shaded",
            View::Edges => "edges",
            View::Depth => "depth",
            View::Normals => "normals",
        }
    }
}
