//! Fog that glows where light crosses it.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, VIEW, lamp, room, wall};

pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // ANCHOR: fog
    // Fog fills the room. It takes 0.25% of the light for each unit that crosses
    // it, and sends most of that back out.
    let fog = Shape::rect(Vec2::ZERO, VIEW, LightMaterial::medium(Vec3::splat(0.9975)));
    commands.spawn(LightShape(fog.with_scatter(0.0024)));
    // ANCHOR_END: fog
    scene(commands, images);
}

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: camera
    // Fog glows by the light that reached it last frame, which is bounce light.
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            direction: LightDirection::Mean,
            bounce: Some(Bounce {
                // Dark walls, to show the fog by itself.
                wall_albedo: Vec3::ZERO,
                ..default()
            }),
            ..default()
        }),
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    for i in 0..7 {
        let y = (i as f32 - 3.0) * 150.0;
        wall(&mut commands, Vec2::new(-420.0, y), Vec2::new(40.0, 84.0));
    }
    lamp(&mut commands, Vec2::new(-760.0, 60.0), 26.0, COLD * 2.5);
}
