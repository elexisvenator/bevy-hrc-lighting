//! Holographic radiance cascades on the CPU: the paper's algorithm (Freeman,
//! Sannikov and Margel 2025, section 4), transcribed plainly.
//!
//! For each of the four [`Quadrant`]s, in its local frame:
//!
//! 1. [`rays`]: trace ray intervals for levels 0 to 2, then build every
//!    longer ray by joining shorter ones (equations 18 to 20).
//! 2. [`cones`]: merge cone fluence down from the top level to level 0
//!    (equations 14 to 17). Lookups outside the grid read the edge ring.
//! 3. Each cell takes level 0's single cone from the probe one cell along
//!    local `+x`. The offset stops the 45° rays of neighbouring quadrants
//!    counting twice.
//!
//! Then the quadrants are summed and [`blur`]red (equation 21).
//!
//! One thing isn't the paper's: from level [`rays::HALVED_LEVEL`] up, probes
//! are on every other row, for half the work and storage (see [`rays`]).
//!
//! Every step's intermediate values are public, so the GPU engine can be
//! checked against them pass by pass.

pub mod blur;
pub mod cones;
pub mod quadrant;
pub mod rays;

use std::f32::consts::FRAC_PI_2;
use std::thread;

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;
use glam::IVec2;

pub use quadrant::{Quadrant, QuadrantView};

use crate::{EdgeRing, Fluence, Scene, march};
use cones::{Cones, Cut};
use rays::{centre, ray_angle, ray_levels};

/// How much an engine keeps of where each cell's light comes from. Each
/// takes a little more time and memory than the one before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub enum LightDirection {
    /// Nothing: only how much light there is.
    #[default]
    None,
    /// Each quadrant's light apart, and where in it that comes from on
    /// average: in the engine's direction and tilt textures (see
    /// [`HrcEngine`](crate::gpu::HrcEngine)).
    Mean,
    /// As [`Mean`](Self::Mean), and how far each quadrant's light spreads
    /// round there, in the engine's spread texture: for shadows as soft as
    /// their lamps are wide. The engine runs shaders of their own for it.
    MeanAndSpread,
}

/// Choices beyond the paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSettings {
    /// Apply the cross blur (equation 21).
    pub blur: bool,
    /// Add the light between each cell's centre and the probe its cone
    /// starts from (one cell along). The paper leaves this gap, so a cell
    /// misses its own emission and half its neighbour's.
    pub near_field: bool,
    /// How far light travels, in cells, if not across the whole grid. The
    /// cascade stops at the level that reaches it (`2^stop`, the range
    /// rounded up to a power of two, see [`Cut::for_range`]), which saves a
    /// level each time the range halves. At the stop a cone sees what the
    /// stop level's rays see (`Cut::stop_rays`), plus the edge ring's light
    /// if it ends in open space ([`Scene::set_open`]). So light inside the
    /// range is as with no range, and it ends somewhere between
    /// `2^stop` and [`reach`](Self::reach) cells away, depending on where
    /// a cell sits between the cascade's columns.
    pub range: Option<u32>,
    /// GPU only: how much to keep of where each cell's light comes from. The
    /// light itself is the same whichever it is, but for rounding; the CPU
    /// reference ignores this.
    pub direction: LightDirection,
    /// GPU only: light that shines one way ([`aim`](crate::aim)) does.
    /// Without it, its lamps shine all round. Rays take twice the memory for
    /// it, whether there is any or not. The CPU reference always goes by the
    /// scene.
    pub aimed: bool,
}

impl GridSettings {
    /// Where the cascade stops for a quadrant whose grid is `width` cells
    /// along its local `+x`.
    pub fn cut(self, width: u32) -> Cut {
        match self.range {
            Some(range) => Cut::for_range(width, range),
            None => Cut::none(width),
        }
    }

    /// Whether the engine keeps where light comes from.
    pub fn directional(self) -> bool {
        self.direction != LightDirection::None
    }

    /// Whether the engine keeps how far light spreads, too.
    pub fn spreads(self) -> bool {
        self.direction == LightDirection::MeanAndSpread
    }

