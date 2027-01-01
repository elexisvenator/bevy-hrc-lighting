//! What each feature costs: one scene that has them all in it, seen by cameras
//! that differ only in what's turned on.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

use crate::common::{COLD, WARM, lamp, room, wall};
use crate::features::low_shadows::furniture;
use crate::features::normal_maps::load_map;
use crate::features::run;
use crate::harness::{Studio, median};

/// What a camera has on.
#[derive(Clone)]
struct Camera {
    name: &'static str,
    pixels_per_cell: f32,
    /// World units to a pixel.
    scale: f32,
    lighting: GridLighting,
    surfaces: LightSurfaces,
    shading: Option<Shading>,
}

/// The cameras, each with no more on than its feature needs.
fn cameras() -> Vec<Camera> {
    let layers = |layer| Some(RenderLayers::layer(layer));
    let plain = Camera {
        name: "light alone",
        pixels_per_cell: 4.0,
        scale: 1.0,
        lighting: default(),
        surfaces: default(),
        shading: None,
    };
    let lit = |name, lighting| Camera {
        name,
        lighting,
        ..plain.clone()
    };
    let mean = GridLighting {
        direction: LightDirection::Mean,
        ..default()
    };
    let sun = Some(LightSun::new(
        Dir2::from_xy(-1.0, 1.0).unwrap(),
        Vec3::splat(5.0),
    ));
    let normals = Camera {
        name: "normal maps",
        lighting: mean.clone(),
        surfaces: LightSurfaces {
            normals: layers(1),
            ..default()
        },
        shading: Some(Shading {
            occlusion: 0.0,
            ..default()
        }),
        ..plain.clone()
    };
    let mapped = |name, surfaces| Camera {
        name,
        surfaces: LightSurfaces {
            normals: layers(1),
            ..surfaces
        },
        ..normals.clone()
    };
    let shaded = |name, shading| Camera {
        name,
        shading: Some(shading),
        ..normals.clone()
    };
    let shadows = Shading {
        occlusion: 0.0,
        shadows: 0.9,
        shadow_length: 3.5,
        height: 48.0,
        ..default()
    };
    let everything = Camera {
        name: "everything",
        lighting: GridLighting {
            direction: LightDirection::MeanAndSpread,
            bounce: Some(Bounce::default()),
            aimed: true,
            sun,
            background: Background::SPACE,
            ..default()
        },
        surfaces: LightSurfaces {
            normals: layers(1),
            material: layers(2),
            weather: layers(3),
            emissive: layers(4),
        },
        shading: Some(Shading {
            occlusion: 0.9,
            ..shadows
        }),
        ..plain.clone()
    };
    let bounced = lit(
        "bounce",
        GridLighting {
            bounce: Some(Bounce::default()),
            ..mean.clone()
        },
    );
    let mut cameras = vec![
        plain.clone(),
        lit("direction", mean.clone()),
        lit(
            "and spread",
            GridLighting {
                direction: LightDirection::MeanAndSpread,
                ..default()
            },
        ),
        bounced.clone(),
        lit(
            "sun",
            GridLighting {
                sun,
                background: Background::SPACE,
                ..default()
            },
        ),
        lit(
            "aimed",
            GridLighting {
                aimed: true,
                ..default()
            },
        ),
        lit(
            "range 256",
            GridLighting {
                range: Some(256.0),
                ..default()
            },
        ),
        normals.clone(),
        mapped(
            "+ material",
            LightSurfaces {
                material: layers(2),
                ..default()
            },
        ),
        mapped(
            "+ weather",
            LightSurfaces {
                weather: layers(3),
                ..default()
            },
        ),
        mapped(
            "+ emissive",
            LightSurfaces {
                emissive: layers(4),
                ..default()
            },
        ),
        shaded(
            "+ occlusion",
            Shading {
                occlusion: 0.9,
                height: 48.0,
                ..default()
            },
        ),
        shaded("+ shadows", shadows),
        // What goes together for less than each alone.
        mapped(
            "+ mat, weather",
            LightSurfaces {
                material: layers(2),
                weather: layers(3),
                ..default()
            },
        ),
        mapped(
            "+ three maps",
            LightSurfaces {
                material: layers(2),
                weather: layers(3),
                emissive: layers(4),
                ..default()
            },
        ),
        shaded(
            "+ occl, shad",
            Shading {
                occlusion: 0.9,
                ..shadows
            },
        ),
        Camera {
            name: "normals, bounce",
            lighting: bounced.lighting.clone(),
            ..normals.clone()
        },
        Camera {
            name: "occl, no map",
            surfaces: default(),
            shading: Some(Shading {
                occlusion: 0.9,
                height: 48.0,
                ..default()
            }),
            ..normals.clone()
        },
        Camera {
            name: "shading, no map",
            surfaces: default(),
            ..normals.clone()
        },
        everything.clone(),
    ];
    // Cells are a power of two of world units across, so as the camera zooms out
    // they shrink on the screen until the next size up is nearer. This is just
    // before that, when the most of them are in view.
    for (camera, name) in [
        (&plain, "far light"),
        (&bounced, "far bounce"),
        (&everything, "far all"),
    ] {
        cameras.push(Camera {
            name,
            scale: 1.41,
            ..camera.clone()
        });
    }
    for (pixels_per_cell, names) in [
        (8.0, ["8 px light", "8 px bounce", "8 px all"]),
        (2.0, ["2 px light", "2 px bounce", "2 px all"]),
        (1.0, ["1 px light", "1 px bounce", "1 px all"]),
    ] {
        for (camera, name) in [&plain, &bounced, &everything].into_iter().zip(names) {
            cameras.push(Camera {
                name,
                pixels_per_cell,
                ..camera.clone()
            });
        }
    }
    cameras
}

