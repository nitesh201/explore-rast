//! City: a street grid of blocks split into lots, each with a stepped tower. Creases
//! at many scales (setbacks, cornices, ledges, rooftop clutter) and long parallel
//! lines, which suit dashes and calligraphy.
use glam::{Vec2, Vec3};

use super::{noise, shade};
use crate::{
    scene::mesh::{Geometry, Vertex, box_mesh, tube},
    world::Rng,
};

/// Half the side of the city square.
pub const HALF: f32 = 30.0;
const BLOCKS: usize = 5;
const PITCH: f32 = 2.0 * HALF / BLOCKS as f32;
const STREET: f32 = 2.4;
const CURB: f32 = 0.15;
/// Sidewalk width between curb and lots.
const SIDEWALK: f32 = 0.7;
const MIN_LOT: f32 = 2.2;
const STOREY: f32 = 0.6;
const CORNICE: f32 = 0.12;

#[derive(Clone, Copy)]
struct Rect {
    min: Vec2,
    max: Vec2,
}

impl Rect {
    fn size(self) -> Vec2 {
        self.max - self.min
    }

    fn inset(self, by: f32) -> Rect {
        Rect {
            min: self.min + by,
            max: self.max - by,
        }
    }

    fn solid(self, bottom: f32, top: f32) -> (Vec3, Vec3) {
        (
            Vec3::new(self.min.x, bottom, self.min.y),
            Vec3::new(self.max.x, top, self.max.y),
        )
    }
}

/// Splits a block into lots along alternating long sides, at most `depth` times.
fn split(rect: Rect, depth: u32, rng: &mut Rng, lots: &mut Vec<Rect>) {
    let size = rect.size();
    let along_x = size.x >= size.y;
    let long = size.x.max(size.y);
    if depth == 0 || long < 2.0 * MIN_LOT {
        lots.push(rect);
        return;
    }
    let cut = long
        * rng
            .range(0.35, 0.65)
            .clamp(MIN_LOT / long, 1.0 - MIN_LOT / long);
    let (mut a, mut b) = (rect, rect);
    if along_x {
        a.max.x = rect.min.x + cut;
        b.min.x = a.max.x;
    } else {
        a.max.y = rect.min.y + cut;
        b.min.y = a.max.y;
    }
    split(a, depth - 1, rng, lots);
    split(b, depth - 1, rng, lots);
}

pub fn city(seed: u32) -> Geometry {
    let mut rng = Rng(u64::from(seed) ^ 0xC17E_5EED);
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let mut blocks = Vec::new();
    let mut roofs = Vec::new();
    for i in 0..BLOCKS {
        for j in 0..BLOCKS {
            let min = Vec2::new(i as f32, j as f32) * PITCH - HALF + STREET / 2.0;
            let block = Rect {
                min,
                max: min + PITCH - STREET,
            };
            blocks.push(block);
            let mut lots = Vec::new();
            split(block.inset(SIDEWALK), 3, &mut rng, &mut lots);
            for lot in lots {
                if rng.chance(0.08) {
                    continue; // A small plaza.
                }
                building(
                    lot.inset(0.12),
                    seed,
                    &mut rng,
                    &mut vertices,
                    &mut indices,
                    &mut roofs,
                );
            }
        }
    }
    let walls = 0..indices.len() as u32;

    let base = vertices.len() as u32;
    let h = HALF;
    vertices.extend(
        [[-h, 0., h], [h, 0., h], [h, 0., -h], [-h, 0., -h]].map(|position| Vertex {
            position,
            normal: [0., 1., 0.],
            color: [1.0; 3],
        }),
    );
    indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    let floor = walls.end..indices.len() as u32;

    let concrete = [0.62, 0.6, 0.56];
    for block in &blocks {
        let (min, max) = block.solid(0.0, CURB);
        box_mesh(&mut vertices, &mut indices, min, max, concrete);
    }
    // Dashed center lines on the streets between blocks, stopping short of crossings.
    let paint = [0.9, 0.75, 0.2];
    for k in 1..BLOCKS {
        let line = k as f32 * PITCH - HALF;
        for block in 0..BLOCKS {
            let from = block as f32 * PITCH - HALF + STREET / 2.0 + 0.5;
            let to = from + PITCH - STREET - 1.0;
            let mut t = from;
            while t + 1.0 <= to {
                for (min, max) in [
                    (
                        Vec3::new(line - 0.06, 0.0, t),
                        Vec3::new(line + 0.06, 0.02, t + 1.0),
                    ),
                    (
                        Vec3::new(t, 0.0, line - 0.06),
                        Vec3::new(t + 1.0, 0.02, line + 0.06),
                    ),
                ] {
                    box_mesh(&mut vertices, &mut indices, min, max, paint);
                }
                t += 2.0;
            }
        }
    }
    for (roof, y) in roofs {
        rooftop(roof, y, &mut rng, &mut vertices, &mut indices);
    }
    let props = floor.end..indices.len() as u32;
    Geometry {
        vertices,
        indices,
        walls,
        floor,
        props,
    }
}

