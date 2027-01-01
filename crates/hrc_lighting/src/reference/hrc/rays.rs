//! Ray intervals `Tₙ(p, k)`: levels 0 to 2 traced directly, the rest built
//! by joining shorter rays (the paper's section 4.1, equations 18 to 20).
//!
//! Everything here is in a quadrant's local frame, gathering from local
//! `+x`. Probes sit on the lattice of cell centres: probe `(x, y)` is at the
//! centre of local cell `(x, y)`. A level-`n` probe has `x` a multiple of
//! `2ⁿ` and any `y`, and `2ⁿ + 1` rays, ray `k` ending at `p + vₙ(k)` with
//! `vₙ(k) = (2ⁿ, 2k − 2ⁿ)`: the ray ends are evenly spaced, two cells
//! apart, on the column `2ⁿ` to the right. Ray 0 points 45° towards `−y`,
//! ray `2ⁿ` 45° towards `+y`.
//!
//! # Every other row
//!
//! From level [`HALVED_LEVEL`] up, probes have even `y` only, which the paper
//! doesn't do. Ray ends are two rows apart whatever the level, so probes one
//! row apart see nearly the same light from that far off: half of them are
//! enough. Above level 0 every `vₙ(k)` climbs an even number of rows, so
//! rays and cones from even rows only ever lead to even rows, and the levels
//! above join and merge as they would with every row.
//!
//! Where rows first halve, a ray blends in the rays a row to each side
//! (`halve`), so nothing a row high falls between two probes. Where they
//! come back, one level down, an odd row blends the even rows beside it
//! ([`row_shares`]). Neither blends across a wall.

use glam::{IVec2, UVec2, Vec2, Vec3};

use crate::aim::Sight;
use crate::scene::inside;
use crate::{Interval, Lobe, Medium, march};

/// Levels traced directly. Above this they are built from shorter rays.
pub const TRACED_LEVELS: u32 = 2;

/// The first level whose probes, for rays and cones, are on every other row.
///
/// It's `HALVED_LEVEL` in `cascade.wesl` too. Must be above [`TRACED_LEVELS`]: only
/// joined rays can be halved. A level lower saves a little more, but softens
/// light through openings two cells wide.
pub const HALVED_LEVEL: u32 = 4;

/// Rows from one of level `n`'s probes to the next.
pub fn row_step(n: u32) -> i32 {
    if n >= HALVED_LEVEL { 2 } else { 1 }
}

/// How much light a cell lets through, in the channel it blocks least: 1
/// where there's nothing, or outside the grid, and 0 in a wall.
fn clear(medium: &impl Medium, cell: IVec2) -> f32 {
    (-medium.get(cell).absorption.min_element()).exp()
}

/// What an odd row's probe takes from the even rows above and below it.
///
/// They're at `(x, y − 1)` and `(x, y + 1)`, of a level that has only those. They share
/// by how clear they are, so floor beside a wall takes its light from the
/// other side, and rows outside the grid give nothing.
pub fn row_shares(medium: &impl Medium, probe: IVec2) -> [f32; 2] {
    let share = |cell: IVec2| {
        if inside(cell, medium.size()) {
            // Never quite nothing, so there's always something to divide by.
            clear(medium, cell) + 1e-4
        } else {
            0.0
        }
    };
    let (low, high) = (share(probe - IVec2::Y), share(probe + IVec2::Y));
    [low / (low + high), high / (low + high)]
}

/// The top level of a grid `width` cells along local `+x`: the first whose
/// probes are `width` or more apart, so its only column is column 0.
/// `log₂(width)` for a power of two, else rounded up.
pub fn top_level(width: u32) -> u32 {
    width.next_power_of_two().ilog2()
}

/// `vₙ(k)`: the offset from a level-`n` probe to the end of its ray `k`.
pub fn ray_offset(n: u32, k: u32) -> IVec2 {
    let s = 1 << n;
    IVec2::new(s, 2 * k as i32 - s)
}

/// The local angle of ray `k` at level `n`, from `−π/4` to `π/4`.
pub fn ray_angle(n: u32, k: u32) -> f32 {
    let v = ray_offset(n, k).as_vec2();
    v.y.atan2(v.x)
}

