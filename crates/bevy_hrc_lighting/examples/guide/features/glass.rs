//! Glass that tints light, smoke that dims it, and gas that glows.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, lamp, room, wall};

pub fn with(mut commands: Commands, images: ResMut<Assets<Image>>) {
    // ANCHOR: glass
    // Stained glass in each gap: how much red, green and blue gets through.
    let panes = [
        (-420.0, Vec3::new(1.0, 0.12, 0.08)),
        (0.0, Vec3::new(0.15, 0.9, 0.2)),
        (420.0, Vec3::new(0.1, 0.25, 1.0)),
    ];
    for (x, tint) in panes {
        let size = Vec2::new(240.0, 16.0);
        let glass = LightMaterial::glass(tint, size.y);
        commands.spawn((
            Transform::from_xyz(x, 110.0, 1.0),
            Sprite::from_color(Color::srgb_from_array((tint * 0.8).to_array()), size),
            LightShape(Shape::rect(Vec2::ZERO, size, glass)),
        ));
    }
    // ANCHOR_END: glass
    // ANCHOR: smoke
    // Smoke: 99.4% of the light gets through each unit that it crosses.
    let smoke = LightMaterial::medium(Vec3::splat(0.994));
    commands.spawn((
        Transform::from_xyz(300.0, 330.0, 0.0),
        LightShape(Shape::disc(Vec2::ZERO, 90.0, smoke)),
    ));
    // Hot gas, which gives light and blocks none.
    let gas = LightMaterial::glow(Vec3::new(0.012, 0.004, 0.02));
    commands.spawn((
        Transform::from_xyz(-640.0, -330.0, 0.0),
        LightShape(Shape::disc(Vec2::ZERO, 110.0, gas)),
    ));
    // ANCHOR_END: smoke
    scene(commands, images);
}

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    room(&mut commands, &mut images);
    for (x, width) in [(-740.0, 400.0), (-210.0, 180.0), (210.0, 180.0), (740.0, 400.0)] {
        wall(&mut commands, Vec2::new(x, 110.0), Vec2::new(width, 40.0));
    }
    lamp(&mut commands, Vec2::new(0.0, 340.0), 34.0, WARM * 1.6);
}
