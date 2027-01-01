//! Cone fluence `Rₙ(p, c)`, merged down from the top level to level 0 (the
//! paper's equations 14 to 17).
//!
//! In a quadrant's local frame, like [`rays`](super::rays). Cone `c` of a
//! level-`n` probe lies between its rays `c` and `c + 1`, so a level has
//! `2ⁿ` cones. `Rₙ(p, c)` is the light arriving at `p` through that cone
//! from everything beyond it, as angular fluence (radiance × angle).
//!
//! Like the rays', probes of the higher levels are on every other row (see
//! [`rays`](super::rays)). Only the level just below those has odd rows to
//! look them up from.

use glam::{IVec2, UVec2, Vec3};

use crate::scene::inside;
use crate::{Interval, Medium};

use super::rays::{RayLevel, cone_arc, ray_angle, ray_offset, row_shares, row_step, top_level};

/// One level of cone fluence: `Rₙ(p, c)` for every probe inside the grid.
#[derive(Clone, Debug)]
pub struct ConeLevel {
    n: u32,
    size: UVec2,
    values: Vec<Vec3>,
}

impl ConeLevel {
    fn new(n: u32, size: UVec2) -> Self {
        let mut level = Self {
            n,
            size,
            values: Vec::new(),
        };
        let rows = size.y as usize / row_step(n) as usize;
        level.values = vec![Vec3::ZERO; level.columns() * rows * level.cones()];
        level
    }

    /// The level, `n`.
    pub fn n(&self) -> u32 {
        self.n
    }

    /// Cones per probe: `2ⁿ`.
    pub fn cones(&self) -> usize {
        1 << self.n
    }

    fn columns(&self) -> usize {
        self.size.x.div_ceil(1 << self.n) as usize
    }

    /// Every probe of this level inside the grid.
    pub fn probes(&self) -> impl Iterator<Item = IVec2> + use<> {
        let (n, height, columns) = (self.n, self.size.y as i32, self.columns() as i32);
        (0..height)
            .step_by(row_step(n) as usize)
            .flat_map(move |y| (0..columns).map(move |a| IVec2::new(a << n, y)))
    }

    fn slot(&self, probe: IVec2, c: u32) -> usize {
        let step = row_step(self.n);
        debug_assert!(
            inside(probe, self.size) && probe.x % (1 << self.n) == 0 && probe.y % step == 0
        );
        let column = (probe.x >> self.n) as usize;
        ((probe.y / step) as usize * self.columns() + column) * self.cones() + c as usize
    }

    /// `Rₙ(probe, c)` for a probe inside the grid.
    pub fn get(&self, probe: IVec2, c: u32) -> Vec3 {
        self.values[self.slot(probe, c)]
    }
}

/// Where the cascade stops, for a light range: the levels merged and what a
/// cone sees at the stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Cone levels merged, `0..stop`.
    pub stop: u32,
    /// At the stop, a cone also sees what its two edge rays of the stop
    /// level see (`2^stop` cells), on top of the light from outside if its
    /// probe is open space. Set for a light range that stops below the top
    /// level. Without it, a probe on an even column of level `stop − 1`
    /// would lose its own top cone, which carries the light from right
    /// beside it, so a lamp's light would drop on one side of those columns
    /// and not the other: as a lamp moved, whole quadrants of its light
    /// would go dark. With it, light inside the range is as with no range,
    /// and every probe's reach ends between `2^stop` and `3 × 2^stop` cells
    /// (see `GridSettings::reach`). Past the range it can come out a little
    /// brighter than with no range: it averages the cone's two edges where
    /// the full cascade would split the cone again.
    pub stop_rays: bool,
}

impl Cut {
    /// Levels `0..top_level(width)`, the whole grid. `width`
    /// is the grid's side along the quadrant's local `+x`.
    pub fn none(width: u32) -> Self {
        Self {
            stop: top_level(width),
            stop_rays: false,
        }
    }

    /// The cut for light that travels at most about `range` cells: the
    /// fewest levels that reach it (`2^stop ≥ range`), at least 1 and at
    /// most the whole grid.
    pub fn for_range(width: u32, range: u32) -> Self {
        let top = top_level(width);
        let stop = range.max(2).next_power_of_two().ilog2();
        Self {
            stop: stop.min(top),
            stop_rays: stop < top,
        }
    }
}

/// The cone levels of one quadrant, merged down from `rays`.
pub struct Cones<'a, M, F> {
    rays: &'a [RayLevel],
    /// What the rays cross, in the quadrant's local frame.
    medium: &'a M,
    /// Levels `0..stop`; level `n` is filled once merging reaches it.
    levels: Vec<ConeLevel>,
    /// The light arriving from outside the grid through cone `c` of level
    /// `n`: the edge ring integrated over the cone's arc.
    outside: F,
    cut: Cut,
    size: UVec2,
}

impl<'a, M: Medium, F: Fn(u32, u32) -> Vec3> Cones<'a, M, F> {
    /// Merges every level, from the top down to 0.
    ///
    /// `rays` are the ray levels, 0 to the top, of `medium` in the
    /// quadrant's local frame. `outside(n, c)` gives the light from beyond
    /// the grid through cone `c` of level `n`.
    pub fn merge(rays: &'a [RayLevel], medium: &'a M, outside: F) -> Self {
        Self::merge_cut(rays, medium, Cut::none(medium.size().x), outside)
    }

