//! The small blur that hides the cascade's pattern.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, floor, lamp, wall};

pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, GridLighting::default());
}

// ANCHOR: without
pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    let lighting = GridLighting {
        blur: false,
        ..default()
    };
    scene(commands, images, lighting);
}
// ANCHOR_END: without

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, lighting: GridLighting) {
    commands.spawn((
        Camera2d,
        LightFollow {
            // Big cells, to show the pattern.
            pixels_per_cell: 16.0,
            ..LightFollow::new(lighting)
        },
    ));
    floor(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-700.0, 60.0), 40.0, WARM);
    wall(&mut commands, Vec2::new(-280.0, 120.0), Vec2::new(64.0, 320.0));
    wall(&mut commands, Vec2::new(120.0, -260.0), Vec2::new(200.0, 64.0));
}
