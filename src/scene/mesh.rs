//! CPU mesh building: the world's walls, floor, and props as one vertex/index list.
use std::{
    f32::consts::{PI, TAU},
    ops::Range,
};

use glam::{Mat3, Mat4, Vec3};

use crate::world::{
    SIZE, World,
    props::{Prop, PropKind},
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Linear RGB, multiplied by the draw's uniform color.
    pub color: [f32; 3],
}

const WHITE: [f32; 3] = [1.0; 3];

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
    pub props: Range<u32>,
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
                    color: WHITE,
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
            color: WHITE,
        }),
    );
    indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    let floor = walls.end..indices.len() as u32;
    for prop in &world.props {
        prop_mesh(prop, &mut vertices, &mut indices);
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

/// Segments around round props; low enough to keep a few dozen props cheap.
const SLICES: usize = 16;
const STACKS: usize = 8;

/// Appends a prop in world space. Shapes are built in a local space standing on y = 0
/// with height 1, then scaled to the prop's footprint and height. Bottoms are omitted:
/// they rest on the floor and are never visible.
fn prop_mesh(prop: &Prop, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let mut local: Vec<(Vec3, Vec3)> = Vec::new();
    let mut tris: Vec<u32> = Vec::new();
    let angle = |i: usize| i as f32 / SLICES as f32 * TAU;
    let ring = |theta: f32| Vec3::new(theta.cos(), 0.0, theta.sin());
    // A strip between two rings with matching indices, wound outward for a surface
    // whose rings rise with increasing angle: `lo0, hi0, hi1` and `lo0, hi1, lo1`.
    let strip = |tris: &mut Vec<u32>, lo: u32, hi: u32, skip_first: bool, skip_second: bool| {
        for i in 0..SLICES as u32 {
            let (lo0, lo1, hi0, hi1) = (lo + i, lo + i + 1, hi + i, hi + i + 1);
            if !skip_first {
                tris.extend([lo0, hi0, hi1]);
            }
            if !skip_second {
                tris.extend([lo0, hi1, lo1]);
            }
        }
    };
    // Top cap of radius 0.5 at height `y`, facing +Y.
    let cap = |local: &mut Vec<(Vec3, Vec3)>, tris: &mut Vec<u32>, y: f32| {
        let center = local.len() as u32;
        local.push((Vec3::new(0.0, y, 0.0), Vec3::Y));
        for i in 0..=SLICES {
            local.push((ring(angle(i)) * 0.5 + Vec3::Y * y, Vec3::Y));
        }
        for i in 0..SLICES as u32 {
            tris.extend([center, center + 2 + i, center + 1 + i]);
        }
    };
    let footprint = match prop.kind {
        PropKind::Cube => {
            for (normal, corners) in &CUBE_FACES[..5] {
                let base = local.len() as u32;
                local.extend(corners.map(|p| {
                    (
                        Vec3::new(p[0] * 0.5, (p[1] + 1.0) * 0.5, p[2] * 0.5),
                        Vec3::from(*normal),
                    )
                }));
                tris.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            std::f32::consts::FRAC_1_SQRT_2
        }
        PropKind::Sphere => {
            for stack in 0..=STACKS {
                let phi = stack as f32 / STACKS as f32 * PI - PI / 2.0;
                for i in 0..=SLICES {
                    let normal = ring(angle(i)) * phi.cos() + Vec3::Y * phi.sin();
                    local.push((normal * 0.5 + Vec3::Y * 0.5, normal));
                }
            }
            for stack in 0..STACKS {
                let lo = (stack * (SLICES + 1)) as u32;
                // The poles collapse one triangle of each quad to zero area.
                strip(
                    &mut tris,
                    lo,
                    lo + SLICES as u32 + 1,
                    stack == STACKS - 1,
                    stack == 0,
                );
            }
            0.5
        }
        PropKind::Cylinder => {
            for y in [0.0, 1.0] {
                for i in 0..=SLICES {
                    let normal = ring(angle(i));
                    local.push((normal * 0.5 + Vec3::Y * y, normal));
                }
            }
            strip(&mut tris, 0, SLICES as u32 + 1, false, false);
            cap(&mut local, &mut tris, 1.0);
            0.5
        }
        PropKind::Cone => {
            // Slant normals use the final proportions, before the non-uniform scale.
            let slant =
                |theta: f32| (ring(theta) * prop.height + Vec3::Y * prop.radius).normalize();
            for i in 0..=SLICES {
                local.push((ring(angle(i)) * 0.5, slant(angle(i))));
            }
            // One apex vertex per side, with that side's mid-angle normal. The strip
            // pairs apex `i + 1` with the side from angle `i` to `i + 1`.
            for i in 0..=SLICES {
                local.push((Vec3::Y, slant(angle(i) - 0.5 * TAU / SLICES as f32)));
            }
            strip(&mut tris, 0, SLICES as u32 + 1, true, false);
            0.5
        }
    };
    let scale = prop.radius / footprint;
    let model = Mat4::from_translation(Vec3::new(prop.position.x, 0.0, prop.position.y))
        * Mat4::from_rotation_y(prop.yaw)
        * Mat4::from_scale(Vec3::new(scale, prop.height, scale));
    // Normals of a non-uniformly scaled shape need the inverse transpose.
    let normal_matrix = Mat3::from_mat4(model).inverse().transpose();
    let is_cone = prop.kind == PropKind::Cone;
    let base = vertices.len() as u32;
    vertices.extend(local.iter().map(|&(position, normal)| {
        Vertex {
            position: model.transform_point3(position).to_array(),
            // Cone normals were built in final proportions; only rotate them.
            normal: if is_cone {
                Mat3::from_rotation_y(prop.yaw) * normal
            } else {
                (normal_matrix * normal).normalize()
            }
            .to_array(),
            color: prop.color,
        }
    }));
    indices.extend(tris.iter().map(|i| base + i));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::props::DEFAULT_PROPS;

    #[test]
    fn ranges_cover_indices_and_faces_point_outward() {
        let Geometry {
            vertices,
            indices,
            walls,
            floor,
            props,
        } = geometry(&World::generate(42, DEFAULT_PROPS));
        assert_eq!(walls.start, 0);
        assert_eq!(walls.end, floor.start);
        assert_eq!(floor.len(), 6);
        assert_eq!(floor.end, props.start);
        assert!(!props.is_empty(), "props are drawn after the floor");
        assert_eq!(props.end as usize, indices.len());
        assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
        for face in indices.chunks_exact(3) {
            let a = Vec3::from(vertices[face[0] as usize].position);
            let b = Vec3::from(vertices[face[1] as usize].position);
            let c = Vec3::from(vertices[face[2] as usize].position);
            // Front faces (counter-clockwise) agree with every corner's normal, which
            // also covers smooth-shaded props.
            let face_normal = (b - a).cross(c - a);
            for corner in face {
                let normal = Vec3::from(vertices[*corner as usize].normal);
                assert!(face_normal.dot(normal) > 0.0, "{face:?}");
            }
        }
    }
}
