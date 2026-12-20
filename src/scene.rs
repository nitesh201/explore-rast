//! CPU-side scene and camera math; also compiled natively for unit tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use crate::world::{SIZE, World};
use glam::{Mat4, Vec2, Vec3};

pub struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.9,
            distance: 55.0,
        }
    }
}

impl Camera {
    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.yaw -= delta[0] * 0.008;
        self.pitch = (self.pitch + delta[1] * 0.008).clamp(-1.4, 1.4);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (-delta * 0.12).exp()).clamp(2.5, 90.0);
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let target = Vec3::new(SIZE as f32 / 2.0, 0.0, SIZE as f32 / 2.0);
        let offset = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        ) * self.distance;
        projection(aspect) * Mat4::look_at_rh(target + offset, target, Vec3::Y)
    }
}

fn projection(aspect: f32) -> Mat4 {
    // Right-handed world, Y up; WebGPU depth is 0..1 (not OpenGL's -1..1).
    Mat4::perspective_rh(45_f32.to_radians(), aspect, 0.1, 200.0)
}

pub struct RenderSettings {
    pub object_color: [f32; 3],
    pub light_direction: [f32; 3],
    pub light_intensity: f32,
    pub background: [f32; 3],
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            object_color: [0.85, 0.35, 0.16],
            light_direction: [0.5, 1.0, 0.3],
            light_intensity: 1.0,
            background: [0.035, 0.05, 0.08],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

pub struct Scene {
    pub camera: Camera,
    pub settings: RenderSettings,
    pub world: World,
    pub playing: bool,
    pub position: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub keys: [bool; 4],
}

impl Default for Scene {
    fn default() -> Self {
        let world = World::generate(1);
        let position = world.spawn;
        Self {
            camera: Camera::default(),
            settings: RenderSettings::default(),
            world,
            playing: false,
            position,
            yaw: 0.0,
            pitch: 0.0,
            keys: [false; 4],
        }
    }
}

impl Scene {
    pub fn regenerate(&mut self, seed: u32) {
        let revision = self.world.revision.wrapping_add(1);
        self.world = World::generate(seed);
        self.world.revision = revision;
        self.respawn();
    }

    pub fn respawn(&mut self) {
        self.position = self.world.spawn;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.keys = [false; 4];
    }

    pub fn look(&mut self, delta: [f32; 2]) {
        if self.playing {
            self.yaw += delta[0] * 0.005;
            self.pitch = (self.pitch - delta[1] * 0.005).clamp(-1.45, 1.45);
        } else {
            self.camera.orbit(delta);
        }
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        if !self.playing {
            return self.camera.view_projection(aspect);
        }
        let eye = Vec3::new(self.position.x, 0.65, self.position.y);
        let direction = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        );
        projection(aspect) * Mat4::look_at_rh(eye, eye + direction, Vec3::Y)
    }

    pub fn update(&mut self, dt: f32) {
        if !self.playing {
            return;
        }
        let forward = Vec2::new(self.yaw.sin(), -self.yaw.cos());
        let right = Vec2::new(self.yaw.cos(), self.yaw.sin());
        let axis = |positive: bool, negative: bool| {
            i32::from(positive) as f32 - i32::from(negative) as f32
        };
        let movement =
            forward * axis(self.keys[0], self.keys[1]) + right * axis(self.keys[3], self.keys[2]);
        self.world
            .move_player(&mut self.position, movement.normalize_or_zero() * dt * 3.0);
    }
}

pub fn geometry(world: &World) -> (Vec<Vertex>, Vec<u32>, u32) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for z in 0..SIZE {
        for x in 0..SIZE {
            if world.is_floor(x as i32, z as i32) {
                continue;
            }
            for (normal, corners) in [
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
            ] {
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
    let wall_indices = indices.len() as u32;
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
    (vertices, indices, wall_indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_stays_finite_at_navigation_limits() {
        let mut camera = Camera::default();
        camera.orbit([0.0, 1e6]);
        camera.zoom(1e6);
        assert_eq!(camera.distance, 2.5);
        assert_eq!(camera.pitch, 1.4);
        assert!(camera.view_projection(16.0 / 9.0).is_finite());
        camera.orbit([0.0, -1e6]);
        camera.zoom(-1e6);
        assert_eq!(camera.distance, 90.0);
        assert_eq!(camera.pitch, -1.4);
        assert!(camera.view_projection(1.0).is_finite());
    }

    #[test]
    fn walk_mode_uses_normalized_camera_relative_movement() {
        let mut scene = Scene::default();
        // Give the player an open area so this test isolates movement from walls.
        for z in 1..SIZE - 1 {
            for x in 1..SIZE - 1 {
                scene.world.paint(x, z, true);
            }
        }
        scene.position = Vec2::splat(20.0);
        scene.keys = [true, false, false, true];
        scene.update(0.1);
        assert_eq!(scene.position, Vec2::splat(20.0));
        scene.playing = true;
        scene.update(0.1);
        assert!((scene.position.distance(Vec2::splat(20.0)) - 0.3).abs() < 1e-4);
        scene.position = Vec2::splat(20.0);
        scene.keys = [true, false, false, false];
        scene.look([std::f32::consts::FRAC_PI_2 / 0.005, 0.0]);
        scene.update(0.1);
        assert!((scene.position.x - 20.3).abs() < 1e-4);
        assert!((scene.position.y - 20.0).abs() < 1e-4);
        assert!(scene.view_projection(1.0).is_finite());
    }

    #[test]
    fn regenerated_world_invalidates_geometry_and_resets_player() {
        let mut scene = Scene {
            keys: [true; 4],
            ..Scene::default()
        };
        let revision = scene.world.revision;
        scene.regenerate(42);
        assert_ne!(scene.world.revision, revision);
        assert_eq!(scene.position, scene.world.spawn);
        assert!(scene.world.can_stand(scene.position));
        assert_eq!(scene.keys, [false; 4]);
        let (vertices, indices, walls) = geometry(&scene.world);
        assert_eq!(walls as usize + 6, indices.len());
        assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
        for face in indices.chunks_exact(3) {
            let a = Vec3::from(vertices[face[0] as usize].position);
            let b = Vec3::from(vertices[face[1] as usize].position);
            let c = Vec3::from(vertices[face[2] as usize].position);
            let normal = Vec3::from(vertices[face[0] as usize].normal);
            assert!((b - a).cross(c - a).dot(normal) > 0.0);
        }
    }

    #[test]
    fn projection_uses_webgpu_depth_and_aspect() {
        let projection = projection(2.0);
        let near = projection.project_point3(Vec3::new(0.0, 0.0, -0.1));
        let far = projection.project_point3(Vec3::new(0.0, 0.0, -200.0));
        assert!(near.z.abs() < 1e-5);
        assert!((far.z - 1.0).abs() < 1e-5);
        let point = projection.project_point3(Vec3::new(1.0, 1.0, -2.0));
        assert!((point.y / point.x - 2.0).abs() < 1e-5);
    }
}
