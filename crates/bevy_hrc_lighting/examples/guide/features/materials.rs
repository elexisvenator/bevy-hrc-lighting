//! Shiny, metal and brushed surfaces.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use super::normal_maps::load_map;
use crate::common::{COLD, WARM, lamp, room};

pub fn with(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    // ANCHOR: sprite
    commands.spawn((
        Sprite::from_image(assets.load("guide/domes.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/domes_normals.png")),
            material: Some(load_map(&assets, "guide/domes_material.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(1.5)),
    ));
    // ANCHOR_END: sprite
    scene(commands, images);
}

pub fn without(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    commands.spawn((
        Sprite::from_image(assets.load("guide/domes.png")),
        LitSprite {
            normals: Some(load_map(&assets, "guide/domes_normals.png")),
            ..default()
        },
        Transform::from_scale(Vec3::splat(1.5)),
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
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading::default()),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-620.0, 380.0), 30.0, WARM * 1.2);
    lamp(&mut commands, Vec2::new(560.0, -390.0), 30.0, COLD * 1.2);
}
