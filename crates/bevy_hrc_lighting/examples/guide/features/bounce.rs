//! Light that bounces off walls, in their colour.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, lamp, room, wall};

// ANCHOR: with
pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            // Walls need to know which way the light beside them is going.
            direction: LightDirection::Mean,
            bounce: Some(Bounce::default()),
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
    painted_wall(&mut commands, Vec2::new(-700.0, 0.0), Color::srgb(0.9, 0.15, 0.1));
    painted_wall(&mut commands, Vec2::new(700.0, 0.0), Color::srgb(0.1, 0.75, 0.2));
    wall(&mut commands, Vec2::new(0.0, -110.0), Vec2::new(260.0, 90.0));
    lamp(&mut commands, Vec2::new(0.0, 300.0), 36.0, WARM);
}

// ANCHOR: albedo
/// A wall that's painted `paint`, and lights the room in that colour.
fn painted_wall(commands: &mut Commands, centre: Vec2, paint: Color) {
    let size = Vec2::new(60.0, 760.0);
    let shape = Shape::rect(Vec2::ZERO, size, LightMaterial::wall());
    commands.spawn((
        Transform::from_translation(centre.extend(1.0)),
        Sprite::from_color(paint, size),
        LightShape(shape.with_albedo(paint)),
    ));
}
// ANCHOR_END: albedo
