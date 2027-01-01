//! Smoke that is thicker in some places than in others, on a canvas.

use bevy::prelude::*;
use bevy_hrc_lighting::Painting;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room, wall};
use crate::maps::noise;

pub fn with(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: smoke
    // A cloud of smoke, 256 texels by 144, over 1280 by 720 world units.
    let mut smoke = Painting::new(UVec2::new(256, 144), LightMaterial::EMPTY, 0.0);
    for y in 0..144 {
        for x in 0..256 {
            let thick = thickness(Vec2::new(x as f32, y as f32));
            let smoke_here = LightMaterial {
                emission: Vec3::ZERO,
                // Takes blue first, so light turns redder as it crosses.
                absorption: Vec3::new(0.010, 0.013, 0.017) * thick,
            };
            smoke.set(IVec2::new(x, y), smoke_here, 0.0);
        }
    }
    let size = Vec2::new(1280.0, 720.0);
    commands.spawn(LightCanvas::from_painting(&smoke, size, &mut images));
    // ANCHOR_END: smoke
    scene(commands, images);
}

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images);
}

/// How thick the smoke is at a texel, 0 to 1.
fn thickness(p: Vec2) -> f32 {
    let billow = 0.55 * noise(p, 34.0) + 0.3 * noise(p, 15.0) + 0.15 * noise(p, 6.0);
    let from_middle = ((p - Vec2::new(128.0, 72.0)) / Vec2::new(122.0, 66.0)).length();
    ((billow - 0.36) * 3.0).clamp(0.0, 1.0) * (1.0 - from_middle).clamp(0.0, 0.3) / 0.3
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((Camera2d, LightFollow::default()));
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-780.0, 200.0), 30.0, WARM * 1.6);
    lamp(&mut commands, Vec2::new(780.0, -200.0), 30.0, COLD * 1.2);
    wall(&mut commands, Vec2::new(0.0, 390.0), Vec2::new(60.0, 160.0));
}
