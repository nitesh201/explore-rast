//! Props: random obstacles scattered on the floor: cubes, spheres, cylinders, cones,
//! and the smooth curved shapes also shown in the gallery.
//!
//! Placement keeps every floor tile reachable: props stand only in tiles whose 8
//! neighbours are floor, never next to another prop or on the spawn tile, so a walker
//! can always step around one. Edits that would break those rules remove the prop.
use glam::Vec2;

use super::{PLAYER_RADIUS, Rng, SIZE, World};

pub const DEFAULT_PROPS: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropKind {
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Torus,
    Knot,
    RoundedBox,
    Blob,
}

impl PropKind {
    pub const ALL: [PropKind; 8] = [
        PropKind::Cube,
        PropKind::Sphere,
        PropKind::Cylinder,
        PropKind::Cone,
        PropKind::Torus,
        PropKind::Knot,
        PropKind::RoundedBox,
        PropKind::Blob,
    ];
}

/// A decorative obstacle standing on the floor, centered in its tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prop {
    pub kind: PropKind,
    pub position: Vec2,
    /// Footprint radius: collision circle and the circle the shape fits inside.
    pub radius: f32,
    pub height: f32,
    pub yaw: f32,
    /// Linear RGB.
    pub color: [f32; 3],
}

const PROP_COLORS: [[f32; 3]; 7] = [
    [0.05, 0.45, 0.42],
    [0.85, 0.6, 0.1],
    [0.35, 0.2, 0.7],
    [0.2, 0.6, 0.15],
    [0.8, 0.75, 0.6],
    [0.1, 0.3, 0.8],
    [0.7, 0.08, 0.1],
];

fn tile_of(position: Vec2) -> (i32, i32) {
    (position.x.floor() as i32, position.y.floor() as i32)
}

impl World {
    /// True when the tile and its 8 neighbours are floor.
    fn open_around(&self, x: i32, z: i32) -> bool {
        (-1..=1).all(|dz| (-1..=1).all(|dx| self.is_floor(x + dx, z + dz)))
    }

    /// Replaces the props with up to `count` new ones, reproducibly from `seed`.
    pub fn scatter_props(&mut self, seed: u32, count: usize) {
        // Separate stream from the layout so prop count does not change the rooms.
        let mut rng = Rng(u64::from(seed) ^ 0x9E37_79B9_7F4A_7C15);
        let spawn = tile_of(self.spawn);
        let mut candidates: Vec<(i32, i32)> = (0..SIZE as i32)
            .flat_map(|z| (0..SIZE as i32).map(move |x| (x, z)))
            .filter(|&(x, z)| self.open_around(x, z) && (x, z) != spawn)
            .collect();
        self.props.clear();
        self.prop_seed = seed;
        self.prop_count = count;
        while self.props.len() < count && !candidates.is_empty() {
            let (x, z) = candidates.swap_remove(rng.below(candidates.len()));
            let taken = self.props.iter().any(|p| {
                let (px, pz) = tile_of(p.position);
                px.abs_diff(x) <= 1 && pz.abs_diff(z) <= 1
            });
            if taken {
                continue;
            }
            let kind = PropKind::ALL[rng.below(PropKind::ALL.len())];
            let radius = rng.range(0.22, 0.45);
            let height = match kind {
                PropKind::Sphere => radius * 2.0,
                // Side length of a square whose corners touch the footprint circle.
                PropKind::Cube => radius * std::f32::consts::SQRT_2,
                PropKind::Cylinder | PropKind::Cone => rng.range(0.4, 1.4),
                // Curved shapes keep their own proportions; see scene::mesh::Curved.
                PropKind::Torus | PropKind::Knot | PropKind::RoundedBox | PropKind::Blob => {
                    radius * 2.0
                }
            };
            let shade = rng.range(0.75, 1.1);
            self.props.push(Prop {
                kind,
                position: Vec2::new(x as f32 + 0.5, z as f32 + 0.5),
                radius,
                height,
                yaw: rng.range(0.0, std::f32::consts::TAU),
                color: PROP_COLORS[rng.below(PROP_COLORS.len())].map(|c| c * shade),
            });
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// After a wall is painted: a prop next to a wall could close a corridor, so it goes.
    pub(super) fn drop_crowded_props(&mut self) {
        let props = std::mem::take(&mut self.props);
        self.props = props
            .into_iter()
            .filter(|p| {
                let (x, z) = tile_of(p.position);
                self.open_around(x, z)
            })
            .collect();
    }

    /// After spawn moves: nothing may stand on the spawn tile.
    pub(super) fn drop_prop_at(&mut self, x: i32, z: i32) {
        let before = self.props.len();
        self.props.retain(|p| tile_of(p.position) != (x, z));
        if self.props.len() != before {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Whether a player at `position` clears every prop.
    pub(super) fn clear_of_props(&self, position: Vec2) -> bool {
        self.props
            .iter()
            .all(|p| position.distance_squared(p.position) >= (PLAYER_RADIUS + p.radius).powi(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_block_movement_but_never_cut_off_floor() {
        for seed in 0..100 {
            let world = World::generate(seed, DEFAULT_PROPS);
            assert!(!world.props.is_empty());
            assert_eq!(
                world.props,
                World::generate(seed, DEFAULT_PROPS).props,
                "props are repeatable"
            );
            assert_eq!(
                world.floors,
                World::generate(seed, 0).floors,
                "props do not change the layout"
            );
            assert!(world.can_stand(world.spawn));
            for prop in &world.props {
                assert!(!world.can_stand(prop.position));
            }
            // Every floor tile without a prop is reachable from spawn by walking between
            // tile centres and through shared edges, with props in the way.
            let blocked =
                |x: i32, z: i32| world.props.iter().any(|p| tile_of(p.position) == (x, z));
            let center = |x: i32, z: i32| Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            let mut visited = vec![false; SIZE * SIZE];
            let mut pending = vec![tile_of(world.spawn)];
            while let Some((x, z)) = pending.pop() {
                let index = z as usize * SIZE + x as usize;
                if visited[index] {
                    continue;
                }
                visited[index] = true;
                assert!(world.can_stand(center(x, z)));
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    if world.is_floor(nx, nz) && !blocked(nx, nz) {
                        assert!(world.can_stand((center(x, z) + center(nx, nz)) / 2.0));
                        pending.push((nx, nz));
                    }
                }
            }
            for z in 0..SIZE as i32 {
                for x in 0..SIZE as i32 {
                    let free = world.is_floor(x, z) && !blocked(x, z);
                    assert_eq!(visited[z as usize * SIZE + x as usize], free);
                }
            }
        }
    }

    #[test]
    fn edits_remove_props_that_would_crowd_walls_or_spawn() {
        let mut world = World::generate(3, DEFAULT_PROPS);
        let spawn = tile_of(world.spawn);
        let prop = *world
            .props
            .iter()
            .find(|p| tile_of(p.position + Vec2::X) != spawn)
            .unwrap();
        let (x, z) = tile_of(prop.position);
        world.paint(x as usize + 1, z as usize, false);
        assert!(!world.props.contains(&prop));
        let prop = world.props[0];
        let (x, z) = tile_of(prop.position);
        let revision = world.revision;
        world.set_spawn(x as usize, z as usize);
        assert!(!world.props.contains(&prop));
        assert_ne!(world.revision, revision);
        assert!(world.can_stand(world.spawn));
    }
}