    /// With a range, how close a lamp must be to light every cell it would
    /// light with the range alone, in cells: `2^stop`, the range rounded up
    /// to a power of two. Every cell's cascade reaches at least this far,
    /// wherever it sits between the columns, so a grid with this much
    /// margin round the screen holds every lamp whose light reaches the
    /// screen from every cell; only the faint tail out to
    /// [`reach`](Self::reach) can come from lamps further out.
    pub fn sure_reach(self) -> Option<u32> {
        self.range.map(|range| range.max(2).next_power_of_two())
    }

    /// With a range, the furthest any light gets, in cells: `3 × 2^stop`
    /// (an even probe of level `stop − 1` traces `2^stop`, the stop rays as
    /// far again, and the levels below add up to `2^stop` more getting
    /// there). Light past the range is faint, but it isn't zero: a grid
    /// that must show every lamp that can light a cell (an overlapping tile,
    /// or a margin round the screen that no lamp pops in at) needs this
    /// much around it, not the range.
    pub fn reach(self) -> Option<u32> {
        self.sure_reach().map(|cells| 3 * cells)
    }
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            blur: true,
            near_field: true,
            range: None,
            direction: LightDirection::None,
            aimed: false,
        }
    }
}

/// The fluence at every cell, with the default [`GridSettings`].
pub fn fluence(scene: &Scene, ring: &EdgeRing) -> Fluence {
    fluence_with(scene, ring, GridSettings::default())
}

/// The fluence at every cell. Runs the four quadrants on their own threads.
#[expect(
    clippy::missing_panics_doc,
    reason = "only if a thread of its own does"
)]
pub fn fluence_with(scene: &Scene, ring: &EdgeRing, settings: GridSettings) -> Fluence {
    let quadrants = thread::scope(|s| {
        let handles =
            Quadrant::ALL.map(|q| s.spawn(move || quadrant_fluence(scene, ring, q, settings)));
        handles.map(|h| h.join().expect("quadrant thread panicked"))
    });
    let mut total = Fluence::new(scene.size());
    for part in &quadrants {
        for (sum, value) in total.values_mut().iter_mut().zip(part.values()) {
            *sum += *value;
        }
    }
    if settings.blur {
        blur::cross_blur(scene, &total)
    } else {
        total
    }
}

