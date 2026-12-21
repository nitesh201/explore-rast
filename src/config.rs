//! Run configuration from the page URL, e.g. `?seed=7&mode=walk&props=10&ambient=0.3`.
//!
//! Only a chosen subset of the state is configurable; extend `apply_query` and
//! `to_query` together when a new tunable is worth reproducing from a link. Unknown
//! keys and bad values produce warnings and are otherwise ignored.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use crate::{
    scene::Stage,
    settings::{EdgeSettings, Settings, Shading, View},
    world::props::DEFAULT_PROPS,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Edit,
    Walk,
}

/// State that only matters when the app starts.
#[derive(Debug, PartialEq)]
pub struct StartOptions {
    pub stage: Stage,
    pub seed: u32,
    pub mode: Mode,
    pub props: usize,
    /// Scatter props from this seed instead of the layout seed.
    pub prop_seed: Option<u32>,
}

impl Default for StartOptions {
    fn default() -> Self {
        Self {
            stage: Stage::Dungeon,
            seed: 1,
            mode: Mode::Edit,
            props: DEFAULT_PROPS,
            prop_seed: None,
        }
    }
}

/// Applies `key=value` pairs from `query` (with or without a leading `?`).
/// Returns one warning per pair that was not applied.
pub fn apply_query(query: &str, settings: &mut Settings, start: &mut StartOptions) -> Vec<String> {
    let mut warnings = Vec::new();
    for pair in query.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let applied = match key {
            "stage" => set(
                &mut start.stage,
                Stage::ALL.into_iter().find(|s| s.name() == value),
            ),
            "seed" => set(&mut start.seed, value.parse().ok()),
            "mode" => set(
                &mut start.mode,
                match value {
                    "edit" => Some(Mode::Edit),
                    "walk" => Some(Mode::Walk),
                    _ => None,
                },
            ),
            "props" => set(&mut start.props, value.parse().ok()),
            "prop_seed" => set(&mut start.prop_seed, value.parse().ok().map(Some)),
            "light" => set(&mut settings.lighting.direction, floats(value)),
            "shading" => set(
                &mut settings.stylization.shading,
                Shading::ALL.into_iter().find(|s| s.name() == value),
            ),
            "bands" => set(
                &mut settings.stylization.bands,
                value.parse().ok().filter(|&b| b >= 2),
            ),
            "depth_edges" => {
                let edges = edges(value, settings.line_art.depth);
                set(&mut settings.line_art.depth, edges)
            }
            "normal_edges" => {
                let edges = edges(value, settings.line_art.normals);
                set(&mut settings.line_art.normals, edges)
            }
            "width" => set(
                &mut settings.stroke_style.width,
                float(value).filter(|&w| w > 0.0),
            ),
            "crease_weight" => set(&mut settings.stroke_style.crease_weight, unsigned(value)),
            "calligraphy" => match floats_upto::<2>(value) {
                Some((amount, rest)) if (0.0..=1.0).contains(&amount) => {
                    let style = &mut settings.stroke_style;
                    style.calligraphy = amount;
                    if let Some(nib) = rest[0] {
                        style.nib_angle = nib;
                    }
                    true
                }
                _ => false,
            },
            "dash" => {
                let style = &mut settings.stroke_style;
                if value == "off" {
                    style.dash = 0.0;
                    true
                } else if let Some([dash, gap]) =
                    floats(value).filter(|v: &[f32; 2]| v.iter().all(|&x| x >= 0.0))
                {
                    style.dash = dash;
                    style.gap = gap;
                    true
                } else {
                    false
                }
            }
            "jitter" => set(&mut settings.stroke_style.dash_jitter, unit(value)),
            "wobble" => match floats_upto::<3>(value) {
                Some((amplitude, rest))
                    if amplitude >= 0.0
                        && rest[0].is_none_or(|w| w >= 1.0)
                        && rest[1].is_none_or(|n| (0.0..=1.0).contains(&n)) =>
                {
                    let style = &mut settings.stroke_style;
                    style.wobble = amplitude;
                    if let Some(wavelength) = rest[0] {
                        style.wavelength = wavelength;
                    }
                    if let Some(noise) = rest[1] {
                        style.wobble_noise = noise;
                    }
                    true
                }
                _ => false,
            },
            "boil" => set(&mut settings.stroke_style.boil, value.parse().ok()),
            "view" => set(
                &mut settings.debug.view,
                View::ALL.into_iter().find(|v| v.name() == value),
            ),
            "intensity" => set(&mut settings.lighting.intensity, float(value)),
            "ambient" => set(&mut settings.lighting.ambient, float(value)),
            _ => {
                warnings.push(format!("unknown URL parameter `{key}`"));
                continue;
            }
        };
        if !applied {
            warnings.push(format!(
                "ignored URL parameter `{key}`: bad value `{value}`"
            ));
        }
    }
    warnings
}

