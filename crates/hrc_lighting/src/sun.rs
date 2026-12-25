//! Direct sunlight: light from one narrow, bright direction, which the
//! cascade's angular resolution can't hold, so it gets its own pass.
//!
//! The pass follows the light along parallel lines from the sun's side of
//! the grid ([`SunLines`]). A cell's *visibility* is how much of the sun's
//! light gets to it along its line from the grid's edge. Inside the grid
//! that's exact: walls, glass, smoke and other parts of the hull all shade
//! it, open space included. Past the edge nothing is checked: a line starts
//! in full sun where its first cell is open space
//! ([`Scene::set_open`](crate::Scene::set_open)) and in none where it's inside
//! the hull. The grid's margin past the screen decides how far upwind
//! shadows are seen.
//!
//! A single visibility per cell, not one per channel: glass that tints the
//! sun isn't supported, so a cell's absorption counts as the mean of its
//! channels.

use glam::{IVec2, UVec2, Vec2, Vec3};

/// The sun, as one grid sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// The direction towards the sun, as an angle in the grid's frame
    /// (radians, from `+x` towards `+y`, as for [`EdgeRing`](crate::EdgeRing)).
    pub angle: f32,
    /// The fluence a cell in full sun gets from it, RGB: the sun's radiance
    /// times its angular width.
    pub light: Vec3,
    /// Light that sunlit cells send back out, as emission per unit length
    /// per unit of the sun's fluence they get: the floor's bounce, which
    /// the cascade then spreads round the room. 0 for none. Open space
    /// sends none, having nothing to scatter off.
    pub bounce: f32,
}

/// How the sun pass covers a grid: parallel lines, each stepping one cell
/// at a time along the major axis, away from the sun, and drifting along
/// the minor axis by the slope. At every step each line is in a different
/// cell, and together they're in every cell of that column (or row), so
/// each cell is visited exactly once, by one line.
///
/// Line `j` at step `k` is in minor coordinate
/// `first + j + round(k · slope)`, rounding half to even: the same
/// arithmetic on the CPU and the GPU (`sun.wesl`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunLines {
    /// Whether lines step along `x` (else `y`).
    pub along_x: bool,
    /// Whether steps go towards increasing major coordinate.
    pub increasing: bool,
    /// Change in the minor coordinate per step, between −1 and 1.
    pub slope: f32,
    /// Distance travelled per step, in cells: between 1 and √2.
    pub step: f32,
    /// The minor coordinate of line 0 at step 0.
    pub first: i32,
    /// How many lines cover the grid: its side along the minor axis plus
    /// the drift.
    pub count: u32,
    /// Steps each line takes: the grid's side along the major axis.
    pub steps: u32,
}

impl SunLines {
    /// The lines for a grid of `size` lit from `angle` (towards the sun).
    pub fn new(size: UVec2, angle: f32) -> Self {
        let towards = Vec2::from_angle(angle);
        let along_x = towards.x.abs() >= towards.y.abs();
        let (major, minor) = if along_x {
            (towards.x, towards.y)
        } else {
            (towards.y, towards.x)
        };
        let (steps, across) = Self::sides(along_x, size);
        let slope = -minor / major.abs();
        let drift = Self::offset(steps - 1, slope);
        Self {
            along_x,
            increasing: major < 0.0,
            slope,
            step: 1.0 / major.abs(),
            first: -drift.max(0),
            count: across + drift.unsigned_abs(),
            steps,
        }
    }

    /// The grid's sides along the major and minor axes.
    fn sides(along_x: bool, size: UVec2) -> (u32, u32) {
        if along_x {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        }
    }

    /// How far a line has drifted along the minor axis by step `k`.
    fn offset(k: u32, slope: f32) -> i32 {
        (k as f32 * slope).round_ties_even() as i32
    }

    /// The cell line `line` is in at step `k`, or `None` where it's outside
    /// a grid of `size`.
    pub fn cell(&self, size: UVec2, line: u32, k: u32) -> Option<IVec2> {
        let (steps, across) = Self::sides(self.along_x, size);
        let major = if self.increasing {
            k as i32
        } else {
            steps as i32 - 1 - k as i32
        };
        let minor = self.first + line as i32 + Self::offset(k, self.slope);
        if !(0..across as i32).contains(&minor) {
            return None;
        }
        Some(if self.along_x {
            IVec2::new(major, minor)
        } else {
            IVec2::new(minor, major)
        })
    }
}

/// How much light gets through one step of a cell with `absorption`: its
/// channels' mean, over `step` cells.
pub fn step_transmittance(absorption: Vec3, step: f32) -> f32 {
    (-((absorption.x + absorption.y + absorption.z) / 3.0 * step)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

    /// Every cell is visited exactly once, at any angle, and each line
    /// walks away from the sun.
    #[test]
    fn lines_cover_every_cell_once() {
        for size in [
            UVec2::splat(4),
            UVec2::splat(16),
            UVec2::splat(64),
            UVec2::new(32, 8),
            UVec2::new(4, 16),
        ] {
            for i in 0..97 {
                let angle = i as f32 / 97.0 * TAU;
                let lines = SunLines::new(size, angle);
                let mut seen = vec![0u32; (size.x * size.y) as usize];
                for line in 0..lines.count {
                    let mut last: Option<IVec2> = None;
                    for k in 0..lines.steps {
                        let Some(cell) = lines.cell(size, line, k) else {
                            continue;
                        };
                        seen[(cell.y as u32 * size.x + cell.x as u32) as usize] += 1;
                        if let Some(last) = last {
                            let moved = (cell - last).as_vec2();
                            assert!(
                                moved.dot(Vec2::from_angle(angle)) < 0.0,
                                "line {line} moves towards the sun at {angle}"
                            );
                        }
                        last = Some(cell);
                    }
                }
                assert!(
                    seen.iter().all(|&n| n == 1),
                    "size {size} angle {angle}: {seen:?}"
                );
            }
        }
    }

    #[test]
    fn steps_are_one_cell_along_the_major_axis() {
        let lines = SunLines::new(UVec2::splat(16), 0.0);
        assert!(lines.along_x && !lines.increasing);
        assert_eq!((lines.slope.abs(), lines.step, lines.count), (0.0, 1.0, 16));
        let lines = SunLines::new(UVec2::splat(16), FRAC_PI_2);
        assert!(!lines.along_x && !lines.increasing);
        let diagonal = SunLines::new(UVec2::splat(16), FRAC_PI_4);
        assert!((diagonal.step - 2f32.sqrt()).abs() < 1e-6);
        assert_eq!(diagonal.count, 31);
    }
}
