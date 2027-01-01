//! Shadows of things lower than the walls: furniture, crates, people.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room};

/// The layer that heights are drawn on.
pub const HEIGHTS: usize = 1;

// ANCHOR: both
/// Shadows and ambient occlusion, which look best together.
pub fn with_occlusion(commands: Commands, images: ResMut<Assets<Image>>) {
    let shading = Shading {
        // How much of a lamp's light its shadows take. 0 by default.
        shadows: 0.9,
        // How long they are, for each unit that what casts them is high.
        shadow_length: 3.5,
        // Shade round the foot of things, where their shadows start.
        occlusion: 0.9,
        occlusion_radius: 48.0,
        // How many world units high a height of 1 is, for both.
        height: 48.0,
        ..default()
    };
    scene(commands, images, shading);
}
// ANCHOR_END: both

/// Shadows alone.
pub fn with(commands: Commands, images: ResMut<Assets<Image>>) {
    let shading = Shading {
        shadows: 0.9,
        shadow_length: 3.5,
        occlusion: 0.0,
        height: 48.0,
        ..default()
    };
    scene(commands, images, shading);
}

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    let shading = Shading {
        occlusion: 0.0,
        ..default()
    };
    scene(commands, images, shading);
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, shading: Shading) {
    // ANCHOR: camera
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            direction: LightDirection::Mean,
            ..default()
        }),
        LightSurfaces {
            normals: Some(RenderLayers::layer(HEIGHTS)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(shading),
            ..default()
        },
    ));
    // ANCHOR_END: camera
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-700.0, 330.0), 28.0, WARM * 1.6);
    lamp(&mut commands, Vec2::new(720.0, 300.0), 28.0, COLD * 1.3);
    for (x, y, w, h, height) in [
        (-330.0, 120.0, 220.0, 110.0, 0.7),
        (-330.0, 235.0, 60.0, 60.0, 0.4),
        (-330.0, 5.0, 60.0, 60.0, 0.4),
        (300.0, 60.0, 110.0, 110.0, 1.0),
        (430.0, 10.0, 90.0, 90.0, 0.6),
        (20.0, -250.0, 340.0, 90.0, 0.5),
        (-560.0, -280.0, 80.0, 80.0, 1.0),
    ] {
        furniture(&mut commands, Vec2::new(x, y), Vec2::new(w, h), height);
    }
}

// ANCHOR: furniture
/// Something flat on top that stands `height` high, 0 to 1. It isn't in the grid,
/// so light goes over it.
pub fn furniture(commands: &mut Commands, centre: Vec2, size: Vec2, height: f32) {
    commands.spawn((
        Transform::from_translation(centre.extend(0.5)),
        Sprite::from_color(Color::srgb(0.62, 0.47, 0.34), size),
        // The same shape on the normal map: facing up (½, ½), this high.
        children![(
            Sprite::from_color(Color::linear_rgb(0.5, 0.5, height), size),
            RenderLayers::layer(HEIGHTS),
        )],
    ));
}
// ANCHOR_END: furniture