/// The query that reproduces the configurable part of the current state. Values
/// at their defaults are left out, except `seed`.
pub fn to_query(settings: &Settings, start: &StartOptions) -> String {
    let defaults = Settings::default();
    let mut pairs = Vec::new();
    if start.stage != Stage::Dungeon {
        pairs.push(format!("stage={}", start.stage.name()));
    }
    pairs.push(format!("seed={}", start.seed));
    if start.mode == Mode::Walk {
        pairs.push("mode=walk".into());
    }
    if start.props != DEFAULT_PROPS {
        pairs.push(format!("props={}", start.props));
    }
    if let Some(prop_seed) = start.prop_seed.filter(|&s| s != start.seed) {
        pairs.push(format!("prop_seed={prop_seed}"));
    }
    let lighting = &settings.lighting;
    if lighting.direction != defaults.lighting.direction {
        let [x, y, z] = lighting.direction;
        pairs.push(format!("light={x},{y},{z}"));
    }
    if lighting.intensity != defaults.lighting.intensity {
        pairs.push(format!("intensity={}", lighting.intensity));
    }
    if lighting.ambient != defaults.lighting.ambient {
        pairs.push(format!("ambient={}", lighting.ambient));
    }
    let stylization = &settings.stylization;
    if stylization.shading != defaults.stylization.shading {
        pairs.push(format!("shading={}", stylization.shading.name()));
    }
    if stylization.bands != defaults.stylization.bands {
        pairs.push(format!("bands={}", stylization.bands));
    }
    for (key, edges, default) in [
        (
            "depth_edges",
            settings.line_art.depth,
            defaults.line_art.depth,
        ),
        (
            "normal_edges",
            settings.line_art.normals,
            defaults.line_art.normals,
        ),
    ] {
        if edges != default {
            pairs.push(if edges.enabled {
                format!("{key}={},{}", edges.low, edges.high)
            } else {
                format!("{key}=off")
            });
        }
    }
    let style = &settings.stroke_style;
    let plain = &defaults.stroke_style;
    if style.width != plain.width {
        pairs.push(format!("width={}", style.width));
    }
    if style.crease_weight != plain.crease_weight {
        pairs.push(format!("crease_weight={}", style.crease_weight));
    }
    if (style.calligraphy, style.nib_angle) != (plain.calligraphy, plain.nib_angle) {
        pairs.push(format!(
            "calligraphy={},{}",
            style.calligraphy, style.nib_angle
        ));
    }
    if (style.dash, style.gap) != (plain.dash, plain.gap) {
        pairs.push(format!("dash={},{}", style.dash, style.gap));
    }
    if style.dash_jitter != plain.dash_jitter {
        pairs.push(format!("jitter={}", style.dash_jitter));
    }
    if (style.wobble, style.wavelength, style.wobble_noise)
        != (plain.wobble, plain.wavelength, plain.wobble_noise)
    {
        pairs.push(format!(
            "wobble={},{},{}",
            style.wobble, style.wavelength, style.wobble_noise
        ));
    }
    if style.boil != plain.boil {
        pairs.push(format!("boil={}", style.boil));
    }
    if settings.debug.view != defaults.debug.view {
        pairs.push(format!("view={}", settings.debug.view.name()));
    }
    pairs.join("&")
}