/// `Aₙ(c)` (equation 13): the angular size of cone `c` at level `n`, which
/// lies between rays `c` and `c + 1`. The `2ⁿ` cones of a level add up to
/// `π/2`.
pub fn cone_arc(n: u32, c: u32) -> f32 {
    ray_angle(n, c + 1) - ray_angle(n, c)
}

/// The centre of a probe's cell, in cells.
pub fn centre(probe: IVec2) -> Vec2 {
    probe.as_vec2() + 0.5
}

/// One level of ray intervals: `Tₙ(p, k)` for every probe and ray.
///
/// Rows run past the grid by `2ⁿ + 1` on each side, because the joins of
/// the next level up read rays that start there and reach into the grid. A
/// ray starting further out can't reach the grid, so reading one gives
/// [`Interval::EMPTY`], exactly. So do probes at or past the right edge,
/// whose rays point away from the grid. Levels on every other row leave out
/// the last of those rows, which is odd and out of reach.
#[derive(Clone, Debug)]
pub struct RayLevel {
    n: u32,
    size: UVec2,
    margin: i32,
    /// Rows from one probe to the next.
    step: i32,
    intervals: Vec<Interval>,
}

impl RayLevel {
    fn new(n: u32, size: UVec2, step: i32) -> Self {
        let margin = (1 << n) + if step == 1 { 1 } else { 0 };
        let mut level = Self {
            n,
            size,
            margin,
            step,
            intervals: Vec::new(),
        };
        level.intervals = vec![Interval::EMPTY; level.columns() * level.rows() * level.rays()];
        level
    }

    /// The level, `n`.
    pub fn n(&self) -> u32 {
        self.n
    }

    /// Rays per probe: `2ⁿ + 1`.
    pub fn rays(&self) -> usize {
        (1 << self.n) + 1
    }

    /// Probe columns inside the grid: `width / 2ⁿ`, rounded up.
    fn columns(&self) -> usize {
        self.size.x.div_ceil(1 << self.n) as usize
    }

    /// Stored rows, including the margins.
    fn rows(&self) -> usize {
        (self.size.y as usize + 2 * self.margin as usize).div_ceil(self.step as usize)
    }

    /// Every stored probe, row by row: the in-grid columns and the margin
    /// rows.
    pub fn probes(&self) -> impl Iterator<Item = IVec2> + use<> {
        let (n, margin, height, columns) =
            (self.n, self.margin, self.size.y as i32, self.columns());
        (-margin..height + margin)
            .step_by(self.step as usize)
            .flat_map(move |y| (0..columns as i32).map(move |a| IVec2::new(a << n, y)))
    }

    fn slot(&self, probe: IVec2, k: u32) -> Option<usize> {
        let row = probe.y + self.margin;
        debug_assert!(
            probe.x % (1 << self.n) == 0 && row % self.step == 0,
            "{probe} is not a level {} probe",
            self.n
        );
        debug_assert!((k as usize) < self.rays(), "ray {k} at level {}", self.n);
        let row = row.div_euclid(self.step);
        if probe.x < 0 || probe.x >= self.size.x as i32 || row < 0 || row as usize >= self.rows() {
            return None;
        }
        let column = (probe.x >> self.n) as usize;
        Some((row as usize * self.columns() + column) * self.rays() + k as usize)
    }

    /// `Tₙ(probe, k)`: the interval from `probe` to `probe + vₙ(k)`.
    pub fn get(&self, probe: IVec2, k: u32) -> Interval {
        self.slot(probe, k)
            .map_or(Interval::EMPTY, |i| self.intervals[i])
    }

    fn set(&mut self, probe: IVec2, k: u32, interval: Interval) {
        let i = self.slot(probe, k).expect("probe is stored");
        self.intervals[i] = interval;
    }
}

/// Every level of ray intervals for `medium`, from 0 up to the top
/// ([`top_level`] of its width): rays only cross the grid along local `+x`,
/// so its height adds rows, not levels.
pub fn ray_levels(medium: &impl Medium) -> Vec<RayLevel> {
    levels_stepping(medium, row_step)
}

