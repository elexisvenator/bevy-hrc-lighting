//! Keeping how far round light spreads, for shadows as soft as their lamps are
//! wide.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use super::low_shadows::{HEIGHTS, furniture};
use crate::common::{COLD, WARM, lamp, room};

// ANCHOR: with
pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, LightDirection::MeanAndSpread);
}
// ANCHOR_END: with

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, LightDirection::Mean);
}

fn scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    direction: LightDirection,
) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            direction,
            ..default()
        }),
        LightSurfaces {
            normals: Some(RenderLayers::layer(HEIGHTS)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading {
                shadows: 0.9,
                shadow_length: 2.5,
                height: 48.0,
                ..default()
            }),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    // A small lamp on the left, and a strip light as long as the room on the right.
    lamp(&mut commands, Vec2::new(-820.0, 0.0), 14.0, WARM * 2.0);
    let strip = Shape::rect(Vec2::ZERO, Vec2::new(14.0, 900.0), LightMaterial::lamp(COLD * 0.16));
    commands.spawn((LightShape(strip), Transform::from_xyz(880.0, 0.0, 1.0)));
    for x in [-420.0, 420.0] {
        for y in [-300.0, 0.0, 300.0] {
            furniture(&mut commands, Vec2::new(x, y), Vec2::splat(90.0), 1.0);
        }
    }
}
