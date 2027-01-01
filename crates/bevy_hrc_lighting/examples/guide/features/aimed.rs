//! Lamps that shine one way.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            // Without this, aimed lamps shine all round.
            aimed: true,
            ..default()
        }),
    ));
    scene(commands, images);
}
// ANCHOR_END: with

pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: lamps
    // A torch, which shines the way its entity faces.
    let bulb = Shape::disc(Vec2::ZERO, 12.0, LightMaterial::lamp(WARM * 1.5));
    commands.spawn((
        Transform::from_xyz(-700.0, -280.0, 1.0).with_rotation(Quat::from_rotation_z(0.5)),
        LightShape(bulb.aimed(Aim::default())),
    ));
    // A screen: as wide as it goes, and softer towards its sides.
    let screen = Shape::rect(Vec2::ZERO, Vec2::new(16.0, 260.0), LightMaterial::lamp(COLD * 0.4));
    commands.spawn((
        Transform::from_xyz(840.0, 0.0, 1.0),
        LightShape(screen.aimed(Aim {
            angle: 180_f32.to_radians(),
            half_angle: 1.5,
            softness: 1.0,
        })),
    ));
    // ANCHOR_END: lamps
    for at in [Vec2::new(-150.0, 20.0), Vec2::new(200.0, -200.0), Vec2::new(330.0, 190.0)] {
        wall(&mut commands, at, Vec2::splat(70.0));
    }
    room(&mut commands, &mut images);
}
