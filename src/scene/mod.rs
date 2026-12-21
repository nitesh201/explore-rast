//! CPU-side scene state: the world, edit/walk mode, and the walking player. Also
//! compiled natively for unit tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

pub mod camera;
pub mod mesh;

use crate::world::{World, props::DEFAULT_PROPS};
use camera::{Camera, projection};
use glam::{Mat4, Vec2, Vec3};

/// What is on stage: the editable dungeon, or a gallery of smooth shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Dungeon,
    /// Curved shapes on a floor, for line art on smooth silhouettes. Orbit only.
    Gallery,
}

impl Stage {
    pub const ALL: [Stage; 2] = [Stage::Dungeon, Stage::Gallery];

    /// URL and UI name.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Dungeon => "dungeon",
            Stage::Gallery => "gallery",
        }
    }
}

pub struct Scene {
    pub stage: Stage,
    pub camera: Camera,
    pub world: World,
    pub playing: bool,
    pub position: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub keys: [bool; 4],
}

impl Default for Scene {
    fn default() -> Self {
        Self::new(1, DEFAULT_PROPS)
    }
}

impl Scene {
    pub fn new(seed: u32, props: usize) -> Self {
        let world = World::generate(seed, props);
        let position = world.spawn;
        Self {
            stage: Stage::Dungeon,
            camera: Camera::default(),
            world,
            playing: false,
            position,
            yaw: 0.0,
            pitch: 0.0,
            keys: [false; 4],
        }
    }

    pub fn regenerate(&mut self, seed: u32, props: usize) {
        let revision = self.world.revision.wrapping_add(1);
        self.world = World::generate(seed, props);
        self.world.revision = revision;
        self.respawn();
    }

    /// Switches what is shown. The camera returns to the stage's view, walking stops,
    /// and the geometry is rebuilt (the world's revision changes).
    pub fn set_stage(&mut self, stage: Stage) {
        if stage == self.stage {
            return;
        }
        self.stage = stage;
        self.world.revision = self.world.revision.wrapping_add(1);
        self.playing = false;
        self.keys = [false; 4];
        self.reset_camera();
    }

    pub fn reset_camera(&mut self) {
        self.camera = match self.stage {
            Stage::Dungeon => Camera::default(),
            Stage::Gallery => Camera::gallery(),
        };
    }

    /// Only the dungeon can be walked.
    pub fn can_walk(&self) -> bool {
        self.stage == Stage::Dungeon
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

    /// The stage's triangles, for drawing.
    pub fn geometry(&self) -> mesh::Geometry {
        match self.stage {
            Stage::Dungeon => mesh::geometry(&self.world),
            Stage::Gallery => mesh::gallery(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::SIZE;

    #[test]
    fn walk_mode_uses_normalized_camera_relative_movement() {
        let mut scene = Scene::default();
        // Give the player an open area so this test isolates movement from walls.
        scene.world.props.clear();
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
    fn switching_stage_rebuilds_and_stops_walking() {
        let mut scene = Scene {
            playing: true,
            ..Scene::default()
        };
        let revision = scene.world.revision;
        let dungeon_triangles = scene.geometry().indices.len();
        scene.set_stage(Stage::Gallery);
        assert!(!scene.playing && !scene.can_walk());
        assert_ne!(scene.world.revision, revision);
        assert_ne!(scene.geometry().indices.len(), dungeon_triangles);
        let looking = scene
            .view_projection(1.0)
            .project_point3(Vec3::new(0.0, 0.9, 0.0));
        assert!(
            looking.x.abs() < 1e-4 && looking.y.abs() < 1e-4,
            "faces the shapes"
        );
        let revision = scene.world.revision;
        scene.set_stage(Stage::Gallery);
        assert_eq!(scene.world.revision, revision, "no change, no rebuild");
        scene.set_stage(Stage::Dungeon);
        assert!(scene.can_walk());
        assert_eq!(scene.geometry().indices.len(), dungeon_triangles);
    }

    #[test]
    fn regenerated_world_bumps_revision_and_resets_player() {
        let mut scene = Scene {
            keys: [true; 4],
            ..Scene::default()
        };
        let revision = scene.world.revision;
        scene.regenerate(42, DEFAULT_PROPS);
        assert_ne!(scene.world.revision, revision);
        assert_eq!(scene.position, scene.world.spawn);
        assert!(scene.world.can_stand(scene.position));
        assert_eq!(scene.keys, [false; 4]);
    }
}