/// [`ray_levels`], with level `n`'s probes `step(n)` rows apart.
fn levels_stepping(medium: &impl Medium, step: impl Fn(u32) -> i32) -> Vec<RayLevel> {
    let size = medium.size();
    let top = top_level(size.x);
    let mut levels: Vec<RayLevel> = Vec::with_capacity(top as usize + 1);
    for n in 0..=top {
        let mut level = RayLevel::new(n, size, step(n));
        for probe in level.probes() {
            for k in 0..level.rays() as u32 {
                let interval = match levels.last() {
                    Some(below) if n > TRACED_LEVELS && below.step < level.step => {
                        halve(medium, below, probe, k)
                    }
                    Some(below) if n > TRACED_LEVELS => extend(below, probe, k, medium.lobes()),
                    _ => {
                        let end = centre(probe + ray_offset(n, k));
                        march(medium, centre(probe), end)
                    }
                };
                level.set(probe, k, interval);
            }
        }
        levels.push(level);
    }
    levels
}

/// `Tₙ₊₁(p, k)` from level `n` (`below`).
///
/// Even `k` (equation 18) is exact: the ray is two level-`n` rays end to end
/// in the same direction. Odd `k` has no level-`n` direction, so it averages
/// the two bent paths that end in the right place, each a step along
/// direction `k ± ½` and then one along `k ∓ ½` (equations 19 and 20).
fn extend(below: &RayLevel, p: IVec2, k: u32, lobes: &[Lobe]) -> Interval {
    let n = below.n();
    let sight = Some(&Sight { lobes, n: n + 1, k });
    if k.is_multiple_of(2) {
        let half = k / 2;
        below
            .get(p, half)
            .then_in(below.get(p + ray_offset(n, half), half), sight)
    } else {
        let (low, high) = (k / 2, k / 2 + 1);
        let via_high = below
            .get(p, high)
            .then_in(below.get(p + ray_offset(n, high), low), sight);
        let via_low = below
            .get(p, low)
            .then_in(below.get(p + ray_offset(n, low), high), sight);
        Interval {
            radiance: (via_high.radiance + via_low.radiance) * 0.5,
            transmittance: (via_high.transmittance + via_low.transmittance) * 0.5,
            aimed: via_high
                .aimed
                .times(0.5)
                .and(via_low.aimed.times(0.5), sight),
        }
    }
}

