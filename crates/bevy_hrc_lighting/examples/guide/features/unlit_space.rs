//! Leaving open space as it's drawn, round something that's lit.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, wall};
use crate::maps::noise;

// ANCHOR: with
pub fn with(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        space(),
        RadianceCascades2d {
            // Show what's open as the camera drew it.
            unlit_space: true,
            ..default()
        },
    ));
    scene(commands);
}
// ANCHOR_END: with

pub fn without(mut commands: Commands) {
    commands.spawn((Camera2d, space()));
    scene(commands);
}

// ANCHOR: space
/// Everywhere is open space, until something closes it.
fn space() -> LightFollow {
    LightFollow::new(GridLighting {
        background: Background::SPACE,
        ..default()
    })
}
// ANCHOR_END: space

fn scene(mut commands: Commands) {
    // Stars, each a sprite.
    for i in 0..700 {
        let i = i as f32;
        let at = Vec2::new(noise(Vec2::new(i * 7.3, 1.0), 1.0), noise(Vec2::new(i * 3.1, 9.0), 1.0));
        let size = 1.0 + 3.0 * noise(Vec2::new(i, 5.0), 1.0).powi(4);
        commands.spawn((
            Sprite::from_color(Color::srgb(0.85, 0.9, 1.0), Vec2::splat(size)),
            Transform::from_translation(((at - 0.5) * Vec2::new(1920.0, 1080.0)).extend(-3.0)),
        ));
    }
    // ANCHOR: hull
    // The ship's floor, and the same outline closing the space inside it.
    let corners = HULL.map(Vec2::from);
    let hull: LightShapes = Shape::polygon(&corners, LightMaterial::EMPTY)
        .into_iter()
        .map(|part| part.with_open(-1.0))
        .collect();
    commands.spawn(hull);
    // ANCHOR_END: hull
    for (centre, size) in [
        (Vec2::new(-130.0, 0.0), Vec2::new(900.0, 560.0)),
        (Vec2::new(500.0, 0.0), Vec2::new(360.0, 280.0)),
    ] {
        commands.spawn((
            Sprite::from_color(Color::srgb(0.58, 0.6, 0.64), size),
            Transform::from_translation(centre.extend(-1.0)),
        ));
    }
    for i in 0..HULL.len() {
        let (a, b) = (corners[i], corners[(i + 1) % HULL.len()]);
        let size = (b - a).abs() + 24.0;
        wall(&mut commands, (a + b) / 2.0, size);
    }
    wall(&mut commands, Vec2::new(-180.0, 130.0), Vec2::new(24.0, 280.0));
    lamp(&mut commands, Vec2::new(-420.0, 120.0), 22.0, WARM);
    lamp(&mut commands, Vec2::new(540.0, 0.0), 20.0, COLD);
}

/// The ship's corners, in order.
const HULL: [(f32, f32); 8] = [
    (-580.0, -280.0),
    (320.0, -280.0),
    (320.0, -140.0),
    (680.0, -140.0),
    (680.0, 140.0),
    (320.0, 140.0),
    (320.0, 280.0),
    (-580.0, 280.0),
];
