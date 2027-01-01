//! The guide's samples: each lighting feature in a scene of its own, with it
//! and without. The guide's pages quote these files, its pictures are taken
//! from them, and `tests/guide.rs` checks that every one does what it says.
//!
//! ```text
//! cargo run -p bevy_hrc_lighting --example guide -- bounce
//! cargo run -p bevy_hrc_lighting --example guide -- bounce --without
//! ```
//!
//! Space switches between the two, and the arrow keys go from feature to
//! feature. To make what the guide shows (see `book/README.md`):
//!
//! ```text
//! --pictures FOLDER [NAMES...]  save a picture of each, with and without
//! --explain FOLDER              save the pictures that explain how it works
//! --times [NAMES...]            print the GPU time of each, with and without
//! --costs [NAMES...]            print the GPU time of one scene, with each setting
//! --movies FOLDER               film a lamp that moves, steady and not (needs ffmpeg)
//! --flicker FILE                save how a moving lamp's light wavers, as a chart
//! --maps FOLDER                 draw the surface maps that the samples load
//! ```

mod common;
mod costs;
mod explain;
mod features;
mod flicker;
mod harness;
mod maps;

use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy_hrc_lighting::prelude::*;
use features::{FEATURES, Feature};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let named = |args: &[String]| -> Vec<&'static Feature> {
        let all = FEATURES.iter();
        all.filter(|f| args.is_empty() || args.iter().any(|name| name == f.name))
            .collect()
    };
    match args.first().map(String::as_str) {
        Some("--pictures") => harness::save_pictures(&args[1], &named(&args[2..])),
        Some("--times") => harness::print_times(&named(&args[1..])),
        Some("--costs") => costs::print(&args[1..]),
        Some("--explain") => explain::save(&args[1]),
        Some("--movies") => flicker::save_movies(&args[1]),
        Some("--flicker") => flicker::save_chart(&args[1]),
        Some("--maps") => maps::save(&args[1]),
        _ => show(&args),
    }
}

/// Which feature is shown, and whether it's on.
#[derive(Resource)]
struct Shown {
    feature: usize,
    with: bool,
}

/// Shows a feature in a window.
fn show(args: &[String]) {
    let feature = args
        .iter()
        .find_map(|name| FEATURES.iter().position(|f| f.name == name))
        .unwrap_or(0);
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    // A world unit a pixel, whatever the display's scale.
                    resolution: WindowResolution::new(1920, 1080).with_scale_factor_override(1.0),
                    ..default()
                }),
                ..default()
            }),
            LightingPlugin,
        ))
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(Shown {
            feature,
            with: !args.iter().any(|arg| arg == "--without"),
        })
        .add_systems(
            Update,
            (
                switch,
                respawn.run_if(resource_changed::<Shown>),
                features::steady::carry,
            )
                .chain(),
        )
        .run();
}

fn switch(keys: Res<ButtonInput<KeyCode>>, mut shown: ResMut<Shown>) {
    let count = FEATURES.len();
    if keys.just_pressed(KeyCode::Space) {
        shown.with = !shown.with;
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        shown.feature = (shown.feature + 1) % count;
    } else if keys.just_pressed(KeyCode::ArrowLeft) {
        shown.feature = (shown.feature + count - 1) % count;
    }
}

fn respawn(world: &mut World) {
    let &Shown { feature, with } = world.resource::<Shown>();
    let feature = &FEATURES[feature];
    harness::clear(world);
    let how = if with {
        (feature.with)(world);
        "with"
    } else {
        (feature.without)(world);
        "without"
    };
    let mut windows = world.query::<&mut Window>();
    for mut window in windows.iter_mut(world) {
        window.title = format!(
            "{} ({how}): Space switches it, ← → for others",
            feature.name
        );
    }
}
