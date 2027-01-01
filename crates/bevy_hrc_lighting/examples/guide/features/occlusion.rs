//! Shade in corners and round the foot of things.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use super::low_shadows::{HEIGHTS, furniture};
use crate::common::{WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    let shading = Shading {
        // How dark it gets at most, and how far it looks, in world units.
        occlusion: 0.9,
        occlusion_radius: 64.0,
        // How high a height of 1 in the map stands, and walls.
        height: 48.0,
        wall_height: 64.0,
        ..default()
    };
    scene(commands, images, shading);
}
// ANCHOR_END: with

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    let shading = Shading {
        occlusion: 0.0,
        ..default()
    };
    scene(commands, images, shading);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, shading: Shading) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            // Occlusion does without it, but other shading goes by it.
            direction: LightDirection::Mean,
            ..default()
        }),
        // Heights come from the normal maps. Walls shade without them.
        LightSurfaces {
            normals: Some(RenderLayers::layer(HEIGHTS)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(shading),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    wall(&mut commands, Vec2::new(-300.0, -290.0), Vec2::new(40.0, 400.0));
    lamp(&mut commands, Vec2::new(250.0, 330.0), 40.0, WARM);
    for (x, y, side, height) in [
        (-620.0, -260.0, 150.0, 1.0),
        (-470.0, -400.0, 110.0, 0.7),
        (-700.0, 260.0, 130.0, 1.0),
        (-560.0, 290.0, 120.0, 0.6),
        (120.0, -160.0, 160.0, 1.0),
        (290.0, -170.0, 150.0, 0.8),
        (200.0, -330.0, 150.0, 1.0),
        (640.0, -40.0, 120.0, 0.5),
    ] {
        furniture(&mut commands, Vec2::new(x, y), Vec2::splat(side), height);
    }
}