/// A tower of 1–3 setback tiers, each capped by a cornice, with ledges between
/// storeys on the base tier. Its roof (rect and height) is pushed to `roofs`.
fn building(
    lot: Rect,
    seed: u32,
    rng: &mut Rng,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    roofs: &mut Vec<(Rect, f32)>,
) {
    let center = (lot.min + lot.max) * 0.5;
    // Taller downtown, with neighbourhoods of taller and shorter buildings.
    let downtown = (1.0 - center.length() / HALF).clamp(0.0, 1.0);
    let character = 1.0 + 0.35 * noise::fbm(center * 0.08, seed, 3);
    let height = (3.0 + 18.0 * downtown * downtown) * character * rng.range(0.5, 1.1);
    let height = (height / STOREY).round().max(3.0) * STOREY;
    let tiers = if height > 6.0 { 1 + rng.below(3) } else { 1 };
    let mut rect = lot;
    let mut bottom = CURB;
    let mut left = height;
    for tier in 0..tiers {
        let last = tier + 1 == tiers;
        let tall = if last {
            left
        } else {
            ((left * rng.range(0.5, 0.7)) / STOREY).round().max(2.0) * STOREY
        };
        left -= tall;
        let top = bottom + tall;
        let (min, max) = rect.solid(bottom, top);
        box_mesh(vertices, indices, min, max, [1.0; 3]);
        if tier == 0 {
            let mut y = bottom + 4.0 * STOREY;
            while y < top - 2.0 * STOREY {
                let (min, max) = rect.inset(-0.08).solid(y, y + 0.1);
                box_mesh(vertices, indices, min, max, [1.0; 3]);
                y += 4.0 * STOREY;
            }
        }
        let (min, max) = rect.inset(-0.1).solid(top, top + CORNICE);
        box_mesh(vertices, indices, min, max, [1.0; 3]);
        bottom = top + CORNICE;
        let setback = Vec2::new(rng.range(0.3, 0.8), rng.range(0.3, 0.8));
        let next = Rect {
            min: rect.min + setback,
            max: rect.max - Vec2::new(rng.range(0.3, 0.8), rng.range(0.3, 0.8)),
        };
        if last || next.size().min_element() < 1.2 || left < STOREY {
            break;
        }
        rect = next;
    }
    roofs.push((rect, bottom));
}

/// Water tanks and stair housings on a roof.
fn rooftop(roof: Rect, y: f32, rng: &mut Rng, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let size = roof.size();
    if size.min_element() < 1.6 {
        return;
    }
    let area = roof.inset(0.5);
    let spot = |rng: &mut Rng, margin: f32| {
        Vec2::new(
            rng.range(area.min.x + margin, area.max.x - margin),
            rng.range(area.min.y + margin, area.max.y - margin),
        )
    };
    if rng.chance(0.5) {
        let r = rng
            .range(0.25, 0.4)
            .min(area.size().min_element() / 2.0 - 0.01);
        let p = spot(rng, r);
        let at = Vec3::new(p.x, y, p.y);
        let color = shade([0.4, 0.25, 0.15], rng.range(0.8, 1.2));
        tube(
            vertices,
            indices,
            at,
            at + Vec3::Y * rng.range(0.6, 0.9),
            r,
            r,
            12,
            color,
        );
    }
    if rng.chance(0.6) {
        let half =
            Vec2::new(rng.range(0.25, 0.5), rng.range(0.25, 0.5)).min(area.size() / 2.0 - 0.01);
        let p = spot(rng, half.max_element());
        let housing = Rect {
            min: p - half,
            max: p + half,
        };
        let (min, max) = housing.solid(y, y + rng.range(0.5, 0.9));
        box_mesh(
            vertices,
            indices,
            min,
            max,
            shade([0.55, 0.55, 0.55], rng.range(0.8, 1.2)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_is_seeded_bounded_and_outward() {
        super::super::tests::check(city, HALF, 150_000);
    }

    #[test]
    fn lots_fill_blocks_without_overlap() {
        let mut rng = Rng(3);
        let block = Rect {
            min: Vec2::ZERO,
            max: Vec2::splat(PITCH - STREET),
        };
        let mut lots = Vec::new();
        split(block, 3, &mut rng, &mut lots);
        assert!(lots.len() > 1);
        let area: f32 = lots.iter().map(|l| l.size().x * l.size().y).sum();
        let total = block.size().x * block.size().y;
        assert!((area - total).abs() < 1e-3 * total);
        assert!(
            lots.iter()
                .all(|l| l.size().min_element() >= MIN_LOT - 1e-4)
        );
    }
}
