//! Bevy's bloom, over lit scenes.

use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // A lit camera is HDR already, which is all that bloom needs.
    let bloom = Bloom {
        intensity: 0.35,
        ..Bloom::NATURAL
    };
    commands.spawn((Camera2d, LightFollow::default(), bloom));
    scene(commands, images);
}
// ANCHOR_END: with

pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-420.0, 180.0), 22.0, WARM);
    lamp(&mut commands, Vec2::new(480.0, -160.0), 22.0, COLD);
    wall(&mut commands, Vec2::new(0.0, 0.0), Vec2::new(70.0, 420.0));
}
