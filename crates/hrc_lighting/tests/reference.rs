//! CPU HRC against the brute-force reference, on the test scenes.
//!
//! Errors are RMSE on displayed (tonemapped) values, as in the paper, which
//! reports 0.01 to 0.02 at 512². Ours shrink as grids grow: roughly halving
//! from 64² to 128². The 128² tests are slow (about 10 s of brute force
//! each), so they're ignored by default:
//!
//! ```text
//! cargo test -p hrc_lighting --test reference -- --include-ignored
//! ```

#[path = "../examples/scenes/mod.rs"]
mod scenes;

use glam::{IVec2, Vec2, Vec3};
use hrc_lighting::reference::{brute, hrc};
use hrc_lighting::{EdgeRing, LightMaterial, Lobe, Scene, Tag, debug};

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
        LightMaterial::lamp(Vec3::new(4.0, 3.0, 2.0)),
    );
    let wall_x = (s.x * 0.5) as i32;
    scene.fill_rect(
        IVec2::new(wall_x, 0),
        IVec2::new(wall_x + 2, (s.y * 0.45) as i32),
        LightMaterial::wall(),
    );
    scene.fill_rect(
        IVec2::new(wall_x, (s.y * 0.6) as i32),
        IVec2::new(wall_x + 2, size.y as i32),
        LightMaterial::medium(Vec3::new(0.5, 0.8, 0.9)),
    );
    scene.fill_circle(
        s * Vec2::new(0.75, 0.6),
        s.min_element() * 0.15,
        LightMaterial::medium(Vec3::splat(0.85)),
    );
    scene.fill_circle(
        s * Vec2::new(0.9, 0.2),
        s.min_element() * 0.05,
        LightMaterial::lamp(Vec3::new(1.0, 2.0, 4.0)),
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
    scene.fill_rect(IVec2::new(40, 0), IVec2::new(42, 32), LightMaterial::wall());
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

/// Lamps of radius `radius` at `lamps`, each with its lobe and the way it
/// shines.
fn aimed(size: u32, radius: f32, lamps: &[(Vec2, u8, f32)]) -> Scene {
    let mut scene = Scene::new(size);
    scene.set_lobes(vec![
        // A torch, a screen and a lamp that a wall is behind.
        Lobe {
            half_angle: 0.35,
            softness: 0.3,
        },
        Lobe {
            half_angle: 1.5,
            softness: 1.0,
        },
        Lobe {
            half_angle: 1.6,
            softness: 0.1,
        },
    ]);
    for &(at, lobe, angle) in lamps {
        scene.fill_circle(at, radius, LightMaterial::lamp(Vec3::ONE));
        for y in 0..size as i32 {
            for x in 0..size as i32 {
                let cell = IVec2::new(x, y);
                if (cell.as_vec2() + 0.5).distance(at) <= radius {
                    scene.set_tag(cell, Tag::new(lobe, angle));
                }
            }
        }
    }
    scene
}

/// The light in the wrong place outside the lamps, over all the light that
/// `alone`, each lamp with none in its way, should give.
fn misplaced(scene: &Scene, alone: &[Scene]) -> f32 {
    let dark = EdgeRing::dark();
    // Fewer rays than elsewhere: still ten or so to a lamp across the grid.
    let rays = 768;
    let lit = hrc::fluence(scene, &dark);
    let exact = brute::fluence(scene, &dark, rays);
    let all: f32 = alone
        .iter()
        .map(|scene| {
            let light = hrc::fluence(scene, &dark);
            let outside = scene.emission().iter().zip(light.values());
            outside
                .filter(|(e, _)| **e == Vec3::ZERO)
                .map(|(_, light)| light.x)
                .sum::<f32>()
        })
        .sum();
    let wrong: f32 = lit
        .values()
        .iter()
        .zip(exact.values())
        .zip(scene.emission())
        .filter(|(_, e)| **e == Vec3::ZERO)
        .map(|((a, b), _)| (a.x - b.x).abs())
        .sum();
    wrong / all
}

/// Lamps that shine one way do in the cascade, nearly as well as lamps that
/// shine all round do. A torch's light is all near its edges on a grid this
/// small, which are a few cells soft.
#[test]
fn aimed_lamps_shine_one_way() {
    let at = Vec2::new(30.3, 33.8);
    let error = |lobe, angle| {
        let scene = aimed(64, 2.0, &[(at, lobe, angle)]);
        misplaced(&scene, std::slice::from_ref(&scene))
    };
    // There's no lobe 9, so it shines all round.
    let round = error(9, 0.0);
    println!("all round: {round:.3}");
    for (lobe, more) in [(0, 0.12), (1, 0.03), (2, 0.03)] {
        for i in 0..4 {
            let angle = 0.3 + 1.7 * i as f32;
            let error = error(lobe, angle);
            println!("lobe {lobe} at {angle:.1}: {error:.3}");
            assert!(error < round + more, "lobe {lobe} at {angle}: {error}");
        }
    }
}

/// Two near each other share rays, and little more of their light goes wrong
/// than of one's.
fn aimed_lamps_share_rays(lobe: u8, most: f32) {
    let a = Vec2::new(26.3, 30.8);
    for gap in [5.0, 12.0] {
        for (i, turn) in [0.0, 0.5, 1.5, 3.1].into_iter().enumerate() {
            let way = 0.4 + 1.3 * i as f32;
            let b = a + gap * Vec2::from_angle(0.2 + 0.9 * i as f32);
            let lamps = [(a, lobe, way), (b, lobe, way + turn)];
            let alone = lamps.map(|lamp| aimed(64, 2.0, &[lamp]));
            let error = misplaced(&aimed(64, 2.0, &lamps), &alone);
            println!("lobe {lobe}, {gap} apart, {turn} round: {error:.3}");
            assert!(error < most, "lobe {lobe}, {gap}, {turn}: {error}");
        }
    }
}

#[test]
fn torches_share_rays() {
    aimed_lamps_share_rays(0, 0.17);
}

#[test]
fn screens_share_rays() {
    aimed_lamps_share_rays(1, 0.17);
}

#[test]
fn half_round_lamps_share_rays() {
    aimed_lamps_share_rays(2, 0.17);
}
