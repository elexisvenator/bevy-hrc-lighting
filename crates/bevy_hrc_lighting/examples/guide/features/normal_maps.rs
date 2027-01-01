//! Sprites that take the light as if they had depth.

use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room};

// ANCHOR: load
/// Loads a surface map. They hold numbers, not colours, so Bevy mustn't convert
/// them from sRGB as it does pictures.
pub fn load_map(assets: &AssetServer, path: &'static str) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| settings.is_srgb = false)
        .load(path)
}
// ANCHOR_END: load

pub fn with(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    // ANCHOR: crate
    for (i, turn) in TURNS.into_iter().enumerate() {
        commands.spawn((
            crate_at(i, turn),
            Sprite::from_image(assets.load("guide/crate.png")),
            LitSprite {
                normals: Some(load_map(&assets, "guide/crate_normals.png")),
                ..default()
            },
        ));
    }
    // ANCHOR_END: crate
    scene(commands, images);
}

pub fn without(mut commands: Commands, assets: Res<AssetServer>, images: ResMut<Assets<Image>>) {
    for (i, turn) in TURNS.into_iter().enumerate() {
        let sprite = Sprite::from_image(assets.load("guide/crate.png"));
        commands.spawn((crate_at(i, turn), sprite));
    }
    scene(commands, images);
}

const TURNS: [f32; 6] = [0.0, 0.5, -0.2, 0.25, 0.0, -0.6];

fn crate_at(i: usize, turn: f32) -> Transform {
    let (x, y) = ((i % 3) as f32 - 1.0, (i / 3) as f32 - 0.5);
    Transform::from_xyz(x * 420.0, y * 400.0, 1.0)
        .with_rotation(Quat::from_rotation_z(turn))
        .with_scale(Vec3::splat(2.0))
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            // Shading goes by where the light comes from.
            direction: LightDirection::Mean,
            ..default()
        }),
        // The layer that normal maps are drawn on. Keep it for them alone.
        LightSurfaces {
            normals: Some(RenderLayers::layer(1)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading {
                // Only what normal maps do by themselves.
                occlusion: 0.0,
                // Low lamps, which rake across the crates.
                light_height: 0.6,
                ..default()
            }),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-700.0, 300.0), 26.0, WARM * 1.5);
    lamp(&mut commands, Vec2::new(720.0, -320.0), 26.0, COLD * 1.3);
}