    /// Merges levels `cut.stop − 1` down to 0, as for a light range. At the
    /// stop a cone continues with the light from outside if its probe is
    /// open space ([`Medium::open`]), else with none.
    ///
    /// # Panics
    ///
    /// If `cut.stop` is 0, or `rays` has no level that high.
    pub fn merge_cut(rays: &'a [RayLevel], medium: &'a M, cut: Cut, outside: F) -> Self {
        let size = medium.size();
        let top = cut.stop;
        assert!(top >= 1 && (top as usize) < rays.len(), "cut {cut:?}");
        let mut cones = Self {
            rays,
            medium,
            levels: (0..top).map(|n| ConeLevel::new(n, size)).collect(),
            outside,
            cut,
            size,
        };
        for n in (0..top).rev() {
            let mut level = ConeLevel::new(n, size);
            for probe in level.probes() {
                for c in 0..level.cones() as u32 {
                    let value = cones.merge_cone(n, probe, c);
                    let slot = level.slot(probe, c);
                    level.values[slot] = value;
                }
            }
            cones.levels[n as usize] = level;
        }
        cones
    }

    /// The merged levels, 0 to `stop − 1`.
    pub fn levels(&self) -> &[ConeLevel] {
        &self.levels
    }

    /// What ray `t` adds to cone `c` of level `n`: by now its light goes that
    /// way, so light that shines another isn't seen.
    fn seen(&self, t: &Interval, n: u32, c: u32) -> Vec3 {
        t.seen(self.medium.lobes(), ray_angle(n, c), ray_angle(n, c + 1))
    }

    /// `Rₙ(p, c)` from the levels above it: the cone split into halves, each
    /// continued by the matching cone one level up.
    fn merge_cone(&self, n: u32, p: IVec2, c: u32) -> Vec3 {
        let odd = (p.x >> n) % 2 == 1;
        if !odd && row_step(n + 1) != 1 && p.y % 2 != 0 {
            // All it needs is one level up, which has only the rows beside
            // it. Blend what each of them would merge: its ray and what's
            // at the end of it together, or a ray that stops short of a wall
            // could carry on from the row beyond.
            return self
                .rows(n + 1, p)
                .map(|(row, share)| share * self.merge_cone(n, row, c))
                .sum();
        }
        // Upper half (towards +y): level n + 1 cone 2c + 1, along ray c + 1.
        // Lower half: cone 2c, along ray c.
        [(2 * c + 1, c + 1), (2 * c, c)]
            .into_iter()
            .map(|(half, ray)| {
                let arc = cone_arc(n + 1, half);
                if odd {
                    // Equation 14: no level n + 1 probe here. Trace the
                    // cone's edge to the next column, where there is one, and
                    // continue with its cone.
                    let t = self.rays[n as usize].get(p, ray);
                    let q = p + ray_offset(n, ray);
                    arc * self.seen(&t, n + 1, half) + t.transmittance * self.lookup(n + 1, q, half)
                } else {
                    // Equations 15 to 17: p is also a level n + 1 probe.
                    // Average its own cone with the edge traced twice as far
                    // and continued from there.
                    let own = self.lookup(n + 1, p, half);
                    let t = self.rays[n as usize + 1].get(p, 2 * ray);
                    let q = p + ray_offset(n + 1, 2 * ray);
                    let far = arc * self.seen(&t, n + 1, half)
                        + t.transmittance * self.lookup(n + 1, q, half);
                    (own + far) * 0.5
                }
            })
            .sum()
    }

    /// The rows level `n` has probes on beside `p`, or `p`'s own, and what
    /// each gives it ([`row_shares`]).
    fn rows(&self, n: u32, p: IVec2) -> impl Iterator<Item = (IVec2, f32)> + use<M, F> {
        let [low, high] = if row_step(n) == 1 || p.y % 2 == 0 {
            [(p, 1.0), (p, 0.0)]
        } else {
            let [low, high] = row_shares(self.medium, p);
            [(p - IVec2::Y, low), (p + IVec2::Y, high)]
        };
        [low, high].into_iter().filter(|&(_, share)| share > 0.0)
    }

    /// `Rₙ(q, c)` for any probe position.
    ///
    /// - Outside the grid, it's the light from outside: past the right edge
    ///   exactly, and above or below the grid nearly so, since a probe there
    ///   is only reached by cones heading away from the grid.
    /// - At the stop inside the grid, it's the light from outside where the
    ///   probe is open space and zero elsewhere. At the top level, with no
    ///   range, that's as in the paper: its only probe there is in column
    ///   0, and column 0 at any level is read only by column 0 one level
    ///   down. No cell reads column 0 of level 0 (each reads the probe one
    ///   cell along), so the value never reaches the output. With a range
    ///   (`Cut::stop_rays`), what the stop level's rays see is added.
    /// - Otherwise it's the merged value, or on an odd row of a level that
    ///   has only even ones, the merged values beside it.
    pub fn lookup(&self, n: u32, q: IVec2, c: u32) -> Vec3 {
        if !inside(q, self.size) {
            return (self.outside)(n, c);
        }
        if n as usize == self.levels.len() {
            let sky = if self.medium.open(q) {
                (self.outside)(n, c)
            } else {
                Vec3::ZERO
            };
            if !self.cut.stop_rays {
                return sky;
            }
            // The cone's arc times what its edge rays at this level see,
            // out to 2^stop past `q`.
            let rays = &self.rays[n as usize];
            let edges: Vec3 = self
                .rows(n, q)
                .map(|(row, share)| {
                    let edges = [rays.get(row, c), rays.get(row, c + 1)];
                    share * edges.iter().map(|t| self.seen(t, n, c)).sum::<Vec3>()
                })
                .sum();
            return sky + cone_arc(n, c) * 0.5 * edges;
        }
        self.rows(n, q)
            .map(|(row, share)| share * self.levels[n as usize].get(row, c))
            .sum()
    }
}