/// One quadrant's share of the fluence, in world cells, before blurring
/// (`settings.blur` is ignored).
pub fn quadrant_fluence(
    scene: &Scene,
    ring: &EdgeRing,
    quadrant: Quadrant,
    settings: GridSettings,
) -> Fluence {
    let size = scene.size();
    let local = quadrant.local_size(size);
    let view = QuadrantView::new(scene, quadrant);
    let rays = ray_levels(&view);
    let cones = Cones::merge_cut(&rays, &view, settings.cut(local.x), |n, c| {
        let turn = quadrant.angle();
        ring.integrate(turn + ray_angle(n, c), turn + ray_angle(n, c + 1))
    });
    let near_field = settings.near_field;

    let mut out = Fluence::new(size);
    for y in 0..local.y as i32 {
        for x in 0..local.x as i32 {
            let cell = IVec2::new(x, y);
            let next = cell + IVec2::X;
            let mut value = cones.lookup(0, next, 0);
            if near_field {
                let t = march(&view, centre(cell), centre(next));
                value = FRAC_PI_2 * t.seen(scene.lobes(), ray_angle(0, 0), ray_angle(0, 1))
                    + t.transmittance * value;
            }
            let world = quadrant.to_world(cell, size).as_uvec2();
            out.values_mut()[(world.y * size.x + world.x) as usize] = value;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LightMaterial;
    use glam::{UVec2, Vec2, Vec3};
    use std::f32::consts::TAU;

    #[test]
    fn empty_scene_is_dark() {
        let f = fluence(&Scene::new(16), &EdgeRing::dark());
        assert!(f.values().iter().all(|&v| v == Vec3::ZERO));
    }

    /// With nothing in the way, every cone's light from outside adds up to
    /// the whole ring, exactly, on square and oblong grids alike.
    #[test]
    fn uniform_ring_lights_empty_scene_evenly() {
        let radiance = Vec3::new(1.0, 0.5, 2.0);
        for size in [
            UVec2::splat(32),
            UVec2::new(64, 16),
            UVec2::new(8, 32),
            UVec2::new(192, 64),
        ] {
            let f = fluence(&Scene::with_size(size), &EdgeRing::uniform(radiance));
            for &v in f.values() {
                assert!(
                    ((v - TAU * radiance).abs() / (TAU * radiance)).max_element() < 1e-5,
                    "{size}: {v}"
                );
            }
        }
    }

    /// The quadrants are the same code turned by index mapping, so turning
    /// the scene a quarter turn turns the result with it. An oblong scene
    /// turns into one the other way round, whose quadrants swap widths.
    #[test]
    fn turning_the_scene_turns_the_light() {
        for size in [
            UVec2::splat(32),
            UVec2::new(64, 32),
            UVec2::new(16, 64),
            UVec2::new(64, 192),
        ] {
            let mut scene = Scene::with_size(size);
            scene.fill_circle(
                Vec2::new(9.0, 12.0),
                3.0,
                LightMaterial::lamp(Vec3::new(3.0, 2.0, 1.0)),
            );
            scene.fill_rect(IVec2::new(14, 4), IVec2::new(16, 22), LightMaterial::wall());
            scene.fill_circle(
                Vec2::new(22.0, 24.0),
                5.0,
                LightMaterial::medium(Vec3::splat(0.7)),
            );
            let lit = fluence(&scene, &EdgeRing::dark());
            let turned = fluence(&scene.rotated_quarter(), &EdgeRing::dark());
            assert_eq!(turned.size(), UVec2::new(size.y, size.x));
            for y in 0..size.y {
                for x in 0..size.x {
                    let a = lit.get(UVec2::new(x, y));
                    let b = turned.get(UVec2::new(size.y - 1 - y, x));
                    assert!(
                        (a - b).abs().max_element() <= 1e-4 * (1.0 + a.max_element()),
                        "{size} ({x}, {y}): {a} vs {b}"
                    );
                }
            }
        }
    }

    /// Walls one cell thick, on even and odd rows, on and off the columns
    /// of the levels on every other row, let nothing through.
    #[test]
    fn closed_box_keeps_light_in_and_out() {
        for (size, lo, hi) in [
            (32, 8, 24),
            (64, 16, 48),
            (64, 16, 49),
            (64, 15, 48),
            (64, 13, 45),
        ] {
            let mut scene = Scene::new(size);
            scene.fill_rect(IVec2::splat(lo), IVec2::splat(hi), LightMaterial::wall());
            scene.fill_rect(
                IVec2::splat(lo + 1),
                IVec2::splat(hi - 1),
                LightMaterial::EMPTY,
            );
            let (middle, half) = ((lo + hi) / 2, size as i32 / 32);
            scene.fill_rect(
                IVec2::splat(middle - half),
                IVec2::splat(middle + half),
                LightMaterial::lamp(Vec3::ONE),
            );
            let within = |p: UVec2, lo: i32, hi: i32| {
                (lo..hi).contains(&(p.x as i32)) && (lo..hi).contains(&(p.y as i32))
            };
            let unblurred = UNBLURRED_NEAR;
            let lit = fluence_with(&scene, &EdgeRing::dark(), unblurred);
            let sunlit = fluence_with(&scene, &EdgeRing::uniform(Vec3::splat(5.0)), unblurred);
            for y in 0..size {
                for x in 0..size {
                    let p = UVec2::new(x, y);
                    let at = format!("{p} of {size}, box {lo} to {hi}");
                    if within(p, lo + 1, hi - 1) {
                        assert!(lit.get(p).min_element() > 0.1, "{at}: inside is dark");
                        assert!(
                            (sunlit.get(p) - lit.get(p)).abs().max_element() < 1e-5,
                            "{at}: light gets in"
                        );
                    } else if !within(p, lo - 1, hi + 1) {
                        assert_eq!(lit.get(p), Vec3::ZERO, "{at}: light gets out");
                    }
                }
            }
        }
    }

    /// A lamp sliding along a wall that ends the rays which see it lights the
    /// room steadily, though the longer rays are on every other row only.
    #[test]
    fn a_lamp_along_a_wall_lights_the_room_steadily() {
        // Quadrant 0 looks along +x: its level 4 rays end on column 48, in
        // the wall, with the lamp part of the way along.
        let light = |y: i32| {
            let mut scene = Scene::new(64);
            scene.fill_rect(IVec2::new(48, 0), IVec2::new(49, 64), LightMaterial::wall());
            let lamp = LightMaterial::lamp(Vec3::ONE);
            scene.fill_rect(IVec2::new(35, y), IVec2::new(38, y + 3), lamp);
            let f = quadrant_fluence(&scene, &EdgeRing::dark(), Quadrant::ALL[0], UNBLURRED);
            let cells = (4..20).flat_map(|x| (16..48).map(move |y| UVec2::new(x, y)));
            cells.map(|cell| f.get(cell).x).sum::<f32>()
        };
        // Three rows high, so it covers two even rows, then one.
        let (even, odd) = (light(30), light(31));
        let change = (even / odd - 1.0).abs();
        assert!(
            change < 0.03,
            "{even} from an even row, {odd} from an odd one"
        );
    }

    const UNBLURRED: GridSettings = GridSettings {
        blur: false,
        near_field: false,
        range: None,
        direction: LightDirection::None,
        aimed: false,
    };
    const UNBLURRED_NEAR: GridSettings = GridSettings {
        near_field: true,
        ..UNBLURRED
    };

    /// The near field only adds the segment from a cell's centre to the next
    /// cell's, so it changes only cells that are, or touch, something.
    #[test]
    fn near_field_changes_only_cells_at_material() {
        let mut scene = Scene::new(32);
        scene.fill_circle(Vec2::splat(10.0), 3.0, LightMaterial::lamp(Vec3::ONE));
        scene.fill_rect(IVec2::new(20, 4), IVec2::new(22, 28), LightMaterial::wall());
        scene.fill_rect(
            IVec2::new(4, 20),
            IVec2::new(16, 28),
            LightMaterial::medium(Vec3::splat(0.7)),
        );
        let ring = EdgeRing::uniform(Vec3::splat(0.5));
        let plain = fluence_with(&scene, &ring, UNBLURRED);
        let near = fluence_with(&scene, &ring, UNBLURRED_NEAR);
        let touches = |p: UVec2| {
            [IVec2::ZERO, IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                .iter()
                .any(|&d| scene.get(p.as_ivec2() + d) != LightMaterial::EMPTY)
        };
        for y in 0..32 {
            for x in 0..32 {
                let p = UVec2::new(x, y);
                if !touches(p) {
                    assert_eq!(plain.get(p), near.get(p), "{p}");
                }
            }
        }
    }

    /// A lone glowing cell sees its own emission. Exactly, that's the
    /// average chord from the centre of a square, 4 ln(1 + √2) ≈ 3.53; the
    /// near field takes the half cell along each axis, π, and without it
    /// the cell sees none.
    #[test]
    fn near_field_sees_the_cells_own_emission() {
        let mut scene = Scene::new(32);
        scene.set(IVec2::splat(16), LightMaterial::glow(Vec3::ONE));
        let at = |settings| {
            fluence_with(&scene, &EdgeRing::dark(), settings)
                .get(UVec2::splat(16))
                .x
        };
        assert_eq!(at(UNBLURRED), 0.0);
        assert!((at(UNBLURRED_NEAR) - std::f32::consts::PI).abs() < 1e-4);
    }

    /// The centre of a wall is dark, as brute force says; without the near
    /// field it reads the light arriving just outside its faces.
    #[test]
    fn near_field_darkens_wall_centres() {
        let mut scene = Scene::new(32);
        scene.fill_rect(IVec2::new(15, 4), IVec2::new(16, 28), LightMaterial::wall());
        let ring = EdgeRing::uniform(Vec3::ONE);
        let at = |settings| {
            fluence_with(&scene, &ring, settings)
                .get(UVec2::new(15, 16))
                .x
        };
        assert!(at(UNBLURRED) > 3.0, "{}", at(UNBLURRED));
        assert!(at(UNBLURRED_NEAR) < 1e-3, "{}", at(UNBLURRED_NEAR));
    }

    /// Deep in uniform glowing fog every direction sees e / σ, so fluence is
    /// 2π e / σ with or without the near field.
    #[test]
    fn deep_fog_reaches_its_source_function() {
        let mut scene = Scene::new(64);
        let fog = LightMaterial {
            emission: Vec3::ONE,
            absorption: Vec3::splat(0.5),
        };
        scene.fill_rect(IVec2::ZERO, IVec2::splat(64), fog);
        for settings in [UNBLURRED, UNBLURRED_NEAR] {
            let v = fluence_with(&scene, &EdgeRing::dark(), settings)
                .get(UVec2::splat(32))
                .x;
            assert!((v - 2.0 * TAU).abs() < 1e-3, "{settings:?}: {v}");
        }
    }

    /// In translucent smoke, the near field counts the absorption in the
    /// cell's own half, which brings it closer to brute force.
    #[test]
    fn near_field_brings_smoke_closer_to_brute_force() {
        let mut scene = Scene::new(32);
        scene.fill_rect(
            IVec2::ZERO,
            IVec2::splat(32),
            LightMaterial::medium(Vec3::splat(0.6)),
        );
        scene.fill_circle(
            Vec2::splat(16.0),
            2.0,
            LightMaterial::lamp(Vec3::splat(4.0)),
        );
        let ring = EdgeRing::dark();
        let truth = crate::reference::brute::fluence(&scene, &ring, 1024);
        let error = |settings| {
            let f = fluence_with(&scene, &ring, settings);
            crate::debug::display_rmse(&truth, &f, 1.0)
        };
        let (plain, near) = (error(UNBLURRED), error(UNBLURRED_NEAR));
        assert!(near < 0.6 * plain, "near field {near}, without {plain}");
    }

    fn ranged(range: u32) -> GridSettings {
        GridSettings {
            range: Some(range),
            ..UNBLURRED_NEAR
        }
    }

    fn lamp_scene(size: u32, at: Vec2) -> Scene {
        let mut scene = Scene::new(size);
        scene.fill_circle(at, 2.0, LightMaterial::lamp(Vec3::ONE));
        scene.fill_rect(
            IVec2::new(20, 40),
            IVec2::new(22, 60),
            LightMaterial::wall(),
        );
        scene
    }

    /// A range as long as the grid stops at the top level, exactly
    /// where the uncut cascade stops.
    #[test]
    fn range_of_the_whole_grid_changes_nothing() {
        let scene = lamp_scene(64, Vec2::new(12.0, 30.0));
        let ring = EdgeRing::uniform(Vec3::splat(0.3));
        let full = fluence_with(&scene, &ring, UNBLURRED_NEAR);
        let cut = fluence_with(&scene, &ring, ranged(64));
        assert_eq!(full, cut);
    }

    /// Light gets no further than the reach, `3 × 2^stop` cells along each
    /// quadrant's axis (√2 times that diagonally). Inside the range it's as
    /// without one; past it, the stop rays can overshoot a little (they
    /// average a cone's two edges where the full cascade would split it),
    /// at most 28% here, where the full cascade is within 6% of the truth.
    /// This range is so short that only the full cascade has levels on
    /// every other row, which blend what the stop rays hit or miss.
    #[test]
    fn range_stops_light_beyond_it() {
        let lamp = Vec2::new(12.0, 32.0);
        let scene = lamp_scene(64, lamp);
        let ring = EdgeRing::dark();
        let range = 4;
        assert_eq!(Cut::for_range(64, range).stop, 2);
        assert_eq!(ranged(range).reach(), Some(12));
        let reach = 12.0 * std::f32::consts::SQRT_2 + 3.0;
        let full = fluence_with(&scene, &ring, UNBLURRED_NEAR);
        let cut = fluence_with(&scene, &ring, ranged(range));
        let mut beyond = 0;
        for (i, (&f, &c)) in full.values().iter().zip(cut.values()).enumerate() {
            let p = Vec2::new((i % 64) as f32, (i / 64) as f32) + 0.5;
            let d = p.distance(lamp);
            let most = if d < range as f32 { 1.01 } else { 1.28 };
            assert!(c.x <= most * f.x + 1e-5, "{p}: {c} > {f}");
            if d > reach {
                assert_eq!(c, Vec3::ZERO, "{p} is lit");
                beyond += usize::from(f.x > 1e-3);
            }
        }
        assert!(
            beyond > 500,
            "only {beyond} cells lit beyond the range in full"
        );
    }

    /// How much the light a few cells from a small lamp changes as the lamp
    /// moves across one repeat of the cascade's columns: the largest value
    /// over the smallest, worst of 5 and 7 cells either side.
    fn swing(settings: GridSettings) -> f32 {
        let mut worst: f32 = 1.0;
        for dx in [-7, -5, 5, 7] {
            let (mut lo, mut hi) = (f32::INFINITY, 0.0_f32);
            for x in 24..40 {
                let lamp = Vec2::new(x as f32 + 0.5, 32.5);
                let mut scene = Scene::new(64);
                scene.fill_circle(lamp, 1.5, LightMaterial::lamp(Vec3::ONE));
                let f = fluence_with(&scene, &EdgeRing::dark(), settings);
                let v = f.get(UVec2::new((x + dx) as u32, 32)).x;
                lo = lo.min(v);
                hi = hi.max(v);
            }
            worst = worst.max(hi / lo);
        }
        worst
    }

    /// A moving lamp lights its sides as evenly with a range as without:
    /// how far a probe's cascade reaches depends on where it sits between
    /// the last levels' columns, but not inside the range. (Before the stop
    /// rays, with a level fade over the last two levels, this was 12× here.)
    #[test]
    fn a_moving_lamp_lights_evenly_with_a_range() {
        let ranged = swing(ranged(8));
        let none = swing(UNBLURRED_NEAR);
        // About 2× either way: the lamp is smaller than the rays' spacing
        // that far out, which no range fixes.
        assert!(ranged < 1.05 * none, "range {ranged}, no range {none}");
    }

    /// A walled room with a gap in one wall, far from the grid's edge. With
    /// a short range, the light from outside gets in only where the room
    /// looks out on open space.
    #[test]
    fn open_space_lets_the_sky_in_at_the_end_of_the_range() {
        let mut scene = Scene::new(128);
        scene.fill_rect(IVec2::splat(50), IVec2::splat(78), LightMaterial::wall());
        scene.fill_rect(IVec2::splat(51), IVec2::splat(77), LightMaterial::EMPTY);
        scene.fill_rect(IVec2::new(50, 60), IVec2::new(51, 68), LightMaterial::EMPTY);
        let ring = EdgeRing::uniform(Vec3::ONE);
        let settings = ranged(8);
        let closed = fluence_with(&scene, &ring, settings);
        let room = |x: i32, y: i32| (51..77).contains(&x) && (51..77).contains(&y);
        for y in 0..128 {
            for x in 0..128 {
                if !room(x, y) && !(50..78).contains(&y) {
                    scene.set_open(IVec2::new(x, y), true);
                }
                if !room(x, y) && x < 50 {
                    scene.set_open(IVec2::new(x, y), true);
                }
            }
        }
        let open = fluence_with(&scene, &ring, settings);
        let at = |f: &Fluence, x, y| f.get(UVec2::new(x, y)).x;
        // By the gap: sky comes in only with open space outside it.
        assert!(at(&closed, 52, 64) < 1e-6, "{}", at(&closed, 52, 64));
        assert!(at(&open, 52, 64) > 0.5, "{}", at(&open, 52, 64));
        // Space itself is lit, away from the room.
        assert!(at(&open, 20, 20) > 0.9 * TAU, "{}", at(&open, 20, 20));
        // The far corner of the room is beyond the range of the gap.
        assert_eq!(at(&open, 75, 52), 0.0);
        // With no range, the open flags change nothing.
        assert_eq!(fluence_with(&scene, &ring, UNBLURRED_NEAR), {
            let mut shut = scene.clone();
            for y in 0..128 {
                for x in 0..128 {
                    shut.set_open(IVec2::new(x, y), false);
                }
            }
            fluence_with(&shut, &ring, UNBLURRED_NEAR)
        });
    }
}
