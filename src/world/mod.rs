//! Tile world shared by generation, editing, rendering, and collision.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub mod props;

use glam::Vec2;
use props::Prop;

pub const SIZE: usize = 40;
pub const PLAYER_RADIUS: f32 = 0.22;

/// A small deterministic PRNG (LCG) for reproducible layouts, shared with the
/// procedural stages.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 32) as usize) % limit
    }

    pub(crate) fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.below(1 << 16) as f32 / (1 << 16) as f32
    }

    pub(crate) fn chance(&mut self, p: f32) -> bool {
        self.range(0.0, 1.0) < p
    }
}

pub struct World {
    floors: Vec<bool>,
    pub spawn: Vec2,
    pub props: Vec<Prop>,
    /// The seed this layout was generated from; edits do not change it.
    pub seed: u32,
    /// Seed and requested count of the last `scatter_props`.
    pub prop_seed: u32,
    pub prop_count: usize,
    pub revision: u64,
}

impl World {
    /// A connected layout from `seed`, with up to `props` props scattered in it.
    pub fn generate(seed: u32, props: usize) -> Self {
        let mut rng = Rng(u64::from(seed));
        let mut random = |limit: usize| rng.below(limit);
        let mut world = Self {
            floors: vec![false; SIZE * SIZE],
            spawn: Vec2::ZERO,
            props: Vec::new(),
            seed,
            prop_seed: seed,
            prop_count: 0,
            revision: 0,
        };
        let mut previous = None;
        for _ in 0..14 {
            let w = 4 + random(5);
            let h = 4 + random(5);
            let x = 1 + random(SIZE - w - 2);
            let z = 1 + random(SIZE - h - 2);
            for dz in z..z + h {
                for dx in x..x + w {
                    world.floors[dz * SIZE + dx] = true;
                }
            }
            let center = (x + w / 2, z + h / 2);
            if let Some((px, pz)) = previous {
                for dx in center.0.min(px)..=center.0.max(px) {
                    world.floors[pz * SIZE + dx] = true;
                }
                for dz in center.1.min(pz)..=center.1.max(pz) {
                    world.floors[dz * SIZE + center.0] = true;
                }
            } else {
                world.spawn = Vec2::new(center.0 as f32 + 0.5, center.1 as f32 + 0.5);
            }
            previous = Some(center);
        }
        world.scatter_props(seed, props);
        world
    }

    pub fn is_floor(&self, x: i32, z: i32) -> bool {
        (0..SIZE as i32).contains(&x)
            && (0..SIZE as i32).contains(&z)
            && self.floors[z as usize * SIZE + x as usize]
    }

    pub fn paint(&mut self, x: usize, z: usize, floor: bool) {
        if x == 0 || z == 0 || x >= SIZE - 1 || z >= SIZE - 1 {
            return;
        }
        if !floor && (self.spawn.x as usize, self.spawn.y as usize) == (x, z) {
            return;
        }
        let tile = &mut self.floors[z * SIZE + x];
        if *tile != floor {
            *tile = floor;
            self.revision = self.revision.wrapping_add(1);
            if !floor {
                self.drop_crowded_props();
            }
        }
    }

    pub fn set_spawn(&mut self, x: usize, z: usize) {
        if self.is_floor(x as i32, z as i32) {
            self.spawn = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            self.drop_prop_at(x as i32, z as i32);
        }
    }

    pub fn can_stand(&self, position: Vec2) -> bool {
        let r = PLAYER_RADIUS;
        for z in (position.y - r).floor() as i32..=(position.y + r).floor() as i32 {
            for x in (position.x - r).floor() as i32..=(position.x + r).floor() as i32 {
                if !self.is_floor(x, z) {
                    let nearest = position.clamp(
                        Vec2::new(x as f32, z as f32),
                        Vec2::new(x as f32 + 1.0, z as f32 + 1.0),
                    );
                    if position.distance_squared(nearest) < r * r {
                        return false;
                    }
                }
            }
        }
        self.clear_of_props(position)
    }

    pub fn move_player(&self, position: &mut Vec2, delta: Vec2) {
        // Bounded steps prevent tunneling; separate axes allow wall sliding.
        let steps = (delta.length() / (PLAYER_RADIUS * 0.5)).ceil().max(1.0) as u32;
        let step = delta / steps as f32;
        for _ in 0..steps {
            let next = *position + Vec2::new(step.x, 0.0);
            if self.can_stand(next) {
                *position = next;
            }
            let next = *position + Vec2::new(0.0, step.y);
            if self.can_stand(next) {
                *position = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use props::DEFAULT_PROPS;

    #[test]
    fn layouts_are_repeatable_connected_and_enclosed() {
        for seed in 0..100 {
            let world = World::generate(seed, DEFAULT_PROPS);
            assert_eq!(world.floors, World::generate(seed, DEFAULT_PROPS).floors);
            assert!(world.can_stand(world.spawn));
            let mut visited = vec![false; SIZE * SIZE];
            let mut pending = vec![(world.spawn.x as i32, world.spawn.y as i32)];
            while let Some((x, z)) = pending.pop() {
                let index = z as usize * SIZE + x as usize;
                if visited[index] {
                    continue;
                }
                visited[index] = true;
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if world.is_floor(x + dx, z + dz) {
                        pending.push((x + dx, z + dz));
                    }
                }
            }
            assert_eq!(visited, world.floors);
            for i in 0..SIZE as i32 {
                assert!(!world.is_floor(i, 0));
                assert!(!world.is_floor(i, SIZE as i32 - 1));
                assert!(!world.is_floor(0, i));
                assert!(!world.is_floor(SIZE as i32 - 1, i));
            }
        }
        assert_ne!(
            World::generate(1, DEFAULT_PROPS).floors,
            World::generate(2, DEFAULT_PROPS).floors
        );
    }

    fn corridor() -> World {
        let mut world = World {
            floors: vec![false; SIZE * SIZE],
            spawn: Vec2::new(2.5, 2.5),
            props: Vec::new(),
            seed: 0,
            prop_seed: 0,
            prop_count: 0,
            revision: 0,
        };
        for z in 1..8 {
            for x in 1..4 {
                world.paint(x, z, true);
            }
        }
        world
    }

    #[test]
    fn movement_stops_at_walls_and_slides_without_tunneling() {
        let world = corridor();
        let mut position = world.spawn;
        world.move_player(&mut position, Vec2::new(20.0, 2.0));
        assert!(position.x <= 4.0 - PLAYER_RADIUS);
        assert!((position.y - 4.5).abs() < 0.001);
        assert!(world.can_stand(position));
        world.move_player(&mut position, Vec2::new(-30.0, -30.0));
        assert!(world.can_stand(position));
        assert!(position.x >= 1.0 + PLAYER_RADIUS);
        assert!(position.y >= 1.0 + PLAYER_RADIUS);
    }

    #[test]
    fn circle_collision_handles_corners_and_edits_preserve_spawn() {
        let mut world = corridor();
        assert!(!world.can_stand(Vec2::new(1.1, 1.1)));
        assert!(world.can_stand(Vec2::new(1.3, 1.3)));
        world.paint(2, 2, false);
        assert!(world.can_stand(world.spawn));
        world.paint(0, 2, true);
        assert!(!world.is_floor(0, 2));
        world.set_spawn(0, 0);
        assert_eq!(world.spawn, Vec2::new(2.5, 2.5));
    }
}
