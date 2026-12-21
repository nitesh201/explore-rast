//! Terrain: rolling hills and ridged mountains, terraced mesas, and scattered rocks.
//! Grazing silhouettes, smooth slopes against sharp terrace and ridge creases, and
//! depth edges that weaken with distance.
use glam::{Vec2, Vec3};

use super::{ground, noise, shade, smoothstep};
use crate::{
    scene::mesh::{Curved, Geometry},
    world::Rng,
};

/// Half the side of the terrain square.
pub const HALF: f32 = 32.0;
/// Grid cells per side.
const CELLS: u32 = 128;
/// Height of one terrace step.
const STEP: f32 = 1.4;

/// Ground height at `p`. Mountains rise toward the middle and flatten at the edges,
/// so the square's border stays near y = 0.
pub fn height(p: Vec2, seed: u32) -> f32 {
    // Octaves stop at wavelengths of several grid cells, which the mesh can follow.
    let hills = (noise::fbm(p * 0.05, seed, 3) + 0.35) * 5.0;
    let ridges = noise::ridged(p * 0.035, seed ^ 0x5151, 4) * 12.0;
    // Fade to y = 0 at the square's edge, reaching the corners' diagonal too.
    let edge = p.abs().max_element() / HALF;
    let falloff = 1.0 - smoothstep(0.7, 1.0, edge);
    let h = (hills + ridges) * falloff;
    // Mesas: where a low-frequency mask is high, heights snap to terrace steps with
    // short, steep risers between flat treads.
    let mesa = smoothstep(0.0, 0.2, noise::fbm(p * 0.035, seed ^ 0xa3a3, 3));
    let steps = h / STEP;
    // `x - floor(x)`, not `fract`, which is negative below zero.
    let rise = smoothstep(0.6, 0.95, steps - steps.floor());
    let terraced = (steps.floor() + rise) * STEP;
    h + (terraced - h) * mesa
}

pub fn terrain(seed: u32) -> Geometry {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    ground(&mut vertices, &mut indices, HALF, CELLS, |p| {
        height(p, seed)
    });
    let floor = 0..indices.len() as u32;
    let mut rng = Rng(u64::from(seed) ^ 0x7E77_A1D5);
    for _ in 0..24 {
        let p = Vec2::new(rng.range(-0.8, 0.8), rng.range(-0.8, 0.8)) * HALF;
        let radius = rng.range(0.5, 1.5);
        let shape = if rng.chance(0.6) {
            Curved::Blob
        } else {
            Curved::RoundedBox
        };
        // Sunk a little, so they sit in slopes rather than on one point.
        let base = Vec3::new(p.x, height(p, seed) - 0.25 * radius, p.y);
        let color = shade([0.45, 0.4, 0.35], rng.range(0.7, 1.2));
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        shape.append_at(
            &mut vertices,
            &mut indices,
            base,
            yaw,
            radius,
            color,
            [12, 24],
        );
    }
    let props = floor.end..indices.len() as u32;
    Geometry {
        vertices,
        indices,
        walls: 0..0,
        floor,
        props,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_is_seeded_bounded_and_outward() {
        super::super::tests::check(terrain, HALF, 100_000);
    }

    #[test]
    fn terrain_has_relief_and_flat_edges() {
        let seed = 5;
        let samples: Vec<f32> = (0..64 * 64)
            .map(|i| {
                let p = Vec2::new((i % 64) as f32, (i / 64) as f32) - Vec2::splat(31.5);
                height(p, seed)
            })
            .collect();
        let (low, high) = samples
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &y| (l.min(y), h.max(y)));
        assert!(high - low > 3.0, "relief {low}..{high}");
        for edge in [
            Vec2::new(HALF, 0.0),
            Vec2::new(-HALF, HALF),
            Vec2::new(0.0, -HALF),
        ] {
            assert!(height(edge, seed).abs() < 1e-3);
        }
    }
}
