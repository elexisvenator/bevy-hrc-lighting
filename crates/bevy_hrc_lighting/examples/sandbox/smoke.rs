//! Clouds of coloured smoke: soft at the edges, uneven with Perlin noise, and
//! always churning. Each is a [`LightCanvas`] of its own, rewritten every frame
//! as a simulation's would be, with a sprite showing the smoke.
//!
//! To the light, smoke takes some of what crosses it and sends most of that
//! back out, in its albedo's hue ([`LightCanvasAlbedo`]).

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_hrc_lighting::{LightCanvas, LightCanvasAlbedo};

use crate::canvas::{canvas_to_world, halves};
use crate::settings::Settings;

/// A cloud's images' sides, in texels: soft smoke needs few.
const TEXELS: u32 = 64;
/// How much light the thickest smoke takes, per world unit.
const THICKEST: f32 = 0.025;
/// How much of that it scatters.
const SCATTERED: f32 = 0.95;
/// How opaque the thickest smoke looks from above, as an optical depth.
const DEPTH: f32 = 1.8;

/// A cloud of smoke, for a scene.
#[derive(Clone, Copy, Debug)]
pub struct Cloud {
    /// Its middle, in canvas cells.
    pub at: Vec2,
    /// World units, to where the last wisps end.
    pub radius: f32,
    /// sRGB.
    pub colour: Vec3,
    /// Makes it unlike the others.
    pub seed: f32,
}

/// A cloud in the world, and how old it is in seconds.
#[derive(Component)]
pub struct Smoke {
    cloud: Cloud,
    age: f32,
}

pub fn spawn_clouds(commands: &mut Commands, images: &mut Assets<Image>, clouds: &[Cloud]) {
    let mut blank = |format: TextureFormat| {
        let size = Extent3d {
            width: TEXELS,
            height: TEXELS,
            depth_or_array_layers: 1,
        };
        let texel = [0; 8];
        let bytes = format.block_copy_size(None).unwrap_or(4) as usize;
        let usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
        let mut image = Image::new_fill(size, TextureDimension::D2, &texel[..bytes], format, usage);
        image.sampler = ImageSampler::linear();
        images.add(image)
    };
    for &cloud in clouds {
        let size = Vec2::splat(2.0 * cloud.radius);
        let colour = blank(TextureFormat::Rgba8UnormSrgb);
        commands.spawn((
            Smoke { cloud, age: 0.0 },
            LightCanvas {
                emission: blank(TextureFormat::Rgba16Float),
                absorption: blank(TextureFormat::Rgba16Float),
                size,
            },
            LightCanvasAlbedo(colour.clone()),
            Sprite {
                image: colour,
                custom_size: Some(size),
                ..default()
            },
            // Over all else.
            Transform::from_translation(canvas_to_world(cloud.at).extend(5.0)),
        ));
    }
}

/// Shows the clouds, if they're on, and has them churn unless things are still.
pub fn churn(
    time: Res<Time>,
    settings: Res<Settings>,
    mut clouds: Query<(
        &mut Smoke,
        &mut Visibility,
        &LightCanvas,
        &LightCanvasAlbedo,
    )>,
    mut images: ResMut<Assets<Image>>,
) {
    for (mut smoke, mut visibility, canvas, LightCanvasAlbedo(colour)) in &mut clouds {
        let shown = if settings.smoke {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
        let drawn = smoke.age > 0.0;
        if !settings.smoke || (drawn && !settings.animate) {
            continue;
        }
        smoke.age += time.delta_secs().max(1e-3);
        let Smoke { cloud, age } = *smoke;
        let thickness: Vec<f32> = (0..TEXELS * TEXELS)
            .map(|i| {
                let texel = UVec2::new(i % TEXELS, i / TEXELS).as_vec2() + 0.5;
                cloud.thickness(texel / TEXELS as f32 * 2.0 - 1.0, age)
            })
            .collect();
        let mut write = |handle: &Handle<Image>, texel: &dyn Fn(f32) -> [u8; 8]| {
            let Some(mut image) = images.get_mut(handle) else {
                return;
            };
            let Some(data) = image.data.as_mut() else {
                return;
            };
            let bytes = data.len() / thickness.len();
            for (to, &t) in data.chunks_exact_mut(bytes).zip(&thickness) {
                to.copy_from_slice(&texel(t)[..bytes]);
            }
        };
        write(&canvas.emission, &|t| {
            halves([0.0, 0.0, 0.0, SCATTERED * THICKEST * t])
        });
        write(&canvas.absorption, &|t| {
            let takes = THICKEST * t;
            halves([takes, takes, takes, 0.0])
        });
        write(colour, &|t| {
            let cover = 1.0 - (-DEPTH * t).exp();
            let mut texel = [0; 8];
            for (to, v) in texel.iter_mut().zip(cloud.colour.extend(cover).to_array()) {
                *to = (v * 255.0).round() as u8;
            }
            texel
        });
    }
}

impl Cloud {
    /// How thick it is at `p`, 0 to 1, `age` seconds in: `p` is from its middle,
    /// 1 at its radius.
    fn thickness(&self, p: Vec2, age: f32) -> f32 {
        let from = p.length();
        if from >= 1.0 {
            return 0.0;
        }
        // Noise that moves outwards through noise that changes in place, so it
        // curls rather than slides.
        let at = (1.8 * p).extend(self.seed + 0.12 * age);
        let bend = Vec3::new(perlin(at), perlin(at + 17.3), 0.0);
        let puffs = noise(at + 0.6 * bend + Vec3::new(0.0, 0.1 * age, 0.0), 3);
        // Thins out evenly, but for where the noise pushes its edge about.
        let edge = 1.0 - smooth(-0.1, 0.95, from - 0.4 * puffs);
        let within = 1.0 - smooth(0.6, 1.0, from);
        edge * within * smooth(-0.9, 0.7, puffs)
    }
}

/// Perlin noise in `octaves`, each twice as fine and half as strong as the one
/// before: about −1 to 1.
fn noise(p: Vec3, octaves: i32) -> f32 {
    (0..octaves)
        .map(|octave| {
            let scale = (octave as f32).exp2();
            perlin(p * scale + 31.7 * octave as f32) / scale
        })
        .sum()
}

/// Ken Perlin's improved noise (2002), with a hash for his table.
fn perlin(p: Vec3) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let cell = cell.as_ivec3();
    let fade = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    // How far along one of 12 slopes, each towards the middle of a cube's edge,
    // `f` is from a corner.
    let corner = |x: i32, y: i32, z: i32| {
        let at = cell + IVec3::new(x, y, z);
        let mut h = (at.x as u32).wrapping_mul(0x8da6_b343)
            ^ (at.y as u32).wrapping_mul(0xd816_3841)
            ^ (at.z as u32).wrapping_mul(0xcb1a_b31f);
        h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
        h ^= h >> 15;
        let d = f - IVec3::new(x, y, z).as_vec3();
        let (u, v) = match h % 3 {
            0 => (d.x, d.y),
            1 => (d.y, d.z),
            _ => (d.z, d.x),
        };
        (if h & 16 == 0 { u } else { -u }) + if h & 32 == 0 { v } else { -v }
    };
    let along_x = |y, z| corner(0, y, z).lerp(corner(1, y, z), fade.x);
    let along_y = |z| along_x(0, z).lerp(along_x(1, z), fade.y);
    along_y(0).lerp(along_y(1), fade.z)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
