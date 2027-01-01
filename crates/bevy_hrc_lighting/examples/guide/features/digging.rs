//! The cave of [`canvas`](super::canvas), with its two halves blasted into one.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use super::canvas::{self, dig, ground, picture};
use super::run;

/// Where the blast is, in the ground's texels, and how far it gets.
const BLAST: (Vec2, f32) = (Vec2::new(222.0, 128.0), 42.0);

/// After it.
pub fn with(world: &mut World) {
    run(
        world,
        |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
            ground(&mut commands, &mut images);
            picture(&mut commands, &mut images, Some(BLAST));
        },
    );
    world
        .run_system_once_with(dig, BLAST)
        .expect("there's ground to dig");
}

/// Before it.
pub fn without(world: &mut World) {
    run(world, canvas::with);
}
