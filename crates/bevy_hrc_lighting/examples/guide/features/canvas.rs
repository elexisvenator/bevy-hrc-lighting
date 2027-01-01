//! Images of what lights and blocks light: a cave that can be dug.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_hrc_lighting::Painting;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, VIEW, WARM, lamp};
use crate::maps::noise;

pub fn with(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    ground(&mut commands, &mut images);
    picture(&mut commands, &mut images, None);
}

/// The rock's picture alone, which light goes straight through.
pub fn without(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    picture(&mut commands, &mut images, None);
}

/// What light makes of the cave.
pub fn ground(commands: &mut Commands, images: &mut Assets<Image>) {
    // ANCHOR: canvas
    // The ground, a texel for every 4 units: each is rock or air.
    let mut ground = Painting::new(UVec2::new(480, 270), LightMaterial::EMPTY, 0.0);
    for y in 0..270 {
        for x in 0..480 {
            let texel = IVec2::new(x, y);
            if is_rock(texel) {
                ground.set(texel, LightMaterial::wall(), 0.0);
            }
        }
    }
    let canvas = LightCanvas::from_painting(&ground, VIEW, images);
    commands.spawn((canvas, Ground(ground)));
    // ANCHOR_END: canvas
}

// ANCHOR: dig
/// What the ground is made of, kept to be changed.
#[derive(Component)]
pub struct Ground(Painting);

/// Blasts a round hole in the ground: light comes through it at once.
pub fn dig(
    blast: In<(Vec2, f32)>,
    mut grounds: Query<(&mut Ground, &LightCanvas)>,
    mut images: ResMut<Assets<Image>>,
) {
    let (texel, radius) = *blast;
    for (mut ground, canvas) in &mut grounds {
        ground.0.fill_circle(texel, radius, LightMaterial::EMPTY, 0.0);
        canvas.write_painting(&ground.0, &mut images);
    }
}
// ANCHOR_END: dig

/// Two caverns with rough walls and some loose rocks in them.
fn is_rock(texel: IVec2) -> bool {
    let p = texel.as_vec2();
    let cavern = |middle: Vec2, size: Vec2| (((p - middle) / size).length() - 1.0) * size.y;
    let out = cavern(Vec2::new(122.0, 130.0), Vec2::new(100.0, 92.0))
        .min(cavern(Vec2::new(368.0, 142.0), Vec2::new(92.0, 88.0)));
    let rough = 44.0 * (noise(p, 26.0) - 0.5) + 18.0 * (noise(p, 9.0) - 0.5);
    out + rough > 0.0 || noise(p + 300.0, 17.0) > 0.9
}

/// The cave as it looks, with a hole in it if there's been a blast, and its lamps.
pub fn picture(commands: &mut Commands, images: &mut Assets<Image>, blast: Option<(Vec2, f32)>) {
    commands.spawn((Camera2d, LightFollow::default()));
    let (wide, high) = (480, 270);
    let texels = (0..wide * high)
        .flat_map(|i| {
            let texel = IVec2::new(i % wide, i / wide);
            let p = texel.as_vec2();
            let dug = blast.is_some_and(|(at, radius)| (p + 0.5).distance(at) < radius);
            let grain = 0.8 + 0.25 * noise(p, 3.0) + 0.15 * noise(p, 11.0);
            let colour = if is_rock(texel) && !dug {
                Vec3::new(92.0, 96.0, 112.0)
            } else {
                Vec3::new(168.0, 146.0, 122.0)
            };
            let [r, g, b] = (colour * grain).to_array().map(|c| c as u8);
            [r, g, b, 255]
        })
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: wide as u32,
            height: high as u32,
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
            custom_size: Some(VIEW),
            ..Sprite::from_image(images.add(image))
        },
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
    lamp(commands, Vec2::new(-560.0, 30.0), 22.0, WARM * 1.4);
    lamp(commands, Vec2::new(650.0, -150.0), 16.0, COLD * 0.6);
}
