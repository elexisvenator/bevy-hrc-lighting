//! Lighting only some of what's drawn.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, floor, lamp};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // What's white on this layer is lit. The rest shows as it's drawn.
    const LIT: RenderLayers = RenderLayers::layer(1);
    commands.spawn((Camera2d, LightFollow::default(), LightMask { layers: LIT }));
    // The rooms' floors, in white.
    for (centre, size) in ROOMS {
        commands.spawn((
            Sprite::from_color(Color::WHITE, size),
            Transform::from_translation(centre.extend(0.0)),
            LIT,
        ));
    }
    scene(commands, images);
}
// ANCHOR_END: with

pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    scene(commands, images);
}

/// The middle and size of each room's floor.
const ROOMS: [(Vec2, Vec2); 3] = [
    (Vec2::new(-440.0, 0.0), Vec2::new(760.0, 860.0)),
    (Vec2::new(30.0, 0.0), Vec2::new(180.0, 160.0)),
    (Vec2::new(490.0, 0.0), Vec2::new(740.0, 700.0)),
];

/// Two rooms with a passage between them, cut out of solid rock.
fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    floor(&mut commands, &mut images);
    // The rock: all round the rooms, in the colour it's meant to have.
    let rock = |left: f32, right: f32, low: f32, high: f32| {
        (Vec2::new(left + right, low + high) / 2.0, Vec2::new(right - left, high - low))
    };
    for (centre, size) in [
        rock(-960.0, 960.0, 430.0, 540.0),
        rock(-960.0, 960.0, -540.0, -430.0),
        rock(-960.0, -820.0, -430.0, 430.0),
        rock(860.0, 960.0, -430.0, 430.0),
        rock(-60.0, 120.0, 80.0, 430.0),
        rock(-60.0, 120.0, -430.0, -80.0),
        rock(120.0, 860.0, 350.0, 430.0),
        rock(120.0, 860.0, -430.0, -350.0),
    ] {
        commands.spawn((
            Sprite::from_color(Color::srgb(0.17, 0.25, 0.33), size),
            Transform::from_translation(centre.extend(1.0)),
            LightShape(Shape::rect(Vec2::ZERO, size, LightMaterial::wall())),
        ));
    }
    lamp(&mut commands, Vec2::new(-560.0, 150.0), 30.0, WARM * 1.2);
}
