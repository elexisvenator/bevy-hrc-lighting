//! A tilemap whose walls block light and whose windows tint it, on a single
//! entity, and a torch that follows the mouse.
//!
//! ```text
//! cargo run -p bevy_hrc_lighting --example tilemap
//! ```

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_hrc_lighting::prelude::*;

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
    commands.spawn((Camera2d, LightFollow::default()));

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

    // ANCHOR: shapes
    // What light meets: every wall and window, on one entity.
    let glass = LightMaterial::medium(Vec3::new(0.99, 0.996, 1.0));
    let shapes: LightShapes = runs('#', LightMaterial::wall())
        .chain(runs('=', glass))
        .collect();
    commands.spawn(shapes);
    // ANCHOR_END: shapes

    for (y, row) in MAP.iter().enumerate() {
        for (x, _) in row.match_indices('o') {
            let lamp = LightMaterial::lamp(Vec3::new(14.0, 10.0, 6.0));
            commands.spawn(LightShape(Shape::rect(
                middle(x, x, y),
                Vec2::new(30.0, 12.0),
                lamp,
            )));
        }
    }

    // Steady, so its light doesn't shimmer as it moves.
    let torch = LightMaterial::lamp(Vec3::new(4.0, 7.0, 12.0));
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

// ANCHOR: runs
/// A rectangle for each run of `tile`s along a row. One for each tile would
/// look the same: this only leaves fewer to draw.
fn runs(tile: char, material: LightMaterial) -> impl Iterator<Item = Shape> {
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
// ANCHOR_END: runs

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
