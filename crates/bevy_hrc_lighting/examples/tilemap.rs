//! A tilemap whose walls block light and whose windows tint it, on a single
//! entity, and a torch that follows the mouse.
//!
//! ```text
//! cargo run -p bevy_hrc_lighting --example tilemap
//! ```

use bevy::camera::Hdr;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_hrc_lighting::{
    LightFollow, LightGrid, LightShape, LightShapes, LightingPlugin, Material, Shape,
};

/// World units along a tile.
const TILE: f32 = 40.0;

/// `#` for a wall, `=` for a window and `o` for a lamp.
const MAP: [&str; 14] = [
    "##############==########",
    "#        #             #",
    "#   o    #      o      #",
    "#        =             #",
    "#        =             #",
    "#        #             #",
    "####  ######  ######====",
    "#                      #",
    "#  ##      ##      ##  #",
    "#  ##  o   ##   o  ##  #",
    "#                      #",
    "#      ##########      #",
    "#      #        #      #",
    "######################==",
];

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, LightingPlugin))
        .insert_resource(ClearColor(Color::BLACK))
        .add_systems(Startup, setup)
        .add_systems(Update, carry_torch)
        .run();
}

#[derive(Component)]
struct Torch;

fn setup(mut commands: Commands) {
    // A cell every 4 pixels.
    let grid = LightGrid::new(UVec2::splat(64), 1.0);
    commands.spawn((Camera2d, Hdr, LightFollow::new(grid)));

    let size = Vec2::new(MAP[0].len() as f32, MAP.len() as f32) * TILE;
    // What's drawn is up to the game: here a sprite for the floor, and one
    // for each tile that isn't.
    commands.spawn((
        Sprite::from_color(Color::srgb(0.55, 0.55, 0.6), size),
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
    for (y, row) in MAP.iter().enumerate() {
        for (x, tile) in row.chars().enumerate() {
            let colour = match tile {
                '#' => Color::srgb(0.3, 0.32, 0.4),
                '=' => Color::srgb(0.4, 0.7, 0.9),
                _ => continue,
            };
            commands.spawn((
                Sprite::from_color(colour, Vec2::splat(TILE)),
                Transform::from_translation(middle(x, x, y).extend(0.0)),
            ));
        }
    }

    // What light meets: every wall and window, on one entity.
    let glass = Material::medium(Vec3::new(0.99, 0.996, 1.0));
    let shapes: LightShapes = runs('#', Material::wall())
        .chain(runs('=', glass))
        .collect();
    commands.spawn(shapes);

    for (y, row) in MAP.iter().enumerate() {
        for (x, _) in row.match_indices('o') {
            let lamp = Material::lamp(Vec3::new(14.0, 10.0, 6.0));
            commands.spawn(LightShape(Shape::rect(
                middle(x, x, y),
                Vec2::new(30.0, 12.0),
                lamp,
            )));
        }
    }

    // Steady, so its light doesn't shimmer as it moves.
    let torch = Material::lamp(Vec3::new(4.0, 7.0, 12.0));
    commands.spawn((
        Torch,
        Transform::from_xyz(0.0, -20.0, 0.0),
        LightShape(Shape::disc(Vec2::ZERO, 8.0, torch).steady()),
    ));
}

/// The middle of the tiles from `first` to `last` of row `y`.
fn middle(first: usize, last: usize, y: usize) -> Vec2 {
    let across = (first + last + 1) as f32 / 2.0 - MAP[0].len() as f32 / 2.0;
    let down = y as f32 + 0.5 - MAP.len() as f32 / 2.0;
    Vec2::new(across, -down) * TILE
}

/// A rectangle for each run of `tile`s along a row. One for each tile would
/// look the same: this only leaves fewer to draw.
fn runs(tile: char, material: Material) -> impl Iterator<Item = Shape> {
    MAP.iter().enumerate().flat_map(move |(y, row)| {
        let row = row.as_bytes();
        let is = move |x: usize| row.get(x) == Some(&(tile as u8));
        let starts = (0..row.len()).filter(move |&x| is(x) && (x == 0 || !is(x - 1)));
        starts.map(move |first| {
            let last = (first..).find(|&x| !is(x + 1)).unwrap_or(first);
            let size = Vec2::new((last - first + 1) as f32, 1.0) * TILE;
            Shape::rect(middle(first, last, y), size, material)
        })
    })
}

fn carry_torch(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut torch: Single<&mut Transform, With<Torch>>,
) {
    let (camera, at) = *camera;
    if let Some(cursor) = window.cursor_position()
        && let Ok(position) = camera.viewport_to_world_2d(at, cursor)
    {
        torch.translation = position.extend(0.0);
    }
}
