//! CPU-side scene and camera math; also compiled natively for unit tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use glam::{Mat4, Vec3};

pub struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.4,
            distance: 7.0,
        }
    }
}

impl Camera {
    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.yaw -= delta[0] * 0.008;
        self.pitch = (self.pitch + delta[1] * 0.008).clamp(-1.4, 1.4);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (-delta * 0.12).exp()).clamp(2.5, 30.0);
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let target = Vec3::new(0.0, 0.5, 0.0);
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
    Mat4::perspective_rh(45_f32.to_radians(), aspect, 0.1, 100.0)
}

pub struct RenderSettings {
    pub object_color: [f32; 3],
    pub light_direction: [f32; 3],
    pub light_intensity: f32,
    pub background: [f32; 3],
    pub rotate: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            object_color: [0.85, 0.35, 0.16],
            light_direction: [0.5, 1.0, 0.3],
            light_intensity: 1.0,
            background: [0.035, 0.05, 0.08],
            rotate: false,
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
    pub angle: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            settings: RenderSettings::default(),
            angle: 0.0,
        }
    }
}

impl Scene {
    pub fn update(&mut self, dt: f32) {
        if self.settings.rotate {
            self.angle = (self.angle + dt * 0.6) % std::f32::consts::TAU;
        }
    }
}

pub fn geometry() -> (Vec<Vertex>, Vec<u16>, u32) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // Each cube face has its own normal, so edges remain sharp.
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
        let base = vertices.len() as u16;
        vertices.extend(corners.map(|p| Vertex {
            position: [p[0] * 0.75, p[1] * 0.75 + 0.85, p[2] * 0.75],
            normal,
        }));
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let cube_indices = indices.len() as u32;
    let base = vertices.len() as u16;
    vertices.extend(
        [[-4., 0., 4.], [4., 0., 4.], [4., 0., -4.], [-4., 0., -4.]].map(|position| Vertex {
            position,
            normal: [0., 1., 0.],
        }),
    );
    indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    (vertices, indices, cube_indices)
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
        assert_eq!(camera.distance, 30.0);
        assert_eq!(camera.pitch, -1.4);
        assert!(camera.view_projection(1.0).is_finite());
    }

    #[test]
    fn projection_uses_webgpu_depth_and_aspect() {
        let projection = projection(2.0);
        let near = projection.project_point3(Vec3::new(0.0, 0.0, -0.1));
        let far = projection.project_point3(Vec3::new(0.0, 0.0, -100.0));
        assert!(near.z.abs() < 1e-5);
        assert!((far.z - 1.0).abs() < 1e-5);
        let point = projection.project_point3(Vec3::new(1.0, 1.0, -2.0));
        assert!((point.y / point.x - 2.0).abs() < 1e-5);
    }
}
