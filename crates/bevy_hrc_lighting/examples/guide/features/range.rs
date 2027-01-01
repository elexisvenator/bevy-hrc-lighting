//! Light that only goes so far, which costs less.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            // In world units. Light reaches at least this far, and is gone by
            // 768 here: see "How far light goes" in the guide.
            range: Some(256.0),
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
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-780.0, 380.0), 24.0, WARM * 1.4);
    lamp(&mut commands, Vec2::new(780.0, -380.0), 24.0, COLD * 1.4);
    for at in [Vec2::new(-560.0, 190.0), Vec2::new(0.0, 0.0), Vec2::new(560.0, -190.0)] {
        wall(&mut commands, at, Vec2::splat(70.0));
    }
}
