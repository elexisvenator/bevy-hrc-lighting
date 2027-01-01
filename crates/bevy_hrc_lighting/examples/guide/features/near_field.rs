//! The light right round each cell, which the cascade leaves out.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::room;

pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, GridLighting::default());
}

// ANCHOR: without
pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    let lighting = GridLighting {
        near_field: false,
        ..default()
    };
    scene(commands, images, lighting);
}
// ANCHOR_END: without

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, lighting: GridLighting) {
    commands.spawn((
        Camera2d,
        LightFollow {
            pixels_per_cell: 16.0,
            ..LightFollow::new(lighting)
        },
        RadianceCascades2d {
            // The light alone: what shows of the smoke's own glow is the same.
            view: LightView::Light,
            exposure: 0.35,
            ..default()
        },
    ));
    room(&mut commands, &mut images);
    // Thick glowing smoke: most of what lights a cell of it is right beside it.
    for (x, y, radius, light) in [
        (-420.0, 60.0, 230.0, Vec3::new(0.9, 0.45, 0.15)),
        (380.0, -60.0, 280.0, Vec3::new(0.2, 0.45, 0.9)),
    ] {
        let smoke = LightMaterial {
            emission: light * 0.03,
            absorption: Vec3::splat(0.03),
        };
        commands.spawn(LightShape(Shape::disc(Vec2::new(x, y), radius, smoke)));
    }
}
