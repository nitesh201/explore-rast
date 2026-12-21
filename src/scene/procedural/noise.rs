//! Seeded 2D gradient noise and its fractal sums, for heightfields and placement.
use glam::Vec2;

/// Mixes a lattice point and a seed into well-spread bits.
fn hash(x: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (z as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Gradient (Perlin-style) noise: smooth, zero at lattice points, roughly in -1..1.
pub fn gradient(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let (x, z) = (cell.x as i32, cell.y as i32);
    let corner = |dx: i32, dz: i32| {
        let angle = hash(x + dx, z + dz, seed) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        Vec2::from_angle(angle).dot(f - Vec2::new(dx as f32, dz as f32))
    };
    // Quintic fade, so slopes (and shading) are continuous across cells.
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(f.x), fade(f.y));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let bottom = lerp(corner(0, 0), corner(1, 0), u);
    let top = lerp(corner(0, 1), corner(1, 1), u);
    lerp(bottom, top, v) * std::f32::consts::SQRT_2
}

/// Fractal Brownian motion: octaves at doubling frequency and halving amplitude,
/// normalized to roughly -1..1.
pub fn fbm(p: Vec2, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut p) = (0.0, 1.0, 0.0, p);
    for octave in 0..octaves {
        sum += gradient(p, seed.wrapping_add(octave)) * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        // Rotate between octaves so lattice artifacts do not line up.
        p = Vec2::new(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6);
    }
    sum / total
}

/// Ridged multifractal: sharp crests where the noise crosses zero, in 0..1.
pub fn ridged(p: Vec2, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut p, mut weight) = (0.0, 1.0, 0.0, p, 1.0);
    for octave in 0..octaves {
        let ridge = 1.0 - gradient(p, seed.wrapping_add(octave)).abs();
        let ridge = ridge * ridge * weight;
        // Finer octaves add detail mostly near crests.
        weight = ridge.clamp(0.0, 1.0);
        sum += ridge * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        p = Vec2::new(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6);
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_seeded_and_continuous() {
        let points: Vec<Vec2> = (0..400)
            .map(|i| Vec2::new(i as f32 * 0.137 - 20.0, (i * 7 % 61) as f32 * 0.29 - 9.0))
            .collect();
        for &p in &points {
            for value in [gradient(p, 3), fbm(p, 3, 5)] {
                assert!((-1.01..=1.01).contains(&value), "{value} at {p}");
            }
            assert!((0.0..=1.0).contains(&ridged(p, 3, 4)));
            assert_eq!(fbm(p, 3, 5), fbm(p, 3, 5));
            let step = gradient(p + Vec2::splat(1e-3), 3) - gradient(p, 3);
            assert!(step.abs() < 0.01, "continuous at {p}");
        }
        let differs = points
            .iter()
            .filter(|&&p| fbm(p, 3, 5) != fbm(p, 4, 5))
            .count();
        assert!(differs > 390, "seeds change the noise");
        assert_eq!(
            gradient(Vec2::new(2.0, -5.0), 9),
            0.0,
            "zero on the lattice"
        );
    }
}