fn set<T>(target: &mut T, value: Option<T>) -> bool {
    value.map(|value| *target = value).is_some()
}

/// `off`, or `low,high` with 0 < low ≤ high.
/// `off` keeps the current thresholds for when the detector is switched back on.
fn edges(value: &str, current: EdgeSettings) -> Option<EdgeSettings> {
    if value == "off" {
        return Some(EdgeSettings {
            enabled: false,
            ..current
        });
    }
    let [low, high] = floats(value)?;
    (0.0 < low && low <= high).then_some(EdgeSettings {
        enabled: true,
        low,
        high,
    })
}

fn unsigned(value: &str) -> Option<f32> {
    float(value).filter(|&v| v >= 0.0)
}

fn unit(value: &str) -> Option<f32> {
    float(value).filter(|v| (0.0..=1.0).contains(v))
}

/// One to N comma-separated floats; the first is required, the rest optional.
fn floats_upto<const N: usize>(value: &str) -> Option<(f32, Vec<Option<f32>>)> {
    let parsed: Vec<f32> = value.split(',').map(float).collect::<Option<_>>()?;
    if parsed.is_empty() || parsed.len() > N {
        return None;
    }
    let rest = (1..N).map(|i| parsed.get(i).copied()).collect();
    Some((parsed[0], rest))
}

fn float(value: &str) -> Option<f32> {
    value.parse().ok().filter(|v: &f32| v.is_finite())
}

