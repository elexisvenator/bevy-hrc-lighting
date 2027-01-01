//! Pictures for the pages that explain: the parts that light is made of, and what
//! the size of the grid's cells does to it.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::Quadrant;
use bevy_hrc_lighting::prelude::*;
use image::imageops::crop_imm;

use crate::common::{COLD, WARM, floor, lamp, room, wall};
use crate::features::normal_maps::load_map;
use crate::features::{low_shadows, run, sunlight};
use crate::harness::{Studio, save_picture};

/// How a picture is lit and shown.
#[derive(Resource, Clone, Default)]
struct Look {
    follow: LightFollow,
    view: LightView,
}

/// Saves them all in `folder`.
pub fn save(folder: &str) {
    let mut studio = Studio::open(default()).expect("a GPU");
    let mut take = |name: String, look: Look| {
        studio.app.insert_resource(look);
        studio.show(|world| run(world, scene));
        save_picture(&studio.picture(), &format!("{folder}/{name}.jpg"));
    };
    let plain = Look::default();
    take("all-quadrants".into(), plain.clone());
    for (name, quadrant) in [
        ("right", Quadrant::ALL[0]),
        ("down", Quadrant::ALL[1]),
        ("left", Quadrant::ALL[2]),
        ("up", Quadrant::ALL[3]),
    ] {
        let mut look = plain.clone();
        look.follow.lighting.only_quadrant = Some(quadrant);
        take(format!("quadrant-{name}"), look);
    }
    for cells in [8, 32, 128] {
        let mut look = plain.clone();
        look.follow.lighting.range = Some(cells as f32 * 4.0);
        take(format!("reach-{cells}"), look);
    }
    for (name, view) in [
        ("light", LightView::Light),
        ("emission", LightView::Emission),
        ("absorption", LightView::Absorption),
    ] {
        let mut look = plain.clone();
        look.view = view;
        take(format!("view-{name}"), look);
    }
    for pixels in [16, 8, 4, 2] {
        let mut look = plain.clone();
        look.follow.pixels_per_cell = pixels as f32;
        take(format!("cells-{pixels}"), look);
    }
    save_sunbeams(&mut studio, folder);
    studio.show(|world| run(world, low_shadows::with_occlusion));
    save_picture(&studio.picture(), &format!("{folder}/low_shadows-both.jpg"));
    for (name, cold) in [
        ("one", Vec2::new(290.0, 440.0)),
        ("two", Vec2::new(620.0, -130.0)),
    ] {
        studio.app.insert_resource(ColdLamp(cold));
        studio.show(|world| run(world, highlights));
        let near = crop_imm(&studio.picture(), 240, 30, 1440, 810).to_image();
        save_picture(&near, &format!("{folder}/highlights-{name}.jpg"));
    }
}

/// Where the cold lamp is in [`highlights`].
#[derive(Resource)]
struct ColdLamp(Vec2);

/// A polished steel dome, with a warm lamp above it and a cold one: in the same
/// quarter of its view they share a highlight.
fn highlights(
    mut commands: Commands,
    cold: Res<ColdLamp>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.spawn((
        Camera2d,
        LightFollow::new(GridLighting {
            direction: LightDirection::Mean,
            ..default()
        }),
        LightSurfaces {
            normals: Some(RenderLayers::layer(1)),
            material: Some(RenderLayers::layer(2)),
            ..default()
        },
        RadianceCascades2d {
            shading: Some(Shading {
                occlusion: 0.0,
                ..default()
            }),
            ..default()
        },
    ));
    floor(&mut commands, &mut images);
    commands.spawn((
        // The third dome of four.
        Sprite {
            rect: Some(Rect::new(512.0, 0.0, 768.0, 256.0)),
            ..Sprite::from_image(assets.load("guide/domes.png"))
        },
        LitSprite {
            normals: Some(load_map(&assets, "guide/domes_normals.png")),
            material: Some(load_map(&assets, "guide/domes_material.png")),
            ..default()
        },
        Transform::from_xyz(0.0, -60.0, 1.0).with_scale(Vec3::splat(1.7)),
    ));
    lamp(
        &mut commands,
        Vec2::new(-290.0, 440.0),
        24.0,
        Vec3::new(50.0, 22.0, 6.0),
    );
    lamp(&mut commands, cold.0, 24.0, Vec3::new(6.0, 20.0, 55.0));
}

/// Saves the edges of some sunbeams, close up, by how big the grid's cells are.
fn save_sunbeams(studio: &mut Studio, folder: &str) {
    for pixels in [16, 8, 4, 2] {
        studio.show(|world| run(world, sunlight::with));
        let world = studio.app.world_mut();
        for mut follow in world.query::<&mut LightFollow>().iter_mut(world) {
            follow.pixels_per_cell = pixels as f32;
        }
        studio.run(40);
        let near = crop_imm(&studio.picture(), 300, 170, 480, 270).to_image();
        save_picture(&near, &format!("{folder}/sunbeams-{pixels}.jpg"));
    }
}

/// A room with two lamps, pillars, and some bars that are thin enough to need
/// small cells.
fn scene(mut commands: Commands, look: Res<Look>, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        look.follow.clone(),
        RadianceCascades2d {
            view: look.view,
            ..default()
        },
    ));
    room(&mut commands, &mut images);
    lamp(&mut commands, Vec2::new(-520.0, 180.0), 28.0, WARM * 1.2);
    lamp(&mut commands, Vec2::new(620.0, -260.0), 22.0, COLD);
    wall(
        &mut commands,
        Vec2::new(-180.0, 40.0),
        Vec2::new(70.0, 220.0),
    );
    wall(&mut commands, Vec2::new(250.0, 230.0), Vec2::splat(90.0));
    for i in 0..7 {
        let at = Vec2::new(-640.0 + 50.0 * i as f32, -140.0);
        wall(&mut commands, at, Vec2::new(12.0, 12.0));
    }
}
