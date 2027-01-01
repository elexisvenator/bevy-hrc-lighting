//! Ground truth: many rays from every cell, each integrated exactly.
//!
//! Slow (cells × rays × cells crossed), but obviously right: each ray is
//! marched cell by cell with exact integration, and light from outside comes
//! from the [`EdgeRing`] when the ray leaves the grid.

use std::f32::consts::TAU;
use std::sync::Mutex;
use std::thread;

use glam::{IVec2, UVec2, Vec2, Vec3};

use crate::march::{distance_to_exit, march};
use crate::{EdgeRing, Fluence, LightMaterial, Medium, Scene};

/// Rays per cell that give a smooth answer on grids up to 128².
pub const DEFAULT_RAYS: u32 = 4096;

/// The radiance arriving at `point` when looking towards `angle`.
pub fn radiance(scene: &Scene, ring: &EdgeRing, point: Vec2, angle: f32) -> Vec3 {
    let dir = Vec2::from_angle(angle);
    radiance_along(scene, ring, point, dir, angle)
}

fn radiance_along(scene: &Scene, ring: &EdgeRing, point: Vec2, dir: Vec2, angle: f32) -> Vec3 {
    let exit = point + dir * distance_to_exit(point, dir, scene.size().as_vec2());
    let seen = Seen { scene, angle };
    march(&seen, point, exit).over(ring.radiance(angle))
}

/// A scene as it looks towards `angle`, where light that shines one way is
/// as bright as it is that way.
struct Seen<'a> {
    scene: &'a Scene,
    angle: f32,
}

impl Medium for Seen<'_> {
    fn size(&self) -> UVec2 {
        self.scene.size()
    }

    fn get(&self, cell: IVec2) -> LightMaterial {
        let mut material = self.scene.get(cell);
        let tag = self.scene.tag(cell);
        if tag.is_aimed() {
            material.emission *= tag.seen_at(self.scene.lobes(), self.angle);
        }
        material
    }
}

/// The fluence at `point`, from `rays` evenly spaced rays.
///
/// Ray `k` points at angle `(k + ½) · 2π / rays`. The half-step offset keeps
/// rays off the axes and diagonals, where they would run along cell edges or
/// through cell corners.
pub fn fluence_at(scene: &Scene, ring: &EdgeRing, point: Vec2, rays: u32) -> Vec3 {
    let dirs = directions(rays);
    fluence_with(scene, ring, point, &dirs)
}

fn fluence_with(scene: &Scene, ring: &EdgeRing, point: Vec2, dirs: &[(Vec2, f32)]) -> Vec3 {
    let sum: Vec3 = dirs
        .iter()
        .map(|&(dir, angle)| radiance_along(scene, ring, point, dir, angle))
        .sum();
    sum * (TAU / dirs.len() as f32)
}

fn directions(rays: u32) -> Vec<(Vec2, f32)> {
    assert!(rays > 0, "need at least one ray");
    (0..rays)
        .map(|k| {
            let angle = (k as f32 + 0.5) / rays as f32 * TAU;
            (Vec2::from_angle(angle), angle)
        })
        .collect()
}

