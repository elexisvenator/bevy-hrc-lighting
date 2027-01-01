//! Grids that follow the camera, as fine as its zoom needs.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, zoomed_in(), LightFollow::default()));
    scene(commands, images);
}
// ANCHOR_END: with

// ANCHOR: without
pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // One grid over the whole level, 4096 units across.
    let level = commands.spawn(LightGrid::new(UVec2::new(512, 320), 8.0)).id();
    commands.spawn((Camera2d, zoomed_in(), RadianceCascades2d::new(level)));
    scene(commands, images);
}
// ANCHOR_END: without

/// A view 3 times as close as usual.
fn zoomed_in() -> Projection {
    Projection::Orthographic(OrthographicProjection {
        scale: 1.0 / 3.0,
        ..OrthographicProjection::default_2d()
    })
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-170.0, 90.0), 12.0, WARM);
    wall(&mut commands, Vec2::new(0.0, 0.0), Vec2::splat(26.0));
    wall(&mut commands, Vec2::new(110.0, 75.0), Vec2::new(10.0, 130.0));
    wall(&mut commands, Vec2::new(60.0, -95.0), Vec2::new(150.0, 10.0));
}
