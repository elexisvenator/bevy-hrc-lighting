//! CPU HRC against the brute-force reference, on the test scenes.
//!
//! Errors are RMSE on displayed (tonemapped) values, as in the paper, which
//! reports 0.01 to 0.02 at 512². Ours shrink as grids grow: roughly halving
//! from 64² to 128². The 128² tests are slow (about 10 s of brute force
//! each), so they're ignored by default:
//!
//! ```text
//! cargo test -p hrc-lighting --test reference -- --include-ignored
//! ```

#[path = "../examples/scenes/mod.rs"]
mod scenes;

use glam::{IVec2, Vec2, Vec3};
use hrc_lighting::reference::{brute, hrc};
use hrc_lighting::{EdgeRing, Material, Scene, debug};

const RAYS: u32 = 2048;

fn error(example: &scenes::Example) -> f32 {
    let reference = brute::fluence(&example.scene, &example.ring, RAYS);
    let lit = hrc::fluence(&example.scene, &example.ring);
    debug::display_rmse(&reference, &lit, example.exposure)
}

fn check(example: scenes::Example, threshold: f32) {
    let e = error(&example);
    let size = example.scene.size();
    println!("{} {}×{}: RMSE {e:.4}", example.name, size.x, size.y);
    assert!(e < threshold, "{}: RMSE {e} over {threshold}", example.name);
}

#[test]
fn occluder_64() {
    check(scenes::occluder(64), 0.02);
}

#[test]
fn pinhole_64() {
    check(scenes::pinhole(64), 0.02);
}

#[test]
fn smoke_64() {
    check(scenes::smoke(64), 0.03);
}

/// Looser: the sun is narrower than HRC's directions, so sunbeam edges
/// alias and shift by about a cell. The design gives direct sunlight its own
/// pass (phase 7); HRC only carries its bounce.
#[test]
fn room_with_sun_64() {
    check(scenes::room(64), 0.07);
}

#[test]
#[ignore = "slow: about 10 s of brute force"]
fn occluder_128() {
    check(scenes::occluder(128), 0.01);
}

#[test]
#[ignore = "slow: about 10 s of brute force"]
fn pinhole_128() {
    check(scenes::pinhole(128), 0.0125);
}

#[test]
#[ignore = "slow: about 15 s of brute force"]
fn smoke_128() {
    check(scenes::smoke(128), 0.02);
}

/// An oblong room, `size` cells: a lamp, a wall with a gap, glass and smoke,
/// spread over the whole width so every quadrant's long and short sides
/// carry light.
fn oblong(size: glam::UVec2) -> scenes::Example {
    let mut scene = Scene::with_size(size);
    let s = size.as_vec2();
    scene.fill_circle(
        s * Vec2::new(0.2, 0.3),
        s.min_element() * 0.08,
        Material::lamp(Vec3::new(4.0, 3.0, 2.0)),
    );
    let wall_x = (s.x * 0.5) as i32;
    scene.fill_rect(
        IVec2::new(wall_x, 0),
        IVec2::new(wall_x + 2, (s.y * 0.45) as i32),
        Material::wall(),
    );
    scene.fill_rect(
        IVec2::new(wall_x, (s.y * 0.6) as i32),
        IVec2::new(wall_x + 2, size.y as i32),
        Material::medium(Vec3::new(0.5, 0.8, 0.9)),
    );
    scene.fill_circle(
        s * Vec2::new(0.75, 0.6),
        s.min_element() * 0.15,
        Material::medium(Vec3::splat(0.85)),
    );
    scene.fill_circle(
        s * Vec2::new(0.9, 0.2),
        s.min_element() * 0.05,
        Material::lamp(Vec3::new(1.0, 2.0, 4.0)),
    );
    scenes::Example {
        name: "oblong",
        scene,
        ring: EdgeRing::uniform(Vec3::splat(0.05)),
        exposure: 1.0,
    }
}

/// Oblong grids, wide and tall, are as close to brute force as square ones.
#[test]
fn oblong_wide_128_by_32() {
    check(oblong(glam::UVec2::new(128, 32)), 0.02);
}

#[test]
fn oblong_tall_32_by_64() {
    check(oblong(glam::UVec2::new(32, 64)), 0.02);
}

#[test]
fn oblong_multiple_of_64_192_by_64() {
    check(oblong(glam::UVec2::new(192, 64)), 0.02);
}

#[test]
fn oblong_multiple_of_64_64_by_320() {
    check(oblong(glam::UVec2::new(64, 320)), 0.02);
}

#[test]
fn oblong_square_64() {
    check(oblong(glam::UVec2::splat(64)), 0.02);
}

/// A ring bright only towards +x lights cells with a clear view that way,
/// and not cells with a wall on that side, as brute force does.
#[test]
fn ring_light_comes_from_its_direction() {
    let mut scene = Scene::new(64);
    scene.fill_rect(IVec2::new(40, 0), IVec2::new(42, 32), Material::wall());
    let ring = EdgeRing::from_fn(256, |a| {
        if a.cos() > 0.99 {
            Vec3::splat(10.0)
        } else {
            Vec3::ZERO
        }
    });
    let lit = hrc::fluence(&scene, &ring);
    let at = |x: u32, y: u32| lit.get(glam::UVec2::new(x, y)).x;
    let truth = |x: u32, y: u32| {
        brute::fluence_at(&scene, &ring, Vec2::new(x as f32, y as f32) + 0.5, 4096).x
    };
    assert!(at(20, 10) < 1e-6, "shadowed cell is lit: {}", at(20, 10));
    for (x, y) in [(20, 50), (50, 10)] {
        let (got, want) = (at(x, y), truth(x, y));
        assert!(
            (got - want).abs() < 0.05 * want,
            "({x}, {y}): {got} vs {want}"
        );
    }
}