/// The fluence at every cell centre, from `rays` rays each. Runs on every
/// core.
///
/// # Panics
///
/// If `rays` is 0.
pub fn fluence(scene: &Scene, ring: &EdgeRing, rays: u32) -> Fluence {
    let width = scene.size().x as usize;
    let dirs = directions(rays);
    let mut result = Fluence::new(scene.size());
    let threads = thread::available_parallelism().map_or(1, |n| n.get());
    let rows_per_chunk = (scene.size().y as usize).div_ceil(threads * 4).max(1);
    // Hand out chunks of rows to a fixed set of threads.
    let chunks = Mutex::new(
        result
            .values_mut()
            .chunks_mut(rows_per_chunk * width)
            .enumerate(),
    );
    thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let Some((c, chunk)) = chunks.lock().expect("no panics").next() else {
                        return;
                    };
                    for (i, value) in chunk.iter_mut().enumerate() {
                        let cell = c * rows_per_chunk * width + i;
                        let centre = Vec2::new((cell % width) as f32, (cell / width) as f32) + 0.5;
                        *value = fluence_with(scene, ring, centre, &dirs);
                    }
                }
            });
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAYS: u32 = 1024;

    fn relative_error(a: Vec3, b: Vec3) -> f32 {
        ((a - b).abs() / b.abs().max(Vec3::splat(1e-6))).max_element()
    }

    #[test]
    fn empty_scene_is_dark() {
        let fluence = fluence(&Scene::new(16), &EdgeRing::dark(), 64);
        assert!(fluence.values().iter().all(|&v| v == Vec3::ZERO));
    }

    /// A lamp in the middle of the grid, symmetric under every flip and the
    /// swap of x and y, gives a result with the same symmetry.
    #[test]
    fn lone_lamp_is_symmetric() {
        let mut scene = Scene::new(32);
        scene.fill_rect(
            IVec2::splat(14),
            IVec2::splat(18),
            LightMaterial::lamp(Vec3::ONE),
        );
        let f = fluence(&scene, &EdgeRing::dark(), RAYS);
        for y in 0..32 {
            for x in 0..32 {
                let v = f.get(UVec2::new(x, y));
                assert!(v.min_element() > 0.0, "({x}, {y}) is dark");
                for (mx, my) in [(31 - x, y), (x, 31 - y), (y, x)] {
                    let mirrored = f.get(UVec2::new(mx, my));
                    assert!(
                        relative_error(v, mirrored) < 1e-4,
                        "({x}, {y}) {v} vs ({mx}, {my}) {mirrored}"
                    );
                }
            }
        }
    }

    /// A closed wall keeps a lamp's light in, and outside light out.
    #[test]
    fn closed_box_keeps_light_in_and_out() {
        let mut scene = Scene::new(32);
        scene.fill_rect(IVec2::splat(8), IVec2::splat(24), LightMaterial::wall());
        scene.fill_rect(IVec2::splat(9), IVec2::splat(23), LightMaterial::EMPTY);
        scene.fill_rect(
            IVec2::splat(15),
            IVec2::splat(17),
            LightMaterial::lamp(Vec3::ONE),
        );
        let inside = |p: UVec2| (9..23).contains(&p.x) && (9..23).contains(&p.y);
        let walls = |p: UVec2| !inside(p) && (8..24).contains(&p.x) && (8..24).contains(&p.y);

        let lit = fluence(&scene, &EdgeRing::dark(), RAYS);
        let sunlit = fluence(&scene, &EdgeRing::uniform(Vec3::splat(5.0)), RAYS);
        for y in 0..32 {
            for x in 0..32 {
                let p = UVec2::new(x, y);
                if inside(p) {
                    assert!(lit.get(p).min_element() > 0.1, "{p} inside is dark");
                    assert!((sunlit.get(p) - lit.get(p)).abs().max_element() < 1e-6);
                } else if !walls(p) {
                    assert!(lit.get(p).max_element() < 1e-6, "{p} outside is lit");
                }
            }
        }
    }

    #[test]
    fn uniform_ring_lights_empty_scene_evenly() {
        let radiance = Vec3::new(1.0, 0.5, 2.0);
        let f = fluence(&Scene::new(16), &EdgeRing::uniform(radiance), 256);
        for &v in f.values() {
            assert!(relative_error(v, TAU * radiance) < 1e-5, "{v}");
        }
    }

    /// Deep inside a thick block of material, every direction sees its
    /// source function.
    #[test]
    fn thick_medium_shows_its_source_function() {
        let mut scene = Scene::new(32);
        let colour = Vec3::new(3.0, 2.0, 1.0);
        scene.fill_rect(IVec2::ZERO, IVec2::splat(32), LightMaterial::lamp(colour));
        let v = fluence_at(&scene, &EdgeRing::dark(), Vec2::splat(16.5), RAYS);
        assert!(relative_error(v, TAU * colour) < 1e-4, "{v}");
    }

    /// Fluence can't exceed what the brightest source supplies: no point sees
    /// more than the largest source function (`e/σ`) in every direction.
    #[test]
    fn never_brighter_than_the_sources() {
        let mut scene = Scene::new(32);
        scene.fill_rect(
            IVec2::new(4, 4),
            IVec2::new(8, 30),
            LightMaterial::lamp(Vec3::splat(5.0)),
        );
        scene.fill_rect(
            IVec2::new(20, 4),
            IVec2::new(24, 8),
            LightMaterial::lamp(Vec3::splat(2.0)),
        );
        scene.fill_rect(IVec2::new(12, 0), IVec2::new(13, 20), LightMaterial::wall());
        scene.fill_circle(
            Vec2::new(20.0, 20.0),
            6.0,
            LightMaterial::medium(Vec3::splat(0.7)),
        );
        let f = fluence(&scene, &EdgeRing::dark(), RAYS);
        let limit = TAU * 5.0 * (1.0 + 1e-5);
        for &v in f.values() {
            assert!(v.min_element() >= 0.0 && v.max_element() <= limit, "{v}");
        }
    }

    /// Far from a small glow of area `A`, fluence falls off as `e·A/r`: each
    /// ray that crosses it picks up `e` × its chord, and the chords across
    /// the angle it subtends integrate to its area over the distance.
    #[test]
    fn small_glow_falls_off_as_one_over_distance() {
        let mut scene = Scene::new(64);
        scene.fill_rect(
            IVec2::splat(31),
            IVec2::splat(33),
            LightMaterial::glow(Vec3::ONE),
        );
        let centre = Vec2::splat(32.0);
        for cell in [
            IVec2::new(44, 31),
            IVec2::new(52, 31),
            IVec2::new(32, 60),
            IVec2::new(50, 50),
        ] {
            let point = cell.as_vec2() + 0.5;
            let expected = 4.0 / point.distance(centre);
            let v = fluence_at(&scene, &EdgeRing::dark(), point, 8192);
            assert!(
                (v.x - expected).abs() / expected < 0.03,
                "{cell}: {} vs {expected}",
                v.x
            );
        }
    }

    /// A ring bright only towards +x lights cells with a clear view that way,
    /// and not cells with a wall on that side.
    #[test]
    fn ring_light_comes_from_its_direction() {
        let mut scene = Scene::new(64);
        scene.fill_rect(IVec2::new(40, 0), IVec2::new(42, 32), LightMaterial::wall());
        let ring = EdgeRing::from_fn(256, |a| {
            if a.cos() > 0.99 {
                Vec3::splat(10.0)
            } else {
                Vec3::ZERO
            }
        });
        let at = |x: f32, y: f32| fluence_at(&scene, &ring, Vec2::new(x, y), RAYS).x;
        assert!(at(20.5, 10.5) < 1e-6, "shadowed cell is lit");
        assert!(at(20.5, 50.5) > 0.5, "clear cell is dark");
        assert!(at(50.5, 10.5) > 0.5, "cell past the wall is dark");
    }
}
