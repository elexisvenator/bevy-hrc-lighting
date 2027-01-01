//! Wet and dirty surfaces.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use super::normal_maps::load_map;
use crate::common::{COLD, WARM, lamp, room};

pub fn with(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    // ANCHOR: sprite
    commands.spawn((
        Sprite::from_image(assets.load("guide/tiles.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/tiles_normals.png")),
            material: Some(load_map(&assets, "guide/tiles_material.png")),
            // Wetness in red and dirt in green.
            weather: Some(load_map(&assets, "guide/tiles_weather.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(2.0)),
    ));
    // ANCHOR_END: sprite
    scene(commands, images);
}

pub fn without(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Sprite::from_image(assets.load("guide/tiles.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/tiles_normals.png")),
            material: Some(load_map(&assets, "guide/tiles_material.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(2.0)),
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
            material: Some(RenderLayers::layer(2)),
            weather: Some(RenderLayers::layer(3)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading {
                // The colour of the dirt, and how dark water makes things.
                dirt: Vec3::new(0.16, 0.12, 0.08),
                wet_darkening: 0.5,
                ..default()
            }),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-200.0, 300.0), 18.0, WARM * 1.4);
    lamp(&mut commands, Vec2::new(240.0, -330.0), 18.0, COLD * 1.4);
}