/// Prints the GPU time of each, or of those that are `named`, taking turns.
pub fn print(named: &[String]) {
    const TURNS: usize = 5;
    let mut studio = Studio::open(default()).expect("a GPU");
    let mut cameras = cameras();
    if !named.is_empty() {
        cameras.retain(|camera| named.iter().any(|name| name == camera.name));
    }
    let mut times = vec![Vec::new(); cameras.len()];
    let mut sizes = vec![UVec2::ZERO; cameras.len()];
    for _ in 0..TURNS {
        for (i, camera) in cameras.iter().enumerate() {
            studio.app.insert_resource(Shown(camera.clone()));
            studio.show(|world| run(world, scene));
            times[i].push(studio.time());
            let mut grids = studio.app.world_mut().query::<&LightGrid>();
            sizes[i] = grids
                .iter(studio.app.world())
                .next()
                .map_or(UVec2::ZERO, |g| g.size);
        }
    }
    println!(
        "{:16}{:>8}{:>8}{:>8}{:>8}   grid",
        "GPU ms", "light", "screen", "rest", "all"
    );
    for ((camera, times), size) in cameras.iter().zip(times).zip(sizes) {
        let [light, screen, rest] = [0, 1, 2].map(|part| median(times.iter().map(|t| t[part])));
        let all = light + screen + rest;
        println!(
            "{:16}{light:8.2}{screen:8.2}{rest:8.2}{all:8.2}   {size}",
            camera.name
        );
    }
}

#[derive(Resource)]
struct Shown(Camera);

/// A room with some of everything in it.
fn scene(
    mut commands: Commands,
    shown: Res<Shown>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let camera = shown.0.clone();
    commands.spawn((
        Camera2d,
        LightFollow {
            pixels_per_cell: camera.pixels_per_cell,
            ..LightFollow::new(camera.lighting)
        },
        camera.surfaces,
        RadianceCascades2d {
            shading: camera.shading,
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            scale: camera.scale,
            ..OrthographicProjection::default_2d()
        }),
    ));
    room(&mut commands, &mut images);
    let normals = |name| Some(load_map(&assets, name));
    commands.spawn((
        Transform::from_xyz(-480.0, 260.0, 0.1),
        Sprite::from_image(assets.load("guide/tiles.png")),
        LitSprite {
            normals: normals("guide/tiles_normals.png"),
            material: normals("guide/tiles_material.png"),
            weather: normals("guide/tiles_weather.png"),
            ..default()
        },
    ));
    commands.spawn((
        Transform::from_xyz(380.0, -330.0, 0.2),
        Sprite::from_image(assets.load("guide/domes.png")),
        LitSprite {
            normals: normals("guide/domes_normals.png"),
            material: normals("guide/domes_material.png"),
            ..default()
        },
    ));
    commands.spawn((
        Transform::from_xyz(420.0, 360.0, 0.2).with_scale(Vec3::splat(1.5)),
        Sprite::from_image(assets.load("guide/console.png")),
        LitSprite {
            normals: normals("guide/console_normals.png"),
            emissive: Some(assets.load("guide/console_emissive.png")),
            ..default()
        },
    ));
    for i in 0..10 {
        let at = Vec2::new(i as f32 * 90.0 - 860.0, -380.0 + 130.0 * (i % 3) as f32);
        furniture(&mut commands, at, Vec2::splat(64.0), 0.4 + 0.06 * i as f32);
    }
    wall(&mut commands, Vec2::new(0.0, 250.0), Vec2::new(40.0, 400.0));
    wall(
        &mut commands,
        Vec2::new(500.0, 60.0),
        Vec2::new(500.0, 40.0),
    );
    for (x, y, light) in [
        (-760.0, 420.0, WARM),
        (-120.0, 380.0, COLD),
        (120.0, 120.0, WARM),
        (800.0, 440.0, COLD),
        (820.0, -60.0, WARM),
        (-700.0, -60.0, COLD),
    ] {
        lamp(&mut commands, Vec2::new(x, y), 20.0, light * 0.5);
    }
    let torch = Shape::disc(Vec2::ZERO, 12.0, LightMaterial::lamp(WARM * 1.5));
    commands.spawn((
        Transform::from_xyz(-80.0, -440.0, 0.0).with_rotation(Quat::from_rotation_z(1.2)),
        LightShape(torch.aimed(Aim::default())),
    ));
}
