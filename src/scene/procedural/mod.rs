//! Seeded, procedurally generated stages: terrain, city, and forest. Each builder
//! turns a seed into `Geometry`, using the same ranges as the dungeon: `walls` and
//! `floor` take the wall and floor colors, `props` uses vertex colors.
mod city;
mod forest;
mod noise;
mod terrain;

pub use city::city;
pub use forest::forest;
pub use terrain::terrain;

use glam::{Vec2, Vec3};

use super::mesh::Vertex;

/// Appends a heightfield over the square [-half, half]² on an `n` × `n` grid. Each
/// vertex normal is the area-weighted sum of its triangles' normals, which follows
/// the mesh closely even at creases (ridge crests, terrace risers) sharper than a
/// cell.
/// Vertex color is white, so it takes the floor color.
fn ground(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    half: f32,
    n: u32,
    height: impl Fn(Vec2) -> f32,
) {
    let cell = 2.0 * half / n as f32;
    let base = vertices.len();
    for row in 0..=n {
        for column in 0..=n {
            let p = Vec2::new(column as f32, row as f32) * cell - half;
            vertices.push(Vertex {
                position: [p.x, height(p), p.y],
                normal: [0.0; 3],
                color: [1.0; 3],
            });
        }
    }
    let first = indices.len();
    let at = |column: u32, row: u32| base as u32 + row * (n + 1) + column;
    for row in 0..n {
        for column in 0..n {
            // Counter-clockwise from above: the far row (larger z) first.
            let (near0, near1) = (at(column, row), at(column + 1, row));
            let (far0, far1) = (at(column, row + 1), at(column + 1, row + 1));
            indices.extend([far0, far1, near1, far0, near1, near0]);
        }
    }
    let mut normals = vec![Vec3::ZERO; vertices.len() - base];
    for face in indices[first..].chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(vertices[face[k] as usize].position));
        let normal = (b - a).cross(c - a);
        for &i in face {
            normals[i as usize - base] += normal;
        }
    }
    for (vertex, normal) in vertices[base..].iter_mut().zip(normals) {
        vertex.normal = normal.normalize().to_array();
    }
}

/// A point in the hermite ramp from `edge0` to `edge1`, as in WGSL's `smoothstep`.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear RGB `color` scaled by a factor, for small per-object variation.
fn shade(color: [f32; 3], factor: f32) -> [f32; 3] {
    color.map(|c| (c * factor).min(1.0))
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use crate::scene::mesh::{Geometry, tests::assert_faces_point_outward};

    /// Checks shared by every builder, over a few seeds: contiguous ranges covering
    /// all indices, outward faces, bounds, a triangle budget, and that the seed
    /// alone decides the result.
    pub(super) fn check(build: fn(u32) -> Geometry, half: f32, budget: usize) {
        for seed in [1, 2, 77, 4_000_000_000] {
            let g = build(seed);
            assert_eq!(g.walls.start, 0);
            assert_eq!(g.walls.end, g.floor.start);
            assert_eq!(g.floor.end, g.props.start);
            assert_eq!(g.props.end as usize, g.indices.len());
            assert!(!g.floor.is_empty() && !g.props.is_empty());
            assert!(g.indices.iter().all(|&i| (i as usize) < g.vertices.len()));
            assert!(
                g.indices.len() / 3 < budget,
                "{} triangles",
                g.indices.len() / 3
            );
            // Objects: every corner normal agrees with its face. The ground only
            // faces up: at crests sharper than a cell, its smooth normals may lean
            // past a neighbouring face.
            let floor = g.floor.start as usize..g.floor.end as usize;
            let objects = [&g.indices[..floor.start], &g.indices[floor.end..]].concat();
            assert_faces_point_outward(&g.vertices, &objects);
            let position = |i: u32| Vec3::from(g.vertices[i as usize].position);
            for face in g.indices[floor].chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|k| position(face[k]));
                assert!((b - a).cross(c - a).y > 0.0, "ground faces up: {face:?}");
                assert!(face.iter().all(|&i| g.vertices[i as usize].normal[1] > 0.0));
            }
            for v in &g.vertices {
                let [x, y, z] = v.position;
                assert!(x.abs() <= half + 1e-3 && z.abs() <= half + 1e-3, "{x}, {z}");
                assert!(y.is_finite() && y > -half && y < 2.0 * half);
                assert!(v.normal.iter().all(|n| n.is_finite()));
            }
            let again = build(seed);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&g.vertices),
                bytemuck::cast_slice::<_, u8>(&again.vertices)
            );
            assert_eq!(g.indices, again.indices);
            let other = build(seed.wrapping_add(1));
            assert_ne!(
                bytemuck::cast_slice::<_, u8>(&g.vertices),
                bytemuck::cast_slice::<_, u8>(&other.vertices),
                "seed {seed} and the next one differ"
            );
        }
    }
}
