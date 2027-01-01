//! Lighting only the cells that are in view.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, following(GridLighting::default())));
    scene(commands, images);
}
// ANCHOR_END: with

// ANCHOR: without
pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    let lighting = GridLighting {
        only_seen: false,
        ..default()
    };
    commands.spawn((Camera2d, following(lighting)));
    scene(commands, images);
}
// ANCHOR_END: without

/// Grids that reach well past the screen, for the lamps beyond it.
fn following(lighting: GridLighting) -> LightFollow {
    LightFollow::new(GridLighting {
        range: Some(512.0),
        ..lighting
    })
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-560.0, 220.0), 26.0, WARM * 1.2);
    lamp(&mut commands, Vec2::new(600.0, -240.0), 26.0, COLD * 1.2);
    wall(&mut commands, Vec2::new(-100.0, 60.0), Vec2::new(60.0, 300.0));
    wall(&mut commands, Vec2::new(260.0, -60.0), Vec2::new(300.0, 60.0));
}
