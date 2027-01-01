//! Lamps drawn finer than the grid.

use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;
use bevy_hrc_lighting::{GlowImage, Painting};

use crate::common::{room, wall};

/// Where the lamps are, how big and how bright.
const LAMPS: [(Vec2, f32, Vec3); 3] = [
    (Vec2::new(-420.0, 160.0), 70.0, Vec3::new(4.0, 2.4, 1.1)),
    (Vec2::new(430.0, -130.0), 46.0, Vec3::new(1.2, 2.4, 4.6)),
    (Vec2::new(40.0, -300.0), 26.0, Vec3::new(4.0, 1.0, 0.8)),
];

// ANCHOR: with
pub fn with(commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut grid = coarse_grid();
    // The lamps again, in an image with 8 texels for each of the grid's cells.
    let size = grid.extent();
    let mut lamps = Painting::new(grid.size * 8, LightMaterial::EMPTY, 0.0);
    let texel = grid.cell_size / 8.0;
    for (at, radius, light) in LAMPS {
        // Row 0 is at the top.
        let centre = (size / 2.0 + Vec2::new(at.x, -at.y)) / texel;
        lamps.fill_circle(centre, radius / texel, LightMaterial::lamp(light), 0.0);
    }
    let glow = GlowImage::from_painting(&lamps, -size / 2.0, size / 2.0, &mut images);
    grid.lighting.glow_image = Some(glow);
    scene(commands, images, grid);
}
// ANCHOR_END: with

pub fn without(commands: Commands, images: ResMut<Assets<Image>>) {
    scene(commands, images, coarse_grid());
}

/// A cell every 16 units: big enough to see.
fn coarse_grid() -> LightGrid {
    LightGrid::new(UVec2::new(128, 128), 16.0)
}

fn scene(mut commands: Commands, mut images: ResMut<Assets<Image>>, grid: LightGrid) {
    let grid = commands.spawn(grid).id();
    commands.spawn((Camera2d, RadianceCascades2d::new(grid)));
    for (at, radius, light) in LAMPS {
        let lamp = LightMaterial::lamp(light);
        commands.spawn(LightShape(Shape::disc(at, radius, lamp)));
    }
    room(&mut commands, &mut images);
    wall(&mut commands, Vec2::new(0.0, 60.0), Vec2::splat(96.0));
}
