//! Forest: branching broadleaf trees and stacked-cone conifers on gently rolling
//! ground. Many thin, overlapping silhouettes, which stress line width, hysteresis,
//! and wobble.
use std::f32::consts::TAU;

use glam::{Quat, Vec2, Vec3};

use super::{ground, noise, shade};
use crate::{
    scene::mesh::{Curved, Geometry, Vertex, tube},
    world::Rng,
};

/// Half the side of the forest square.
pub const HALF: f32 = 24.0;
const CELLS: u32 = 96;
const TREES: usize = 55;
/// Closest two trunks may stand.
const SPACING: f32 = 2.6;
/// Branching levels above the trunk.
const LEVELS: u32 = 3;

const BARK: [f32; 3] = [0.35, 0.22, 0.12];
const LEAVES: [f32; 3] = [0.25, 0.55, 0.15];
const NEEDLES: [f32; 3] = [0.08, 0.3, 0.15];

/// Ground height at `p`: low, rolling hills.
pub fn height(p: Vec2, seed: u32) -> f32 {
    noise::fbm(p * 0.06, seed, 4) * 1.4
}

pub fn forest(seed: u32) -> Geometry {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    ground(&mut vertices, &mut indices, HALF, CELLS, |p| {
        height(p, seed)
    });
    let floor = 0..indices.len() as u32;
    let mut rng = Rng(u64::from(seed) ^ 0xF0_4E57);
    for p in scatter(&mut rng, TREES, HALF - 4.0, SPACING) {
        // Sunk slightly so the trunk meets sloped ground.
        let base = Vec3::new(p.x, height(p, seed) - 0.15, p.y);
        // Conifers cluster where a low-frequency mask is positive.
        if noise::fbm(p * 0.07, seed ^ 0xC0_41F3, 2) > 0.05 {
            conifer(base, &mut rng, &mut vertices, &mut indices);
        } else {
            broadleaf(base, &mut rng, &mut vertices, &mut indices);
        }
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

/// Up to `count` points in [-extent, extent]² at least `spacing` apart, by dart
/// throwing (a cheap Poisson-disc approximation).
fn scatter(rng: &mut Rng, count: usize, extent: f32, spacing: f32) -> Vec<Vec2> {
    let mut points: Vec<Vec2> = Vec::new();
    for _ in 0..count * 40 {
        if points.len() == count {
            break;
        }
        let p = Vec2::new(rng.range(-extent, extent), rng.range(-extent, extent));
        if points.iter().all(|q| q.distance(p) >= spacing) {
            points.push(p);
        }
    }
    points
}

fn broadleaf(base: Vec3, rng: &mut Rng, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let lean =
        Quat::from_rotation_y(rng.range(0.0, TAU)) * Quat::from_rotation_x(rng.range(0.0, 0.12));
    let length = rng.range(1.4, 2.2);
    let radius = rng.range(0.14, 0.2);
    let leaves = shade(LEAVES, rng.range(0.75, 1.25));
    branch(
        base,
        lean * Vec3::Y,
        length,
        radius,
        LEVELS,
        leaves,
        rng,
        vertices,
        indices,
    );
}

/// A branch from `start` along `direction`, then 2–3 thinner, shorter children
/// spreading from its end; leaf clumps at the tips.
#[allow(clippy::too_many_arguments)]
fn branch(
    start: Vec3,
    direction: Vec3,
    length: f32,
    radius: f32,
    level: u32,
    leaves: [f32; 3],
    rng: &mut Rng,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
) {
    let end = start + direction * length;
    let tip = radius * 0.7;
    tube(vertices, indices, start, end, radius, tip, 8, BARK);
    if level == 0 {
        let r = rng.range(0.55, 0.85);
        let at = end - Vec3::Y * r * 0.9;
        let yaw = rng.range(0.0, TAU);
        Curved::Blob.append_at(vertices, indices, at, yaw, r, leaves, [8, 12]);
        return;
    }
    let children = 2 + rng.below(2);
    let turn = rng.range(0.0, TAU);
    // Any axis across the branch; children spread around it at even azimuths.
    let across = direction.any_orthonormal_vector();
    for k in 0..children {
        let azimuth = turn + k as f32 / children as f32 * TAU;
        let spread = rng.range(0.4, 0.75);
        let axis = Quat::from_axis_angle(direction, azimuth) * across;
        // Bend outward, then back toward the sky a little so crowns stay upright.
        let child = (Quat::from_axis_angle(axis, spread) * direction + Vec3::Y * 0.25).normalize();
        // Start inside the parent's end, so joints have no gaps.
        let from = end - direction * tip * 0.5;
        let scale = rng.range(0.68, 0.82);
        branch(
            from,
            child,
            length * scale,
            tip * 0.85,
            level - 1,
            leaves,
            rng,
            vertices,
            indices,
        );
    }
}

fn conifer(base: Vec3, rng: &mut Rng, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let height = rng.range(3.2, 5.0);
    let trunk = rng.range(0.1, 0.15);
    tube(
        vertices,
        indices,
        base,
        base + Vec3::Y * height * 0.45,
        trunk,
        trunk * 0.8,
        8,
        BARK,
    );
    let needles = shade(NEEDLES, rng.range(0.75, 1.3));
    let tiers = 3 + rng.below(2);
    let width = rng.range(0.9, 1.25);
    for k in 0..tiers {
        let t = k as f32 / tiers as f32;
        let bottom = base + Vec3::Y * height * (0.25 + 0.6 * t);
        let radius = width * (1.0 - 0.6 * t);
        tube(
            vertices,
            indices,
            bottom,
            bottom + Vec3::Y * radius * 1.6,
            radius,
            0.0,
            12,
            needles,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forest_is_seeded_bounded_and_outward() {
        super::super::tests::check(forest, HALF, 300_000);
    }

    #[test]
    fn trees_are_spaced_and_numerous() {
        let mut rng = Rng(9);
        let points = scatter(&mut rng, TREES, HALF - 4.0, SPACING);
        assert!(points.len() >= TREES * 4 / 5, "{} trees", points.len());
        for (i, p) in points.iter().enumerate() {
            assert!(points[..i].iter().all(|q| q.distance(*p) >= SPACING));
        }
    }
}
