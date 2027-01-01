//! Exact integration along a straight segment through the scene's cells.

use glam::{IVec2, Vec2};

use crate::{Interval, Medium};

/// Below this transmittance (in every channel), nothing further along a ray
/// can matter, so marching stops.
const CUTOFF: f32 = 1e-7;

/// Integrates the segment from `from` to `to` (in cells) through `scene`.
///
/// It goes cell by cell (the Amanatides and Woo DDA). Each cell's piece is integrated
/// exactly. The parts of the segment outside the grid are empty space.
///
/// The result describes light travelling from `to` towards `from`: `from` is
/// the near end.
pub fn march(scene: &impl Medium, from: Vec2, to: Vec2) -> Interval {
    let delta = to - from;
    let length = delta.length();
    if length <= 0.0 {
        return Interval::EMPTY;
    }
    let dir = delta / length;
    let size = scene.size().as_vec2();
    let Some((t_start, t_end)) = clip(from, dir, length, size) else {
        return Interval::EMPTY;
    };

    let start = from + dir * t_start;
    let last = scene.size().as_ivec2() - 1;
    let mut cell = start.floor().as_ivec2().clamp(IVec2::ZERO, last);
    let step = IVec2::new(sign(dir.x), sign(dir.y));
    let t_delta = Vec2::ONE / dir.abs();
    // Distance along the ray to the next vertical and horizontal cell edge.
    let mut t_next_edge = Vec2::new(
        t_start + first_edge(start.x, cell.x, dir.x),
        t_start + first_edge(start.y, cell.y, dir.y),
    );

    let mut t = t_start;
    let mut result = Interval::EMPTY;
    loop {
        let t_leave = t_next_edge.min_element().min(t_end);
        let piece = Interval::through_cell(scene.get(cell), (t_leave - t).max(0.0));
        result = result.then(piece.aimed(scene.tag(cell)));
        t = t_leave;
        if t >= t_end || result.transmittance.max_element() < CUTOFF {
            return result;
        }
        if t_next_edge.x < t_next_edge.y {
            cell.x += step.x;
            t_next_edge.x += t_delta.x;
        } else {
            cell.y += step.y;
            t_next_edge.y += t_delta.y;
        }
        if !scene.contains(cell) {
            return result;
        }
    }
}

/// The distance from `origin` along `dir` to the edge of a grid of `size`
/// grid. `origin` must be inside the grid.
pub fn distance_to_exit(origin: Vec2, dir: Vec2, size: Vec2) -> f32 {
    let exit = |o: f32, d: f32, size: f32| {
        if d > 0.0 {
            (size - o) / d
        } else if d < 0.0 {
            -o / d
        } else {
            f32::INFINITY
        }
    };
    exit(origin.x, dir.x, size.x)
        .min(exit(origin.y, dir.y, size.y))
        .max(0.0)
}

/// Clips the ray `origin + t·dir`, `t` in `[0, length]`, to the grid box
/// `[0, size.x] × [0, size.y]` (Liang and Barsky). `None` when it misses.
fn clip(origin: Vec2, dir: Vec2, length: f32, size: Vec2) -> Option<(f32, f32)> {
    let mut t0: f32 = 0.0;
    let mut t1 = length;
    for (o, d, size) in [(origin.x, dir.x, size.x), (origin.y, dir.y, size.y)] {
        if d == 0.0 {
            if o < 0.0 || o > size {
                return None;
            }
        } else {
            let a = -o / d;
            let b = (size - o) / d;
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    (t0 < t1).then_some((t0, t1))
}

fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// Distance along a ray from `p` (in cell `cell` on this axis) to its first
/// cell edge on this axis.
fn first_edge(p: f32, cell: i32, d: f32) -> f32 {
    if d > 0.0 {
        (cell as f32 + 1.0 - p) / d
    } else if d < 0.0 {
        (cell as f32 - p) / d
    } else {
        f32::INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LightMaterial, Scene};
    use glam::Vec3;

    fn close(a: Interval, b: Interval, tolerance: f32) -> bool {
        (a.radiance - b.radiance).abs().max_element() <= tolerance
            && (a.transmittance - b.transmittance).abs().max_element() <= tolerance
    }

    fn uniform(size: u32, m: LightMaterial) -> Scene {
        let mut scene = Scene::new(size);
        scene.fill_rect(IVec2::ZERO, IVec2::splat(size as i32), m);
        scene
    }

    #[test]
    fn empty_scene_gives_empty_interval() {
        let scene = Scene::new(8);
        assert_eq!(
            march(&scene, Vec2::new(0.5, 0.5), Vec2::new(7.5, 3.2)),
            Interval::EMPTY
        );
    }

    /// In a uniform medium every cell's pieces must add up to the whole
    /// length, at any angle.
    #[test]
    fn lengths_add_up_at_every_angle() {
        let m = LightMaterial {
            emission: Vec3::new(0.3, 0.6, 0.9),
            absorption: Vec3::new(0.05, 0.1, 0.2),
        };
        let scene = uniform(16, m);
        let from = Vec2::new(8.3, 7.9);
        for k in 0..64 {
            let angle = k as f32 / 64.0 * std::f32::consts::TAU + 0.01;
            let to = from + Vec2::from_angle(angle) * 6.5;
            let marched = march(&scene, from, to);
            let exact = Interval::through_cell(m, 6.5);
            assert!(
                close(marched, exact, 1e-4),
                "angle {angle}: {marched:?} vs {exact:?}"
            );
        }
    }

    #[test]
    fn outside_the_grid_is_clipped() {
        let m = LightMaterial::glow(Vec3::ONE);
        let scene = uniform(8, m);
        // Starts 2 cells left of the grid and ends 3 cells right of it.
        let marched = march(&scene, Vec2::new(-2.0, 4.5), Vec2::new(11.0, 4.5));
        assert!((marched.radiance.x - 8.0).abs() < 1e-5, "{marched:?}");
        // Misses the grid entirely.
        let missed = march(&scene, Vec2::new(-2.0, -1.0), Vec2::new(10.0, -1.0));
        assert_eq!(missed, Interval::EMPTY);
    }

    #[test]
    fn near_cells_come_first() {
        let mut scene = Scene::new(8);
        scene.set(IVec2::new(2, 4), LightMaterial::wall());
        scene.set(IVec2::new(5, 4), LightMaterial::lamp(Vec3::ONE));
        let from_left = march(&scene, Vec2::new(0.5, 4.5), Vec2::new(7.5, 4.5));
        let from_right = march(&scene, Vec2::new(7.5, 4.5), Vec2::new(0.5, 4.5));
        assert_eq!(from_left.radiance, Vec3::ZERO);
        assert!(from_right.radiance.x > 0.99, "{from_right:?}");
    }

    #[test]
    fn exits_the_grid_at_the_edge() {
        let d = distance_to_exit(Vec2::new(2.0, 3.0), Vec2::X, Vec2::splat(8.0));
        assert_eq!(d, 6.0);
        let d = distance_to_exit(
            Vec2::new(2.0, 3.0),
            Vec2::new(-1.0, -1.0).normalize(),
            Vec2::splat(8.0),
        );
        assert!((d - 2.0 * 2f32.sqrt()).abs() < 1e-5);
    }
}
