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

/// How the sun pass covers a grid: parallel lines a cell apart, each stepping
/// one cell at a time along the major axis, away from the sun, and drifting
/// along the minor axis by the slope.
///
/// Line `j` at step `k` is at minor coordinate `first + j + k · slope`, where
/// cells' centres are whole numbers. It stands for the strip of light half a
/// cell to either side, which lies over two cells unless it's on the middle of
/// one, by the same share for every line of a step ([`SunLines::at`]). And a
/// cell lies between two lines and has what gets to both, by how near each
/// is, but for what's over a wall beside it ([`Strip::seen_from`]). So a beam's
/// edge is as straight as its line is, wherever that falls against the cells.
///
/// The CPU and the GPU (`sun.wesl`) do the same arithmetic.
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
    /// the drift, and one more, so every cell is between two.
    pub count: u32,
    /// Steps each line takes: the grid's side along the major axis.
    pub steps: u32,
    /// The grid's side along the minor axis.
    pub across: u32,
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
        let (steps, across) = if along_x {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        };
        let slope = -minor / major.abs();
        let drift = ((steps - 1) as f32 * slope).floor() as i32;
        Self {
            along_x,
            increasing: major < 0.0,
            slope,
            step: 1.0 / major.abs(),
            first: -drift.max(0) - 1,
            count: across + 1 + drift.unsigned_abs(),
            steps,
            across,
        }
    }

    /// Where line `line` is at step `k`: the minor coordinate of the first of
    /// the two cells its strip lies over, and how much of it is over the next
    /// one.
    pub fn at(&self, line: u32, k: u32) -> (i32, f32) {
        let drift = k as f32 * self.slope;
        let whole = drift.floor();
        (self.first + line as i32 + whole as i32, drift - whole)
    }

    /// The cell at minor coordinate `minor` that lines reach at step `k`. One
    /// just past the grid's side is the last inside; any further, `None`.
    pub fn cell(&self, minor: i32, k: u32) -> Option<IVec2> {
        if !(-1..=self.across as i32).contains(&minor) {
            return None;
        }
        let major = if self.increasing {
            k as i32
        } else {
            self.steps as i32 - 1 - k as i32
        };
        let minor = minor.clamp(0, self.across as i32 - 1);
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

/// Cells that let less than this through a step block some of what crosses
/// them as walls do, and with nothing, all of it.
pub const SOLID: f32 = 0.1;

/// How open a cell is that lets `through` of the light through: not at all if
/// it's a wall, and wholly from [`SOLID`] up.
pub fn how_open(through: f32) -> f32 {
    (through / SOLID).min(1.0)
}

/// What's left of a strip of light.
///
/// Walls cut it narrower from either side,
/// so one that's in the way at two steps, by half each, hides the same half
/// twice, or if by a different half, all of it. Media dim what's between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    /// Where what's left starts, across the strip, 0 to 1.
    pub low: f32,
    /// Where it ends.
    pub high: f32,
    /// How much of its light media have let through, 0 to 1.
    pub dimmed: f32,
}

impl Strip {
    /// A strip that nothing has been in the way of.
    pub const WHOLE: Self = Self {
        low: 0.0,
        high: 1.0,
        dimmed: 1.0,
    };

    /// The strip past two cells, that let `through` of the light through (and
    /// so are as open as that is to [`SOLID`]), `next` of it over the second.
    #[must_use]
    pub fn past(self, through: [f32; 2], next: f32) -> Self {
        let open = through.map(how_open);
        let cut = self.cut(open, next);
        let shares = [(1.0 - next) * open[0], next * open[1]];
        let all = shares[0] + shares[1];
        if all <= 0.0 {
            return cut;
        }
        let media = shares[0] * through[0].max(SOLID) + shares[1] * through[1].max(SOLID);
        Self {
            dimmed: self.dimmed * (media / all),
            ..cut
        }
    }

    /// The strip cut by two cells, `open` as much as that, `next` of it over
    /// the second.
    #[must_use]
    pub fn cut(self, open: [f32; 2], next: f32) -> Self {
        Self {
            low: self.low.max((1.0 - next) * (1.0 - open[0])),
            high: self.high.min(1.0 - next * (1.0 - open[1])),
            ..self
        }
    }

