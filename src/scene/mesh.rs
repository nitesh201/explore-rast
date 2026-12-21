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

/// Half the side of the gallery's floor.
pub const GALLERY_HALF: f32 = 8.0;

/// The gallery stage: smooth, curved shapes on a plain floor, for line art that
/// follows curved silhouettes. Shapes go in the `props` range (vertex colors), the
/// floor in `floor`; there are no walls.
pub fn gallery() -> Geometry {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let h = GALLERY_HALF;
    vertices.extend(
        [[-h, 0., h], [h, 0., h], [h, 0., -h], [-h, 0., -h]].map(|position| Vertex {
            position,
            normal: [0., 1., 0.],
            color: WHITE,
        }),
    );
    indices.extend([0, 1, 2, 0, 2, 3]);
    let floor = 0..6;
    for (_, shape) in GALLERY_SHAPES {
        shape(&mut vertices, &mut indices);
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

type ShapeBuilder = fn(&mut Vec<Vertex>, &mut Vec<u32>);

/// The gallery's shapes, each a closed surface.
const GALLERY_SHAPES: [(&str, ShapeBuilder); 4] = [
    ("torus", |vertices, indices| {
        let (major, minor) = (1.1, 0.38);
        let place = Mat4::from_translation(Vec3::new(-2.8, 1.5, -2.2))
            * Mat4::from_rotation_x(55_f32.to_radians());
        // u around the tube, v around the ring: n = ∂u × ∂v points outward.
        surface(
            vertices,
            indices,
            [0.85, 0.6, 0.1],
            [24, 72],
            place,
            |u, v| {
                let (tube, ring) = (u * TAU, v * TAU);
                let radius = major + minor * tube.cos();
                Vec3::new(radius * ring.cos(), minor * tube.sin(), radius * ring.sin())
            },
        );
    }),
    ("knot", |vertices, indices| {
        // A (2, 3) torus knot tube, standing up (curve z becomes world y).
        let (scale, tube) = (0.45, 0.2);
        let place = Mat4::from_translation(Vec3::new(2.8, 1.1, -2.2))
            * Mat4::from_rotation_x(-PI / 2.0)
            * Mat4::from_scale(Vec3::splat(scale));
        let curve = |t: f32| {
            let r = 2.0 + (3.0 * t).cos();
            Vec3::new(r * (2.0 * t).cos(), r * (2.0 * t).sin(), (3.0 * t).sin())
        };
        surface(
            vertices,
            indices,
            [0.1, 0.3, 0.8],
            [12, 240],
            place,
            |u, v| {
                let t = v * TAU;
                let tangent = (curve(t + 1e-3) - curve(t - 1e-3)).normalize();
                // The tangent never points along z, so this frame is defined everywhere
                // and closes up after one loop. (T, N, B) is right-handed, so
                // ∂u × ∂v points away from the curve.
                let binormal = tangent.cross(Vec3::Z).normalize();
                let normal = binormal.cross(tangent);
                let angle = u * TAU;
                curve(t) + (normal * angle.cos() + binormal * angle.sin()) * (tube / scale)
            },
        );
    }),
    ("superellipsoid", |vertices, indices| {
        // Rounded box: |x|^(2/e) + ... = 1 with a small exponent e.
        let (size, e) = (0.9, 0.3);
        let place = Mat4::from_translation(Vec3::new(2.6, size + 0.1, 2.6))
            * Mat4::from_rotation_y(30_f32.to_radians())
            * Mat4::from_scale(Vec3::splat(size));
        // Signed power. Rounding leaves cos(±π/2) a tiny nonzero, which the small
        // exponent would blow up (and give the wrong sign at the poles): snap it.
        let power = |x: f32| {
            if x.abs() < 1e-6 {
                0.0
            } else {
                x.signum() * x.abs().powf(e)
            }
        };
        surface(
            vertices,
            indices,
            [0.7, 0.08, 0.1],
            [32, 64],
            place,
            |u, v| {
                let (latitude, longitude) = ((u - 0.5) * PI, v * TAU);
                let ring = power(latitude.cos());
                Vec3::new(
                    ring * power(longitude.cos()),
                    power(latitude.sin()),
                    ring * power(longitude.sin()),
                )
            },
        );
    }),
    ("blob", |vertices, indices| {
        // A sphere with smooth bumps, so its silhouette has concave stretches.
        let place = Mat4::from_translation(Vec3::new(-2.6, 1.25, 2.6));
        surface(
            vertices,
            indices,
            [0.2, 0.6, 0.15],
            [40, 80],
            place,
            |u, v| {
                let (latitude, longitude) = ((u - 0.5) * PI, v * TAU);
                let radius = 1.0 + 0.18 * (3.0 * longitude).sin() * (4.0 * latitude).sin();
                radius
                    * Vec3::new(
                        latitude.cos() * longitude.cos(),
                        latitude.sin(),
                        latitude.cos() * longitude.sin(),
                    )
            },
        );
    }),
];

/// Appends the surface `f(u, v)` for u, v in [0, 1] on a grid of `steps`, placed by
/// `place` (a rotation, translation, and uniform scale). Normals are ∂f/∂u × ∂f/∂v
/// by central differences, so `f` must make that point outward; where it vanishes
/// (poles) they are taken just inside the grid. Seams and poles repeat vertices
/// as exact copies, so the surface is closed and shades without visible seams.
fn surface(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    color: [f32; 3],
    [nu, nv]: [u32; 2],
    place: Mat4,
    f: impl Fn(f32, f32) -> Vec3,
) {
    const H: f32 = 1e-3;
    let normal_at = |u: f32, v: f32| {
        let du = f(u + H, v) - f(u - H, v);
        let dv = f(u, v + H) - f(u, v - H);
        du.cross(dv)
    };
    let base = vertices.len() as u32;
    let at = |i: u32, j: u32| base + i * (nv + 1) + j;
    for i in 0..=nu {
        for j in 0..=nv {
            let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
            let mut normal = normal_at(u, v);
            if normal.length_squared() < 1e-12 {
                let inward = |x: f32| if x < 0.5 { x + 2.0 * H } else { x - 2.0 * H };
                normal = normal_at(inward(u), inward(v));
            }
            vertices.push(Vertex {
                position: place.transform_point3(f(u, v)).to_array(),
                normal: place.transform_vector3(normal).normalize().to_array(),
                color,
            });
        }
    }
    // Make seams and poles exact copies, so they meet and shade identically instead
    // of differing by rounding.
    let same = |a: u32, b: u32, vertices: &[Vertex]| {
        let [a, b] = [a, b].map(|k| Vec3::from(vertices[k as usize].position));
        a.distance(b) < 1e-4
    };
    for i in 0..=nu {
        if same(at(i, 0), at(i, nv), vertices) {
            vertices[at(i, nv) as usize] = vertices[at(i, 0) as usize];
        }
        if (1..=nv).all(|j| same(at(i, 0), at(i, j), vertices)) {
            // A pole: one point with one normal (the average of the nudged ones), so
            // every face around it agrees on which way it faces.
            let normal: Vec3 = (0..nv)
                .map(|j| Vec3::from(vertices[at(i, j) as usize].normal))
                .sum();
            let pole = Vertex {
                normal: normal.normalize().to_array(),
                ..vertices[at(i, 0) as usize]
            };
            for j in 0..=nv {
                vertices[at(i, j) as usize] = pole;
            }
        }
    }
    for j in 0..=nv {
        if same(at(0, j), at(nu, j), vertices) {
            vertices[at(nu, j) as usize] = vertices[at(0, j) as usize];
        }
    }
    for i in 0..nu {
        for j in 0..nv {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            for triangle in [[a, b, c], [a, c, d]] {
                let [p, q, r] = triangle.map(|k| Vec3::from(vertices[k as usize].position));
                // Poles collapse one triangle of each quad.
                if (q - p).cross(r - p).length_squared() > 1e-12 {
                    indices.extend(triangle);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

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
        assert_faces_point_outward(&vertices, &indices);
    }

    /// Front faces (counter-clockwise) agree with every corner's normal, which also
    /// covers smooth-shaded shapes.
    fn assert_faces_point_outward(vertices: &[Vertex], indices: &[u32]) {
        for face in indices.chunks_exact(3) {
            let a = Vec3::from(vertices[face[0] as usize].position);
            let b = Vec3::from(vertices[face[1] as usize].position);
            let c = Vec3::from(vertices[face[2] as usize].position);
            let face_normal = (b - a).cross(c - a);
            for corner in face {
                let normal = Vec3::from(vertices[*corner as usize].normal);
                assert!(face_normal.dot(normal) > 0.0, "{face:?}");
            }
        }
    }

    #[test]
    fn gallery_shapes_are_closed_and_outward() {
        let Geometry {
            vertices,
            indices,
            walls,
            floor,
            props,
        } = gallery();
        assert!(walls.is_empty());
        assert_eq!((floor.start, floor.end), (0, 6));
        assert_eq!(props.start, floor.end);
        assert_eq!(props.end as usize, indices.len());
        assert_faces_point_outward(&vertices, &indices);
        for (name, shape) in GALLERY_SHAPES {
            let (mut vertices, mut indices) = (Vec::new(), Vec::new());
            shape(&mut vertices, &mut indices);
            assert!(
                vertices.iter().all(|v| v.position[1] > 0.0),
                "{name} is above the floor"
            );
            assert!(vertices.iter().all(|v| v.position[0].abs() < GALLERY_HALF));
            // Outward faces enclose a positive volume (divergence theorem).
            let volume: f32 = indices
                .chunks_exact(3)
                .map(|f| {
                    let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(vertices[f[k] as usize].position));
                    a.dot(b.cross(c)) / 6.0
                })
                .sum();
            assert!(volume > 0.1, "{name}: volume {volume}");
            // Closed: with seam and pole copies at identical positions, every edge
            // (as a pair of positions) borders exactly two faces.
            let key = |i: u32| vertices[i as usize].position.map(f32::to_bits);
            let mut edges: HashMap<_, u32> = HashMap::new();
            for face in indices.chunks_exact(3) {
                for k in 0..3 {
                    let (a, b) = (key(face[k]), key(face[(k + 1) % 3]));
                    *edges
                        .entry(if a < b { (a, b) } else { (b, a) })
                        .or_default() += 1;
                }
            }
            assert!(
                edges.values().all(|&faces| faces == 2),
                "{name} has open or non-manifold edges"
            );
        }
    }
}
