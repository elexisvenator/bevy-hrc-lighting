//! What the samples have in common: a floor to light, and walls and lamps.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_hrc_lighting::prelude::*;

/// How much of the world the camera shows: a unit a pixel, at 1080p.
pub const VIEW: Vec2 = Vec2::new(1920.0, 1080.0);
/// A lamp's light: warm, and much brighter than white.
pub const WARM: Vec3 = Vec3::new(44.0, 31.0, 19.0);
/// A cold one's.
pub const COLD: Vec3 = Vec3::new(16.0, 27.0, 44.0);

/// A tiled floor under the whole view, and well past it.
pub fn floor(commands: &mut Commands, images: &mut Assets<Image>) {
    const TILE: f32 = 60.0;
    let tiles = UVec2::new(64, 48);
    let texels = (0..tiles.y)
        .flat_map(|y| (0..tiles.x).map(move |x| (x + y) % 2 == 0))
        .flat_map(|even| {
            if even {
                [158, 155, 152, 255]
            } else {
                [142, 140, 139, 255]
            }
        })
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: tiles.x,
            height: tiles.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    commands.spawn((
        Sprite {
            custom_size: Some(tiles.as_vec2() * TILE),
            ..Sprite::from_image(images.add(image))
        },
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
}

// ANCHOR: wall
/// A wall: a sprite that shows it, and a shape that blocks light.
pub fn wall(commands: &mut Commands, centre: Vec2, size: Vec2) {
    commands.spawn((
        Transform::from_translation(centre.extend(1.0)),
        Sprite::from_color(Color::srgb(0.36, 0.38, 0.45), size),
        LightShape(Shape::rect(Vec2::ZERO, size, LightMaterial::wall())),
    ));
}
// ANCHOR_END: wall

// ANCHOR: lamp
/// A round lamp. It shows by its own light, so it needs no sprite.
pub fn lamp(commands: &mut Commands, centre: Vec2, radius: f32, light: Vec3) {
    commands.spawn((
        Transform::from_translation(centre.extend(1.0)),
        LightShape(Shape::disc(Vec2::ZERO, radius, LightMaterial::lamp(light))),
    ));
}
// ANCHOR_END: lamp

/// Walls round the edge of the view, and a floor.
pub fn room(commands: &mut Commands, images: &mut Assets<Image>) {
    floor(commands, images);
    let (half, thick) = (VIEW / 2.0, 48.0);
    for side in [-1.0, 1.0] {
        let x = side * (half.x - thick / 2.0);
        wall(commands, Vec2::new(x, 0.0), Vec2::new(thick, VIEW.y));
        let y = side * (half.y - thick / 2.0);
        wall(commands, Vec2::new(0.0, y), Vec2::new(VIEW.x, thick));
    }
}

/// A house in the open, with windows along its top and its left: what's drawn of
/// it, and its walls. What makes the ground outside open space is up to each
/// sample.
pub fn house(commands: &mut Commands, images: &mut Assets<Image>) {
    floor(commands, images);
    // Grass, with the house's floor showing through the hole in it.
    let grass = Color::srgb(0.30, 0.42, 0.24);
    let (wide, high) = (HOUSE.x / 2.0, HOUSE.y / 2.0);
    for side in [-1.0, 1.0] {
        let (w, h) = (1000.0, 3000.0);
        commands.spawn((
            Sprite::from_color(grass, Vec2::new(w, h)),
            Transform::from_xyz(side * (wide + w / 2.0), 0.0, 0.0),
        ));
        commands.spawn((
            Sprite::from_color(grass, Vec2::new(HOUSE.x, w)),
            Transform::from_xyz(0.0, side * (high + w / 2.0), 0.0),
        ));
    }
    let thick = 32.0;
    wall(
        commands,
        Vec2::new(0.0, -high),
        Vec2::new(HOUSE.x + thick, thick),
    );
    wall(commands, Vec2::new(wide, 0.0), Vec2::new(thick, HOUSE.y));
    // A wall between windows, each way.
    for i in 0..5 {
        let along = (i as f32 / 4.0 - 0.5) * (HOUSE.x - 140.0);
        wall(commands, Vec2::new(along, high), Vec2::new(172.0, thick));
    }
    for i in 0..3 {
        let along = (i as f32 / 2.0 - 0.5) * (HOUSE.y - 140.0);
        wall(commands, Vec2::new(-wide, along), Vec2::new(thick, 172.0));
    }
    // Something for the light to fall on.
    wall(commands, Vec2::new(40.0, 60.0), Vec2::new(60.0, 60.0));
    wall(commands, Vec2::new(380.0, -80.0), Vec2::new(32.0, 420.0));
}

/// The size of the [`house`].
pub const HOUSE: Vec2 = Vec2::new(1400.0, 760.0);