    /// How much light it has over each of two cells, `next` of it over the
    /// second.
    fn over(self, next: f32) -> [f32; 2] {
        let edge = 1.0 - next;
        let first = self.high.min(edge) - self.low;
        let second = self.high - self.low.max(edge);
        [first, second].map(|wide| wide.max(0.0) * self.dimmed)
    }

    /// What it adds to the light of each of two cells `open` as much as that,
    /// `next` of it over the second, and to the most that could be, by which to
    /// divide the sum of both strips beside a cell.
    ///
    /// All of it counts, for a soft edge, by how near its middle is to the
    /// cell's. But not what's over the other cell if that's a wall, as what a
    /// wall cuts off there isn't missing from the ground beside it.
    pub fn seen_from(self, open: [f32; 2], next: f32) -> [(f32, f32); 2] {
        let [light, most] = [self, Self::WHOLE].map(|strip| {
            let [first, second] = strip.over(next);
            [
                (1.0 - next) * (first + open[1] * second),
                next * (second + open[0] * first),
            ]
        });
        [(light[0], most[0]), (light[1], most[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

    /// Every cell has a line to either side, less than a cell away, at any
    /// angle, and each line walks away from the sun.
    #[test]
    fn every_cell_is_between_two_lines() {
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
                    for k in 0..lines.steps {
                        let (minor, next) = lines.at(line, k);
                        assert!((0.0..1.0).contains(&next));
                        // Its own cell, and the next, which it's this side of.
                        for minor in [minor, minor + 1] {
                            if (0..lines.across as i32).contains(&minor) {
                                let cell = lines.cell(minor, k).unwrap();
                                seen[(cell.y as u32 * size.x + cell.x as u32) as usize] += 1;
                            }
                        }
                    }
                }
                assert!(
                    seen.iter().all(|&n| n == 2),
                    "size {size} angle {angle}: {seen:?}"
                );
                let along = |k| {
                    let (minor, next) = lines.at(0, k);
                    let major = if lines.increasing { 1.0 } else { -1.0 } * k as f32;
                    let minor = minor as f32 + next;
                    if lines.along_x {
                        Vec2::new(major, minor)
                    } else {
                        Vec2::new(minor, major)
                    }
                };
                let way = (along(lines.steps - 1) - along(0)).normalize();
                assert!(way.dot(Vec2::from_angle(angle)) < -0.9999, "{angle}");
            }
        }
    }

    #[test]
    fn steps_are_one_cell_along_the_major_axis() {
        let lines = SunLines::new(UVec2::splat(16), 0.0);
        assert!(lines.along_x && !lines.increasing);
        assert_eq!((lines.slope.abs(), lines.step, lines.count), (0.0, 1.0, 17));
        let lines = SunLines::new(UVec2::splat(16), FRAC_PI_2);
        assert!(!lines.along_x && !lines.increasing);
        let diagonal = SunLines::new(UVec2::splat(16), FRAC_PI_4);
        assert!((diagonal.step - 2f32.sqrt()).abs() < 1e-6);
    }

    /// Walls either side of a strip hide what each is in front of, once.
    #[test]
    fn walls_cut_strips_from_either_side() {
        let left = |past: &[([f32; 2], f32)]| {
            past.iter().fold(Strip::WHOLE, |strip, &(through, next)| {
                strip.past(through, next)
            })
        };
        let light = |past: &[([f32; 2], f32)]| left(past).over(0.0)[0];
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a}, not {b}");
        close(light(&[([1.0, 1.0], 0.3)]), 1.0);
        close(light(&[([0.0, 1.0], 0.3), ([0.0, 1.0], 0.3)]), 0.3);
        close(light(&[([0.0, 1.0], 0.3), ([1.0, 0.0], 0.3)]), 0.0);
        close(light(&[([0.0, 1.0], 0.8), ([1.0, 0.0], 0.4)]), 0.4);
        close(light(&[([0.5, 0.5], 0.3), ([0.5, 0.5], 0.9)]), 0.25);
        // A window beside its frame.
        close(light(&[([0.8, 0.0], 0.25)]), 0.6);
        // Cut off beside the first cell, all of which is still lit.
        let cut = left(&[([1.0, 0.0], 0.5)]);
        let [(light, most), _] = cut.seen_from([1.0, 0.0], 0.7);
        close(light, most);
        let [(light, most), _] = cut.seen_from([1.0, 1.0], 0.7);
        close(light / most, 0.5);
    }
}
