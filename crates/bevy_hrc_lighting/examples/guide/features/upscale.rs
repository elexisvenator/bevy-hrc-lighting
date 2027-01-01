//! How light is brought from cells to pixels.

use bevy::prelude::*;
use bevy_hrc_lighting::Upscale;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, floor, lamp, wall};

pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, Upscale::WallAware);
}

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, Upscale::Bilinear);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, upscale: Upscale) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow {
            // Coarse cells, to show what it does.
            pixels_per_cell: 32.0,
            ..default()
        },
        RadianceCascades2d {
            // `Upscale::WallAware`, which is the default.
            upscale,
            ..default()
        },
        // Three times as close as usual: 10.7 units a cell.
        Projection::Orthographic(OrthographicProjection {
            scale: 1.0 / 3.0,
            ..OrthographicProjection::default_2d()
        }),
    ));
    // ANCHOR_END: camera
    floor(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-170.0, 40.0), 20.0, WARM);
    lamp(&mut commands, Vec2::new(230.0, -110.0), 12.0, COLD * 0.5);
    wall(&mut commands, Vec2::new(32.0, 60.0), Vec2::new(22.0, 260.0));
    wall(&mut commands, Vec2::new(-110.0, -96.0), Vec2::new(160.0, 22.0));
    wall(&mut commands, Vec2::new(190.0, 20.0), Vec2::new(64.0, 64.0));
}
