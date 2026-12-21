//! CPU mesh building: the world's walls and floor as one vertex/index list.
use std::ops::Range;

use crate::world::{SIZE, World};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

/// Unit-cube faces: outward normal and counter-clockwise corners in [-1, 1].
pub const CUBE_FACES: [([f32; 3], [[f32; 3]; 4]); 6] = [
    (
        [0., 0., 1.],
        [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
    ),
    (
        [0., 0., -1.],
        [
            [1., -1., -1.],
            [-1., -1., -1.],
            [-1., 1., -1.],
            [1., 1., -1.],
        ],
    ),
    (
        [1., 0., 0.],
        [[1., -1., 1.], [1., -1., -1.], [1., 1., -1.], [1., 1., 1.]],
    ),
    (
        [-1., 0., 0.],
        [
            [-1., -1., -1.],
            [-1., -1., 1.],
            [-1., 1., 1.],
            [-1., 1., -1.],
        ],
    ),
    (
        [0., 1., 0.],
        [[-1., 1., 1.], [1., 1., 1.], [1., 1., -1.], [-1., 1., -1.]],
    ),
    (
        [0., -1., 0.],
        [
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., -1., 1.],
            [-1., -1., 1.],
        ],
    ),
];

/// All world geometry in one list; each named index range is drawn with its own
/// uniforms.
pub struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub walls: Range<u32>,
    pub floor: Range<u32>,
}

pub fn geometry(world: &World) -> Geometry {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for z in 0..SIZE {
        for x in 0..SIZE {
            if world.is_floor(x as i32, z as i32) {
                continue;
            }
            for (normal, corners) in CUBE_FACES {
                let base = vertices.len() as u32;
                vertices.extend(corners.map(|p| Vertex {
                    position: [
                        p[0] * 0.5 + x as f32 + 0.5,
                        p[1] + 1.0,
                        p[2] * 0.5 + z as f32 + 0.5,
                    ],
                    normal,
                }));
                indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }
    let walls = 0..indices.len() as u32;
    let base = vertices.len() as u32;
    vertices.extend(
        [
            [0., 0., SIZE as f32],
            [SIZE as f32, 0., SIZE as f32],
            [SIZE as f32, 0., 0.],
            [0., 0., 0.],
        ]
        .map(|position| Vertex {
            position,
            normal: [0., 1., 0.],
        }),
    );
    indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    let floor = walls.end..indices.len() as u32;
    Geometry {
        vertices,
        indices,
        walls,
        floor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn ranges_cover_indices_and_faces_point_outward() {
        let Geometry {
            vertices,
            indices,
            walls,
            floor,
        } = geometry(&World::generate(42));
        assert_eq!(walls.start, 0);
        assert_eq!(walls.end, floor.start);
        assert_eq!(floor.len(), 6);
        assert_eq!(floor.end as usize, indices.len());
        assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
        for face in indices.chunks_exact(3) {
            let a = Vec3::from(vertices[face[0] as usize].position);
            let b = Vec3::from(vertices[face[1] as usize].position);
            let c = Vec3::from(vertices[face[2] as usize].position);
            let normal = Vec3::from(vertices[face[0] as usize].normal);
            assert!((b - a).cross(c - a).dot(normal) > 0.0);
        }
    }
}
