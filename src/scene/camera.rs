//! Orbit camera for editing and the shared perspective projection.
use crate::world::SIZE;
use glam::{Mat4, Vec3};

/// Clip planes. Post-processing that reads depth needs the same values.
pub const NEAR: f32 = 0.1;
pub const FAR: f32 = 200.0;

/// Inverse of the projection's depth mapping: view distance for a 0..1 depth value.
/// `linearize` in post.wgsl must match; this copy pins the formula down in tests.
#[cfg(test)]
fn linear_depth(depth: f32) -> f32 {
    NEAR * FAR / (FAR - depth * (FAR - NEAR))
}

pub fn projection(aspect: f32) -> Mat4 {
    // Right-handed world, Y up; WebGPU depth is 0..1 (not OpenGL's -1..1).
    Mat4::perspective_rh(45_f32.to_radians(), aspect, NEAR, FAR)
}

pub struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// The point orbited around.
    target: Vec3,
}

impl Default for Camera {
    /// Overlooking the whole dungeon.
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.9,
            distance: 55.0,
            target: Vec3::new(SIZE as f32 / 2.0, 0.0, SIZE as f32 / 2.0),
        }
    }
}

impl Camera {
    /// Close to the gallery's shapes, from a low angle.
    pub fn gallery() -> Self {
        Self {
            yaw: 0.5,
            pitch: 0.42,
            distance: 13.0,
            target: Vec3::new(0.0, 0.9, 0.0),
        }
    }

    /// Looking across the terrain toward its mountains.
    pub fn terrain() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.38,
            distance: 58.0,
            target: Vec3::new(0.0, 2.0, 0.0),
        }
    }

    /// Down a diagonal over the towers.
    pub fn city() -> Self {
        Self {
            yaw: 0.785,
            pitch: 0.5,
            distance: 62.0,
            target: Vec3::new(0.0, 3.0, 0.0),
        }
    }

    /// Low among the trees.
    pub fn forest() -> Self {
        Self {
            yaw: 0.4,
            pitch: 0.3,
            distance: 34.0,
            target: Vec3::new(0.0, 1.5, 0.0),
        }
    }

    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.yaw -= delta[0] * 0.008;
        self.pitch = (self.pitch + delta[1] * 0.008).clamp(-1.4, 1.4);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (-delta * 0.12).exp()).clamp(2.5, 90.0);
    }

    pub fn eye(&self) -> Vec3 {
        let offset = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        ) * self.distance;
        self.target + offset
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        projection(aspect) * Mat4::look_at_rh(self.eye(), self.target, Vec3::Y)
    }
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
    fn projection_uses_webgpu_depth_and_aspect() {
        let projection = projection(2.0);
        let near = projection.project_point3(Vec3::new(0.0, 0.0, -NEAR));
        let far = projection.project_point3(Vec3::new(0.0, 0.0, -FAR));
        assert!(near.z.abs() < 1e-5);
        assert!((far.z - 1.0).abs() < 1e-5);
        let point = projection.project_point3(Vec3::new(1.0, 1.0, -2.0));
        assert!((point.y / point.x - 2.0).abs() < 1e-5);
        for distance in [NEAR, 0.5, 3.0, 40.0, FAR] {
            let depth = projection.project_point3(Vec3::new(0.0, 0.0, -distance)).z;
            assert!((linear_depth(depth) - distance).abs() < distance * 1e-3);
        }
    }
}
