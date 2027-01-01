//! Other light for a second view.

use bevy::camera::Viewport;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::camera::Hdr;
use bevy_hrc_lighting::prelude::*;

use crate::common::{WARM, lamp, room, wall};

pub fn with(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // ANCHOR: minimap
    /// Only the map's camera and its lights are on this layer.
    const MAP: RenderLayers = RenderLayers::layer(1);

    // The map shows the same world, lit by grids of its own.
    commands.spawn((
        map_camera(),
        RenderLayers::from_layers(&[0, 1]),
        LightFollow::default(),
    ));
    // A beacon that lights the map, and not the world.
    let beacon = LightMaterial::lamp(Vec3::new(3.0, 60.0, 12.0));
    commands.spawn((
        LightShape(Shape::disc(Vec2::new(600.0, -250.0), 40.0, beacon)),
        MAP,
    ));
    // ANCHOR_END: minimap
    scene(&mut commands, &mut images);
}

pub fn without(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // Two views of the same light.
    commands.spawn((map_camera(), LightFollow::default()));
    scene(&mut commands, &mut images);
}

// ANCHOR: map_camera
/// A camera that draws over the corner of the main one.
fn map_camera() -> impl Bundle {
    (
        Camera2d,
        // Both cameras must have it, or neither.
        Hdr,
        Camera {
            order: 1,
            viewport: Some(Viewport {
                physical_position: UVec2::new(1340, 60),
                physical_size: UVec2::new(520, 292),
                ..default()
            }),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            scale: 1920.0 / 520.0,
            ..OrthographicProjection::default_2d()
        }),
    )
}
// ANCHOR_END: map_camera

fn scene(commands: &mut Commands, images: &mut Assets<Image>) {
    commands.spawn((Camera2d, LightFollow::default()));
    room(commands, images);
    wall(commands, Vec2::new(-200.0, 200.0), Vec2::new(40.0, 600.0));
    wall(commands, Vec2::new(250.0, -200.0), Vec2::new(40.0, 600.0));
    lamp(commands, Vec2::new(-600.0, 200.0), 26.0, WARM * 1.2);
}
