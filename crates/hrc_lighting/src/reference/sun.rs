//! Direct sunlight on the CPU (see [`crate::sun`]): visibility along the
//! sun's lines, the bounce it adds to the scene's emission, and the light
//! of a whole frame with the sun.

use glam::IVec2;

use super::hrc::{self, GridSettings};
use crate::sun::{Strip, SunLines, how_open, step_transmittance};
use crate::{EdgeRing, Fluence, LightMaterial, Medium, Scene, Sun};

/// Each cell's visibility of a sun towards `angle`, row by row.
///
/// It's the light that gets to the cell along the two lines beside it from the
/// grid's edge, all of it where those start in open space and none where they don't.
///
/// A cell's own absorption doesn't count against it, only that of the cells
/// before it, so a wall's face towards the sun is lit.
pub fn visibility(scene: &impl Medium, angle: f32) -> Vec<f32> {
    let size = scene.size();
    let lines = SunLines::new(size, angle);
    // The light, and the most there could be.
    let mut out = vec![(0.0, 0.0); (size.x * size.y) as usize];
    for line in 0..lines.count {
        let mut strip = None;
        for k in 0..lines.steps {
            let (minor, next) = lines.at(line, k);
            let beside = [minor, minor + 1].map(|minor| lines.cell(minor, k));
            let [Some(a), Some(b)] = beside else {
                continue;
            };
            let arriving = *strip.get_or_insert_with(|| {
                let open = [a, b].map(|cell| f32::from(u8::from(scene.open(cell))));
                Strip::WHOLE.cut(open, next)
            });
            let through =
                [a, b].map(|cell| step_transmittance(scene.get(cell).absorption, lines.step));
            let seen = arriving.seen_from(through.map(how_open), next);
            for (minor, (light, most)) in [minor, minor + 1].into_iter().zip(seen) {
                if (0..lines.across as i32).contains(&minor)
                    && let Some(cell) = lines.cell(minor, k)
                {
                    let sum = &mut out[(cell.y as u32 * size.x + cell.x as u32) as usize];
                    *sum = (sum.0 + light, sum.1 + most);
                }
            }
            strip = Some(arriving.past(through, next));
        }
    }
    out.iter().map(|(light, most)| light / most).collect()
}

/// `scene` with the sun's bounce added to the emission of every sunlit cell
/// that isn't open space.
pub fn with_bounce(scene: &Scene, sun: &Sun, visibility: &[f32]) -> Scene {
    let mut out = scene.clone();
    let size = scene.size().as_ivec2();
    for y in 0..size.y {
        for x in 0..size.x {
            let cell = IVec2::new(x, y);
            if scene.open(cell) {
                continue;
            }
            let m = scene.get(cell);
            let seen = visibility[(y * size.x + x) as usize];
            out.set(
                cell,
                LightMaterial {
                    emission: m.emission + sun.light * (sun.bounce * seen),
                    ..m
                },
            );
        }
    }
    out
}