fn floats<const N: usize>(value: &str) -> Option<[f32; N]> {
    let parsed: Vec<f32> = value.split(',').map(float).collect::<Option<_>>()?;
    parsed.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(query: &str) -> (Settings, StartOptions, Vec<String>) {
        let mut settings = Settings::default();
        let mut start = StartOptions::default();
        let warnings = apply_query(query, &mut settings, &mut start);
        (settings, start, warnings)
    }

    #[test]
    fn empty_query_keeps_defaults() {
        for query in ["", "?", "&&"] {
            let (settings, start, warnings) = parse(query);
            assert_eq!(start, StartOptions::default());
            assert_eq!(
                settings.lighting.ambient,
                Settings::default().lighting.ambient
            );
            assert!(warnings.is_empty());
        }
    }

    #[test]
    fn applies_known_parameters() {
        let (settings, start, warnings) = parse(concat!(
            "?seed=7&mode=walk&props=5&prop_seed=3",
            "&light=0,1,-0.5&intensity=2&ambient=0.3&shading=lambert&bands=5",
            "&depth_edges=0.02,0.04&normal_edges=off&view=edges",
        ));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            start,
            StartOptions {
                stage: Stage::Dungeon,
                seed: 7,
                mode: Mode::Walk,
                props: 5,
                prop_seed: Some(3),
            }
        );
        assert_eq!(settings.lighting.direction, [0.0, 1.0, -0.5]);
        assert_eq!(settings.lighting.intensity, 2.0);
        assert_eq!(settings.lighting.ambient, 0.3);
        assert_eq!(settings.stylization.shading, Shading::Lambert);
        assert_eq!(settings.stylization.bands, 5);
        assert_eq!(
            settings.line_art.depth,
            EdgeSettings {
                enabled: true,
                low: 0.02,
                high: 0.04,
            }
        );
        let normals = Settings::default().line_art.normals;
        assert_eq!(
            settings.line_art.normals,
            EdgeSettings {
                enabled: false,
                ..normals
            }
        );
        assert_eq!(settings.debug.view, View::Edges);
    }

    #[test]
    fn warns_about_unknown_keys_and_bad_values_and_keeps_going() {
        let (settings, start, warnings) = parse(concat!(
            "seed=x&wat=1&mode=fly&light=1,2&ambient=NaN",
            "&intensity=2&props=-1&bands=1",
            "&depth_edges=0.5,0.1&normal_edges=0.1&view=x&shading=x&stage=moon",
        ));
        assert_eq!(warnings.len(), 12, "{warnings:?}");
        assert_eq!(start, StartOptions::default());
        assert_eq!(
            settings.lighting.direction,
            Settings::default().lighting.direction
        );
        assert_eq!(settings.lighting.intensity, 2.0);
    }

    #[test]
    fn applies_line_art_parameters() {
        let (settings, _, warnings) = parse(concat!(
            "width=3&crease_weight=0.5&calligraphy=0.8,20",
            "&dash=12,6&jitter=0.5&wobble=2,30,0.25&boil=4",
        ));
        assert!(warnings.is_empty(), "{warnings:?}");
        let style = settings.stroke_style;
        assert_eq!((style.width, style.crease_weight), (3.0, 0.5));
        assert_eq!((style.calligraphy, style.nib_angle), (0.8, 20.0));
        assert_eq!((style.dash, style.gap, style.dash_jitter), (12.0, 6.0, 0.5));
        assert_eq!(
            (style.wobble, style.wavelength, style.wobble_noise),
            (2.0, 30.0, 0.25)
        );
        assert_eq!(style.boil, 4);
        // Optional parts keep their defaults.
        let (settings, _, warnings) = parse("calligraphy=0.5&wobble=3");
        assert!(warnings.is_empty(), "{warnings:?}");
        let plain = crate::settings::StrokeStyle::default();
        assert_eq!(settings.stroke_style.nib_angle, plain.nib_angle);
        assert_eq!(settings.stroke_style.wavelength, plain.wavelength);
        let (_, _, warnings) =
            parse("width=0&calligraphy=2&dash=5&wobble=1,0.5&wobble=1,2,3,4&boil=-1");
        assert_eq!(warnings.len(), 6, "{warnings:?}");
    }

    #[test]
    fn procedural_stages_round_trip() {
        for stage in Stage::ALL.into_iter().filter(|s| s.is_procedural()) {
            let query = format!("stage={}&seed=5", stage.name());
            let (settings, start, warnings) = parse(&query);
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!((start.stage, start.seed), (stage, 5));
            assert_eq!(to_query(&settings, &start), query);
        }
    }

    #[test]
    fn to_query_round_trips() {
        let query = concat!(
            "stage=gallery&seed=9&mode=walk&props=0&prop_seed=4",
            "&light=0.25,1,0&ambient=0.05&shading=lambert&bands=4",
            "&depth_edges=0.02,0.04&normal_edges=off",
            "&width=2.5&crease_weight=0.5",
            "&calligraphy=0.7,30&dash=10,4&jitter=0.3&wobble=1.5,60,0.5&boil=3",
            "&view=normals",
        );
        let (settings, start, _) = parse(query);
        assert_eq!(to_query(&settings, &start), query);
        let query = to_query(&settings, &start);
        let (again, start_again, warnings) = parse(&query);
        assert!(warnings.is_empty());
        assert_eq!(start_again, start);
        assert_eq!(again.lighting.direction, settings.lighting.direction);
        assert_eq!(again.lighting.ambient, settings.lighting.ambient);
        assert_eq!(again.stylization.shading, settings.stylization.shading);
        assert_eq!(again.line_art.depth, settings.line_art.depth);
        assert_eq!(again.line_art.normals, settings.line_art.normals);
        assert_eq!(again.debug.view, settings.debug.view);
        assert_eq!(again.stroke_style, settings.stroke_style);
        assert_eq!(
            to_query(&Settings::default(), &StartOptions::default()),
            "seed=1"
        );
    }
}