/// `Tₙ₊₁(p, k)` from level `n` (`below`), where level `n + 1` is the first on
/// every other row: half the ray itself ([`extend`]) and a quarter each of
/// the ones a row to either side, which no longer have probes of their own.
///
/// Only as far as both its ends are clear. A ray ending inside a wall joins
/// one starting there, and blended with their neighbours, which end and start
/// on either side of the wall, the two would carry light through it. Rays
/// that never touch the grid stay empty, whatever is beside them.
///
/// But a ray ending in a wall still blends the light of neighbours that end
/// in it too, which has nowhere further to go. Without that, a lamp in front
/// of the wall was seen on every other row only, and pulsed as it moved. Not
/// where they end in a lamp, as far as that is what they see.
fn halve(medium: &impl Medium, below: &RayLevel, p: IVec2, k: u32) -> Interval {
    let end = p + ray_offset(below.n() + 1, k);
    if p.y.max(end.y) < 0 || p.y.min(end.y) >= below.size.y as i32 {
        return Interval::EMPTY;
    }
    let (starts, ends) = (clear(medium, p), clear(medium, end));
    let beside = 0.25 * starts * ends;
    let lobes = medium.lobes();
    let own = extend(below, p, k, lobes);
    let low = extend(below, p - IVec2::Y, k, lobes);
    let high = extend(below, p + IVec2::Y, k, lobes);
    // How much of what the rays see is brighter than what this one ends in.
    let stop = medium.get(end);
    let glow = (stop.emission / stop.absorption.max(Vec3::splat(1e-6))).max_element();
    let light = |t: &Interval| t.radiance + t.aimed.light;
    let most = light(&own).max(light(&low)).max(light(&high));
    let over = (1.0 - glow / most.max_element().max(1e-20)).max(0.0);
    let blocked = |side: IVec2| 1.0 - clear(medium, end + side);
    let past = 0.25 * starts * (1.0 - ends) * over;
    let from_low = beside + past * blocked(IVec2::NEG_Y);
    let from_high = beside + past * blocked(IVec2::Y);
    let n = below.n() + 1;
    let sight = Some(&Sight { lobes, n, k });
    Interval {
        aimed: (own.aimed.times(1.0 - from_low - from_high))
            .and(low.aimed.times(from_low), sight)
            .and(high.aimed.times(from_high), sight),
        radiance: own.radiance * (1.0 - from_low - from_high)
            + low.radiance * from_low
            + high.radiance * from_high,
        transmittance: own.transmittance * (1.0 - 2.0 * beside)
            + (low.transmittance + high.transmittance) * beside,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LightMaterial, Scene};
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn ray_ends_are_two_cells_apart() {
        assert_eq!(ray_offset(0, 0), IVec2::new(1, -1));
        assert_eq!(ray_offset(0, 1), IVec2::new(1, 1));
        assert_eq!(ray_offset(3, 0), IVec2::new(8, -8));
        assert_eq!(ray_offset(3, 4), IVec2::new(8, 0));
        assert_eq!(ray_offset(3, 5), IVec2::new(8, 2));
        // Two rays at level n end where one at level n + 1 does.
        for k in 0..=8 {
            assert_eq!(ray_offset(3, k) * 2, ray_offset(4, 2 * k));
        }
    }

    #[test]
    fn cones_cover_the_quadrant_symmetrically() {
        for n in 0..8 {
            let cones = 1 << n;
            let total: f32 = (0..cones).map(|c| cone_arc(n, c)).sum();
            assert!((total - FRAC_PI_2).abs() < 1e-5, "level {n}: {total}");
            for c in 0..cones {
                assert!((cone_arc(n, c) - cone_arc(n, cones - 1 - c)).abs() < 1e-6);
            }
            // Splitting a cone in two gives the two cones above it.
            for c in 0..cones {
                let halves = cone_arc(n + 1, 2 * c) + cone_arc(n + 1, 2 * c + 1);
                assert!((cone_arc(n, c) - halves).abs() < 1e-6);
            }
        }
    }

    fn busy_scene() -> Scene {
        let mut scene = Scene::new(32);
        scene.fill_rect(IVec2::new(10, 3), IVec2::new(12, 20), LightMaterial::wall());
        scene.fill_circle(
            Vec2::new(20.0, 12.0),
            4.0,
            LightMaterial::lamp(Vec3::new(2.0, 1.0, 0.5)),
        );
        scene.fill_circle(
            Vec2::new(8.0, 24.0),
            6.0,
            LightMaterial::medium(Vec3::splat(0.8)),
        );
        scene.fill_rect(
            IVec2::new(2, 8),
            IVec2::new(30, 9),
            LightMaterial::glow(Vec3::splat(0.2)),
        );
        scene
    }

    /// Rays whose direction is also a direction at level 2 are built only
    /// from straight joins (equation 18), so they match tracing exactly.
    #[test]
    fn straight_joins_match_tracing() {
        let scene = busy_scene();
        // On every row: halving blends rays with their neighbours.
        let levels = levels_stepping(&scene, |_| 1);
        assert_eq!(levels.len(), 6);
        for level in &levels[3..] {
            let n = level.n();
            let stride = 1 << (n - TRACED_LEVELS);
            for probe in level.probes() {
                for k in (0..level.rays() as u32).step_by(stride) {
                    let joined = level.get(probe, k);
                    let traced = march(&scene, centre(probe), centre(probe + ray_offset(n, k)));
                    let error = (joined.radiance - traced.radiance).abs().max_element()
                        + (joined.transmittance - traced.transmittance)
                            .abs()
                            .max_element();
                    assert!(
                        error < 1e-4,
                        "level {n} {probe} ray {k}: {joined:?} vs {traced:?}"
                    );
                }
            }
        }
    }

    /// Bent paths are approximations, but in a smooth medium they stay close
    /// to the straight ray: within a few percent, as they're at most about
    /// 3% longer. Only rays well inside the grid count, since a bent path
    /// can leave the grid where the straight one doesn't.
    #[test]
    fn bent_joins_approximate_tracing() {
        let mut scene = Scene::new(32);
        scene.fill_rect(
            IVec2::ZERO,
            IVec2::splat(32),
            LightMaterial {
                emission: Vec3::splat(0.05),
                absorption: Vec3::splat(0.02),
            },
        );
        let well_inside = |p: IVec2| p.x < 31 && p.y >= 1 && p.y < 31;
        let levels = levels_stepping(&scene, |_| 1);
        for level in &levels[3..] {
            for probe in level.probes().filter(|&p| well_inside(p)) {
                for k in 0..level.rays() as u32 {
                    let joined = level.get(probe, k);
                    let end = probe + ray_offset(level.n(), k);
                    if !well_inside(end) {
                        continue;
                    }
                    let traced = march(&scene, centre(probe), centre(end));
                    let error = (joined.radiance - traced.radiance).abs().max_element();
                    assert!(
                        error < 0.04 * traced.radiance.max_element() + 1e-4,
                        "{error}"
                    );
                }
            }
        }
    }

    /// Where rows halve, a ray is its own path and its neighbours', a
    /// quarter each, but its own alone if it starts or ends in a wall. Above
    /// that, rays join as they do on every row.
    #[test]
    fn halved_rows_blend_the_rows_between() {
        let mut scene = busy_scene();
        // Through some of the level's probes: its columns are 8 apart.
        scene.fill_rect(IVec2::new(4, 26), IVec2::new(28, 27), LightMaterial::wall());
        let every = levels_stepping(&scene, |_| 1);
        let halved = ray_levels(&scene);
        let n = HALVED_LEVEL as usize;
        let (mut blended, mut alone) = (0, 0);
        for probe in halved[n].probes() {
            assert_eq!(probe.y % 2, 0, "{probe}");
            for k in 0..halved[n].rays() as u32 {
                let end = probe + ray_offset(HALVED_LEVEL, k);
                if !inside(probe, scene.size()) || !inside(end, scene.size()) {
                    continue;
                }
                let at = |y: i32| every[n].get(probe + IVec2::Y * y, k).radiance;
                let wall = |cell| scene.get(cell) == LightMaterial::wall();
                let want = if wall(probe) || wall(end) {
                    alone += 1;
                    at(0)
                } else if scene.get(probe).absorption == Vec3::ZERO
                    && scene.get(end).absorption == Vec3::ZERO
                {
                    blended += 1;
                    0.5 * at(0) + 0.25 * (at(-1) + at(1))
                } else {
                    continue;
                };
                let got = halved[n].get(probe, k).radiance;
                assert!((got - want).abs().max_element() < 1e-5, "{probe} ray {k}");
            }
        }
        assert!(blended > 100 && alone > 10, "{blended}, {alone}");
        let p = IVec2::new(0, 12);
        assert_eq!(halved[n + 1].get(p, 5), extend(&halved[n], p, 5, &[]));
    }

    /// An odd row beside a wall takes the row on its other side, the grid's
    /// last row the one inside, and any other row both alike.
    #[test]
    fn odd_rows_share_the_clear_rows_beside_them() {
        let mut scene = Scene::new(16);
        scene.fill_rect(IVec2::new(0, 4), IVec2::new(16, 5), LightMaterial::wall());
        let shares = |y| row_shares(&scene, IVec2::new(8, y));
        assert!(shares(5)[1] > 0.999, "{:?}", shares(5));
        assert!(shares(3)[0] > 0.999, "{:?}", shares(3));
        assert_eq!(shares(15), [1.0, 0.0]);
        assert_eq!(shares(9), [0.5, 0.5]);
    }

    /// Rays from rows too far outside the grid to reach it read as empty,
    /// and the stored margin rows really do reach into it.
    #[test]
    fn margins_cover_every_ray_that_reaches_the_grid() {
        let mut scene = Scene::new(16);
        scene.fill_rect(
            IVec2::ZERO,
            IVec2::splat(16),
            LightMaterial::glow(Vec3::ONE),
        );
        let levels = ray_levels(&scene);
        for level in &levels {
            let n = level.n();
            let reach = 1 << n;
            // The last row whose ray can reach the grid is stored and lit
            // (except at the top level, where that ray ends past the grid's
            // right edge).
            if reach < 16 {
                let edge = IVec2::new(0, -reach);
                assert!(
                    level.get(edge, level.rays() as u32 - 1).radiance.x > 0.0,
                    "level {n}"
                );
            }
            // Past the margin, everything is empty, and so is the truth.
            let outside = IVec2::new(0, -reach - 2);
            for k in 0..level.rays() as u32 {
                assert_eq!(level.get(outside, k), Interval::EMPTY);
                let traced = march(&scene, centre(outside), centre(outside + ray_offset(n, k)));
                assert_eq!(traced, Interval::EMPTY, "level {n} ray {k}");
            }
        }
    }
}
