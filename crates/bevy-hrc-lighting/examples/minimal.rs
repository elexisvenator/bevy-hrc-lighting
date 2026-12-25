//! A lamp circling a pillar: the least it takes to light a 2D scene.
//!
//! ```text
//! cargo run -p bevy-hrc-lighting --example minimal
//! ```

use bevy::camera::Hdr;
use bevy::prelude::*;
use bevy_hrc_lighting::{LightFollow, LightGrid, LightShape, LightingPlugin, Material, Shape};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, LightingPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, circle)
        .run();
}

#[derive(Component)]
struct Circling;

fn setup(mut commands: Commands) {
    // The floor. Its colour is lit; nothing about it needs to know.
    commands.spawn(Sprite::from_color(
        Color::srgb(0.6, 0.6, 0.65),
        Vec2::splat(2000.0),
    ));

    // A camera lit by grids that follow it, with a cell every 4 pixels.
    let grid = LightGrid::new(UVec2::splat(64), 1.0);
    // Light values above 1 are normal, so it's HDR.
    commands.spawn((Camera2d, Hdr, LightFollow::new(grid)));

    // Something in the way...
    commands.spawn(LightShape(Shape::disc(Vec2::ZERO, 60.0, Material::wall())));
    // ...and something to light it, which moves with its entity.
    commands.spawn((
        Circling,
        LightShape(Shape::disc(
            Vec2::ZERO,
            24.0,
            Material::lamp(Vec3::new(20.0, 15.0, 10.0)),
        )),
    ));
}

fn circle(time: Res<Time>, mut lamps: Query<&mut Transform, With<Circling>>) {
    for mut lamp in &mut lamps {
        lamp.translation = (Vec2::from_angle(time.elapsed_secs()) * 200.0).extend(0.0);
    }
}
