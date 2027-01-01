//! The samples that are about using the lighting well, rather than any one
//! feature of it.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, lamp, room, wall};

// ANCHOR: quality
/// A setting for the player to pick.
#[derive(Resource, Clone, Copy, Default)]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

/// Run this when it changes: `set_quality.run_if(resource_changed::<Quality>)`.
pub fn set_quality(quality: Res<Quality>, mut cameras: Query<&mut LightFollow>) {
    for mut follow in &mut cameras {
        follow.pixels_per_cell = match *quality {
            Quality::Low => 8.0,
            Quality::Medium => 4.0,
            Quality::High => 2.0,
        };
        // After the grid itself, bounce light is what costs most of the light.
        follow.lighting.bounce = match *quality {
            Quality::Low => None,
            Quality::Medium | Quality::High => Some(Bounce::default()),
        };
    }
}
// ANCHOR_END: quality

/// Something for them to change.
pub fn test_scene(world: &mut World) {
    crate::features::run(
        world,
        |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
            let lighting = GridLighting {
                direction: LightDirection::Mean,
                bounce: Some(Bounce::default()),
                ..default()
            };
            commands.spawn((Camera2d, LightFollow::new(lighting)));
            room(&mut commands, &mut images);
            lamp(&mut commands, Vec2::new(-400.0, 100.0), 24.0, WARM);
            wall(&mut commands, Vec2::ZERO, Vec2::new(80.0, 400.0));
        },
    );
}
