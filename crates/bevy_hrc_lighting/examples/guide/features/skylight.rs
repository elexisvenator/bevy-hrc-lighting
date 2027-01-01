//! Light from all round the edge of the grid: the sky.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, house, lamp};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // Blue from above, and dimmer towards the bottom of the screen.
    let sky = EdgeRing::from_fn(64, |angle| {
        let up = 0.5 + 0.5 * (angle - FRAC_PI_2).cos();
        Vec3::new(0.45, 0.7, 1.1) * (0.3 + 1.2 * up)
    });
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            edge: sky,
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
    house(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(560.0, 250.0), 14.0, WARM);
}