/// The light of a frame with the sun: the cascade over the scene with the
/// bounce added, then (after the blur) each cell's direct sunlight.
pub fn fluence(scene: &Scene, ring: &EdgeRing, settings: GridSettings, sun: &Sun) -> Fluence {
    let seen = visibility(scene, sun.angle);
    let mut out = hrc::fluence_with(&with_bounce(scene, sun, &seen), ring, settings);
    for (value, seen) in out.values_mut().iter_mut().zip(&seen) {
        *value += sun.light * *seen;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    const SIZE: u32 = 32;

    fn at(values: &[f32], x: i32, y: i32) -> f32 {
        values[(y * SIZE as i32 + x) as usize]
    }

    /// A building filling the grid bar a strip of open space along the right
    /// edge (`x ≥ 28`): sun from `+x` (angle 0) reaches it.
    fn building() -> Scene {
        let mut scene = Scene::new(SIZE);
        for y in 0..SIZE as i32 {
            for x in 28..SIZE as i32 {
                scene.set_open(IVec2::new(x, y), true);
            }
        }
        scene
    }

    #[test]
    fn open_space_is_in_full_sun_and_nothing_else_without_it() {
        let mut scene = Scene::new(SIZE);
        assert!(visibility(&scene, 0.3).iter().all(|&v| v == 0.0));
        for y in 0..SIZE as i32 {
            for x in 0..SIZE as i32 {
                scene.set_open(IVec2::new(x, y), true);
            }
        }
        assert!(visibility(&scene, 0.3).iter().all(|&v| v == 1.0));
    }

    /// Light comes in through glass and stops at walls, whose sunward face
    /// is still lit. Straight along a row, each cell crossed is one step.
    #[test]
    fn walls_shade_and_glass_dims() {
        let mut scene = building();
        scene.fill_rect(IVec2::new(26, 0), IVec2::new(28, 32), LightMaterial::wall());
        scene.fill_rect(
            IVec2::new(26, 10),
            IVec2::new(28, 20),
            LightMaterial::medium(Vec3::splat(0.5)),
        );
        for angle in [0.0, 2.0 * PI] {
            let seen = visibility(&scene, angle);
            assert_eq!(at(&seen, 30, 5), 1.0);
            assert_eq!(at(&seen, 27, 5), 1.0, "the wall's lit face");
            assert_eq!(at(&seen, 26, 5), 0.0);
            assert_eq!(at(&seen, 10, 5), 0.0, "behind the wall");
            assert!((at(&seen, 10, 15) - 0.25).abs() < 1e-6, "behind 2 panes");
        }
    }

    /// The sun grazing a wall lights the ground beside it evenly, whatever the
    /// angle: what the wall cuts off a strip is only missing past it.
    #[test]
    fn grazed_walls_are_lit_evenly() {
        let mut scene = Scene::new(SIZE);
        for y in 0..SIZE as i32 {
            for x in 0..SIZE as i32 {
                scene.set_open(IVec2::new(x, y), true);
            }
        }
        scene.fill_rect(IVec2::new(0, 16), IVec2::new(32, 18), LightMaterial::wall());
        for i in 1..12 {
            let angle = -(i as f32) * 0.07;
            let seen = visibility(&scene, angle);
            for x in 0..SIZE as i32 {
                for y in [14, 15] {
                    let lit = at(&seen, x, y);
                    assert!((lit - 1.0).abs() < 1e-5, "{angle}, {x} {y}: {lit}");
                }
            }
        }
    }

    /// Smoke dims the light by the distance crossed, longer on a slant.
    #[test]
    fn smoke_dims_by_the_distance_crossed() {
        let mut scene = building();
        scene.fill_rect(
            IVec2::new(18, 0),
            IVec2::new(28, 32),
            LightMaterial::medium(Vec3::splat(0.9)),
        );
        let straight = visibility(&scene, 0.0);
        assert!((at(&straight, 10, 16) - 0.9f32.powi(10)).abs() < 1e-5);
        let slant = visibility(&scene, FRAC_PI_4);
        let expected = 0.9f32.powf(10.0 * 2f32.sqrt());
        assert!((at(&slant, 10, 4) - expected).abs() < 1e-5);
    }

    /// Inside the grid, hull shades open space too: the gap between two
    /// arms of a U is in the shadow of the arm towards the sun.
    #[test]
    fn hull_shades_open_space_beyond_it() {
        let mut scene = building();
        // An arm towards the sun, over the top half, then a gap of open
        // space, then the far arm.
        scene.fill_rect(IVec2::new(20, 0), IVec2::new(24, 16), LightMaterial::wall());
        for y in 0..SIZE as i32 {
            for x in 12..20 {
                scene.set_open(IVec2::new(x, y), true);
            }
        }
        let seen = visibility(&scene, 0.0);
        assert_eq!(at(&seen, 16, 8), 0.0, "the gap behind the arm");
        assert_eq!(at(&seen, 16, 24), 1.0, "the gap in the open");
        assert_eq!(at(&seen, 6, 8), 0.0, "the far arm behind the near one");
    }

    /// Past the grid's edge nothing is checked: a line starts in full sun
    /// where its first cell is open space, and in none where it's inside
    /// the hull, whatever open space it crosses later.
    #[test]
    fn the_grids_edge_decides_where_lines_start() {
        let mut scene = Scene::new(SIZE);
        for y in 0..SIZE as i32 {
            for x in 0..SIZE as i32 {
                scene.set_open(IVec2::new(x, y), y < 16 || (8..12).contains(&x));
            }
        }
        let seen = visibility(&scene, 0.0);
        assert_eq!(at(&seen, 4, 8), 1.0, "a line from open space");
        assert_eq!(at(&seen, 10, 24), 0.0, "open space on a line from the hull");
    }

    /// A slanting beam through a window lands where the geometry says.
    #[test]
    fn a_slanting_beam_lands_downwind_of_the_window() {
        let mut scene = building();
        scene.fill_rect(IVec2::new(26, 0), IVec2::new(28, 32), LightMaterial::wall());
        scene.fill_rect(IVec2::new(26, 4), IVec2::new(28, 8), LightMaterial::EMPTY);
        // From the upper right, 30° below +x on screen: the beam drifts
        // towards +y as it goes left.
        let angle = -PI / 6.0;
        let seen = visibility(&scene, angle);
        let drift = |x: f32| (27.0 - x) * (PI / 6.0).tan();
        let centre = |x: i32| (6.0 + drift(x as f32)) as i32;
        for x in [20, 14, 8] {
            assert_eq!(at(&seen, x, centre(x)), 1.0, "beam centre at x {x}");
            assert_eq!(at(&seen, x, centre(x) - 4), 0.0, "above the beam at x {x}");
            assert_eq!(at(&seen, x, centre(x) + 4), 0.0, "below the beam at x {x}");
        }
    }

    /// A quarter turn of the scene and the sun turns the visibility with it.
    #[test]
    fn turning_the_scene_turns_the_shadows() {
        let mut scene = building();
        scene.fill_rect(IVec2::new(10, 3), IVec2::new(14, 20), LightMaterial::wall());
        scene.fill_circle(
            Vec2::new(20.0, 24.0),
            3.0,
            LightMaterial::medium(Vec3::splat(0.6)),
        );
        let turned = scene.rotated_quarter();
        for angle in [0.0, 0.3, -1.1] {
            let a = visibility(&scene, angle);
            let b = visibility(&turned, angle + FRAC_PI_2);
            let last = SIZE as i32 - 1;
            for y in 0..SIZE as i32 {
                for x in 0..SIZE as i32 {
                    let (from, to) = (IVec2::new(x, y), IVec2::new(last - y, x));
                    let (u, v) = (at(&a, from.x, from.y), at(&b, to.x, to.y));
                    assert!((u - v).abs() < 1e-4, "{angle} {from}: {u} vs {v}");
                }
            }
            let (sa, sb): (f32, f32) = (a.iter().sum(), b.iter().sum());
            assert!((sa - sb).abs() / sa < 0.02, "{angle}: {sa} vs {sb}");
        }
    }

    /// The bounce lights the room beside a sunbeam, not open space, and the
    /// beam itself adds the sun's light on top.
    #[test]
    fn bounce_and_direct_light() {
        let mut scene = building();
        scene.fill_rect(IVec2::new(26, 0), IVec2::new(28, 32), LightMaterial::wall());
        scene.fill_rect(IVec2::new(26, 14), IVec2::new(28, 18), LightMaterial::EMPTY);
        let sun = Sun {
            angle: 0.0,
            light: Vec3::new(2.0, 1.5, 1.0),
            bounce: 0.05,
        };
        let seen = visibility(&scene, sun.angle);
        let bounced = with_bounce(&scene, &sun, &seen);
        assert_eq!(bounced.get(IVec2::new(30, 16)).emission, Vec3::ZERO);
        assert_eq!(bounced.get(IVec2::new(20, 16)).emission, sun.light * 0.05);
        assert_eq!(bounced.get(IVec2::new(20, 8)).emission, Vec3::ZERO);

        let settings = GridSettings::default();
        let dark = EdgeRing::dark();
        let without = hrc::fluence_with(&scene, &dark, settings);
        assert!(without.values().iter().all(|v| *v == Vec3::ZERO));
        let lit = fluence(&scene, &dark, settings, &sun);
        let beam = lit.get(glam::UVec2::new(20, 16));
        assert!(beam.x > sun.light.x, "beam {beam}");
        let beside = lit.get(glam::UVec2::new(20, 10));
        assert!(beside.x > 0.0 && beside.x < sun.light.x, "beside {beside}");
        let shaded_bounce = hrc::fluence_with(&bounced, &dark, settings);
        assert!(
            (beside - shaded_bounce.get(glam::UVec2::new(20, 10))).length() < 1e-6,
            "beside the beam is bounce alone"
        );
    }
}
