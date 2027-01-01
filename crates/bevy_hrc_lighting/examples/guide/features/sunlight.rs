//! Sunlight through windows.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{HOUSE, WARM, house, lamp};

// ANCHOR: with
pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    let sun = LightSun {
        // Lit floors light the rest of the house a little.
        bounce: 0.0006,
        // High on the left, so its light falls down and to the right.
        ..LightSun::new(Dir2::from_angle(130_f32.to_radians()), Vec3::new(7.0, 6.2, 4.8))
    };
    scene(commands, images, Some(sun));
}
// ANCHOR_END: with

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, None);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, sun: Option<LightSun>) {
    // ANCHOR: space
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            sun,
            // The sun shines in through open space, so everywhere is, at first.
            background: Background::SPACE,
            ..default()
        }),
    ));
    // Indoors isn't.
    let indoors = Shape::rect(Vec2::ZERO, HOUSE, LightMaterial::EMPTY);
    commands.spawn(LightShape(indoors.with_open(-1.0)));
    // ANCHOR_END: space
    house(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(560.0, 250.0), 14.0, WARM);
}
