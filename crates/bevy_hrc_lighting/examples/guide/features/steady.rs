//! Small lamps whose light doesn't flicker as they move.

use std::f32::consts::TAU;

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, room, wall};

/// A lamp that's carried about.
#[derive(Component)]
pub struct Carried;

pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // ANCHOR: with
    // A candle, 4 units across: one cell.
    let flame = Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(WARM * 5.0));
    commands.spawn((Carried, LightShape(flame.steady())));
    // ANCHOR_END: with
    scene(commands, images);
}

pub fn without(mut commands: Commands, images: ResMut<Assets<Image>>) {
    let flame = Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(WARM * 5.0));
    commands.spawn((Carried, LightShape(flame)));
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    room(&mut commands, &mut images);
    wall(&mut commands, Vec2::new(-300.0, 120.0), Vec2::splat(70.0));
    wall(&mut commands, Vec2::new(360.0, -140.0), Vec2::splat(70.0));
}

/// How long [`carried_to`] takes to go round, in seconds.
pub const LAP: f32 = 10.0;

/// Where the lamp is after `seconds`: it goes slowly round a small circle.
pub fn carried_to(seconds: f32) -> Vec2 {
    36.0 * Vec2::from_angle(seconds / LAP * TAU)
}

/// Carries it, when the sample is shown in a window.
#[allow(dead_code, reason = "the test doesn't")]
pub fn carry(time: Res<Time>, mut lamps: Query<&mut Transform, With<Carried>>) {
    for mut lamp in &mut lamps {
        let at = carried_to(time.elapsed_secs_wrapped());
        lamp.translation = at.extend(lamp.translation.z);
    }
}
