//! Screens and signs that show by their own light.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use super::normal_maps::load_map;
use crate::common::{WARM, lamp, room};

pub fn with(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    // ANCHOR: sprite
    commands.spawn((
        Sprite::from_image(assets.load("guide/console.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/console_normals.png")),
            // This one is a picture, so it's loaded as one.
            emissive: Some(assets.load("guide/console_emissive.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(4.0)),
    ));
    // ANCHOR_END: sprite
    // ANCHOR: glow
    // The map only shows. For the screens to light the room too, give it some
    // thin light where they are.
    for (x, tint) in [(-248.0, Vec3::new(0.2, 0.9, 1.0)), (248.0, Vec3::new(0.3, 1.0, 0.5))] {
        let glow = LightMaterial::glow(tint * 0.004);
        let screen = Shape::rect(Vec2::ZERO, Vec2::new(400.0, 240.0), glow);
        commands.spawn((LightShape(screen), Transform::from_xyz(x, 64.0, 0.0)));
    }
    // ANCHOR_END: glow
    scene(commands, images);
}

pub fn without(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Sprite::from_image(assets.load("guide/console.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/console_normals.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(4.0)),
    ));
    scene(commands, images);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            direction: LightDirection::Mean,
            ..default()
        }),
        LightSurfaces {
            normals: Some(RenderLayers::layer(1)),
            emissive: Some(RenderLayers::layer(4)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading::default()),
            // What glow in the grid shows is hidden, as the map shows it better.
            glow_strength: 0.0,
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-780.0, 400.0), 20.0, WARM);
}
