//! Runs the samples without a window: for the guide's pictures, for its timings,
//! and for the test that checks them.
#![allow(dead_code, reason = "the example and the test each use some of it")]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::asset::LoadState;
use bevy::camera::RenderTarget;
use bevy::diagnostic::{Diagnostic, DiagnosticsStore};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::{PollType, TextureFormat};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_hrc_lighting::prelude::*;
use hrc_lighting::gpu::Headless;
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize};

use crate::common::VIEW;
use crate::features::Feature;

/// The size of the pictures in the guide.
const PICTURE: UVec2 = UVec2::new(1280, 720);

/// An app that draws into an image rather than a window.
pub struct Studio {
    pub app: App,
    target: Handle<Image>,
}

impl Studio {
    /// `None` without a GPU. `log` can watch what the app logs.
    pub fn open(log: bevy::log::LogPlugin) -> Option<Self> {
        Headless::new()?;
        let mut app = App::new();
        app.add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(log)
                .disable::<WinitPlugin>(),
            LightingPlugin,
            RenderDiagnosticsPlugin,
        ))
        .insert_resource(ClearColor(Color::BLACK))
        .add_systems(Update, keep_busy);
        app.finish();
        app.cleanup();
        let size = VIEW.as_uvec2();
        let format = TextureFormat::Rgba8UnormSrgb;
        let target = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::new_target_texture(size.x, size.y, format, None));
        Some(Self { app, target })
    }

    /// Shows `sample` and nothing else, once what it loads is there and its light
    /// has settled.
    pub fn show(&mut self, sample: fn(&mut World)) {
        let world = self.app.world_mut();
        clear(world);
        sample(world);
        world.flush();
        // The samples' own cameras, not those that the plugin gives them.
        let mut cameras = world.query_filtered::<Entity, (With<Camera2d>, Without<ChildOf>)>();
        for camera in cameras.iter(world).collect::<Vec<_>>() {
            let target = RenderTarget::Image(self.target.clone().into());
            world.entity_mut(camera).insert(target);
        }
        self.load();
        // Bounce light adds a bounce a frame.
        self.run(40);
    }

    /// Steps the app, a frame at a time as the GPU finishes each.
    pub fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.app.update();
            let device = self.app.world().resource::<RenderDevice>();
            device
                .poll(PollType::wait_indefinitely())
                .expect("the GPU is there");
        }
    }

    /// Waits for every image that a sprite shows.
    fn load(&mut self) {
        let started = Instant::now();
        loop {
            self.run(1);
            let world = self.app.world_mut();
            let mut sprites = world.query::<(&Sprite, Option<&LitSprite>)>();
            let server = world.resource::<AssetServer>();
            let loading = |image: &Handle<Image>| match server.get_load_state(image) {
                Some(LoadState::Failed(error)) => panic!("{error}"),
                state => matches!(state, Some(LoadState::NotLoaded | LoadState::Loading)),
            };
            let waiting = sprites.iter(world).any(|(sprite, lit)| {
                let maps = lit.map(|l| [&l.normals, &l.material, &l.weather, &l.emissive]);
                loading(&sprite.image) || maps.into_iter().flatten().flatten().any(loading)
            });
            if !waiting {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "images didn't load"
            );
        }
    }

    /// What the camera shows.
    pub fn picture(&mut self) -> RgbImage {
        let taken: Arc<Mutex<Option<Image>>> = Arc::default();
        let to = taken.clone();
        self.app
            .world_mut()
            .spawn(Screenshot::image(self.target.clone()))
            .observe(move |shot: On<ScreenshotCaptured>| {
                *to.lock().unwrap() = Some(shot.image.clone());
            });
        let started = Instant::now();
        loop {
            self.run(1);
            if let Some(image) = taken.lock().unwrap().take() {
                let image = image.try_into_dynamic().expect("a picture");
                return image.into_rgb8();
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "no picture came"
            );
        }
    }

    /// The GPU time of a frame that's lit afresh, in milliseconds: working out the
    /// light, putting it on the screen, and everything else that's drawn, which
    /// has the surface maps in it.
    pub fn time(&mut self) -> [f64; 3] {
        const FRAMES: u32 = 24;
        self.app
            .world_mut()
            .spawn((Busy::default(), LightShape::default()));
        self.run(30);
        let samples = [(); 4].map(|()| {
            let mut store = self.app.world_mut().resource_mut::<DiagnosticsStore>();
            store.iter_mut().for_each(Diagnostic::clear_history);
            self.run(FRAMES);
            let mut times = [0.0; 3];
            for diagnostic in self.app.world().resource::<DiagnosticsStore>().iter() {
                let path = diagnostic.path().as_str();
                let Some(name) = path.strip_suffix("/elapsed_gpu") else {
                    continue;
                };
                let part = if name.contains("hrc light") {
                    0
                } else if name.contains("hrc composite") {
                    1
                } else {
                    2
                };
                // A pass is there once for each camera that has it.
                times[part] += diagnostic.values().sum::<f64>() / f64::from(FRAMES);
            }
            times
        });
        [0, 1, 2].map(|part| median(samples.iter().map(|times| times[part])))
    }
}

/// Takes away all that a sample spawned.
pub fn clear(world: &mut World) {
    let mut roots = world.query_filtered::<Entity, (With<Transform>, Without<ChildOf>)>();
    for entity in roots.iter(world).collect::<Vec<_>>() {
        // Its grids go with a camera that they follow.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
}

/// A speck that moves, so the light is worked out again every frame, as it is in
/// a game where anything does.
#[derive(Component, Default)]
struct Busy(bool);

fn keep_busy(mut specks: Query<(&mut Busy, &mut LightShape)>) {
    for (mut busy, mut speck) in &mut specks {
        busy.0 = !busy.0;
        let x = if busy.0 { 1.0 } else { -1.0 };
        let glow = LightMaterial::glow(Vec3::splat(1e-6));
        speck.0 = Shape::disc(Vec2::new(x, 0.0), 1.0, glow);
    }
}

/// Saves a picture of each feature, with it and without.
pub fn save_pictures(folder: &str, features: &[&Feature]) {
    std::fs::create_dir_all(folder).expect("a folder to save in");
    let mut studio = Studio::open(default()).expect("a GPU");
    for feature in features {
        for (how, sample) in [("with", feature.with), ("without", feature.without)] {
            studio.show(sample);
            let picture = studio.picture();
            save_picture(&picture, &format!("{folder}/{}-{how}.jpg", feature.name));
        }
    }
}

/// Saves `picture` at the guide's size.
pub fn save_picture(picture: &RgbImage, path: &str) {
    let small = resize(picture, PICTURE.x, PICTURE.y, FilterType::CatmullRom);
    let file = std::fs::File::create(path).expect("a picture to save");
    JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 88)
        .encode_image(&small)
        .expect("a picture to save");
    println!("{path}");
}

/// Prints each feature's GPU time, with it and without, taking turns: a laptop's
/// clock speed wanders, and this way it does for both.
pub fn print_times(features: &[&Feature]) {
    const TURNS: usize = 5;
    let mut studio = Studio::open(default()).expect("a GPU");
    println!("{:14}{:>24}{:>24}", "GPU ms", "with", "without");
    println!(
        "{:14}{:>24}{:>24}",
        "", "light screen maps", "light screen maps"
    );
    for feature in features {
        let mut turns = [const { Vec::new() }; 2];
        for _ in 0..TURNS {
            for (turns, sample) in turns.iter_mut().zip([feature.with, feature.without]) {
                studio.show(sample);
                turns.push(studio.time());
            }
        }
        let [with, without] = turns.map(|turns| {
            let parts = [0, 1, 2].map(|part| {
                let time = median(turns.iter().map(|t| t[part]));
                format!("{time:.3}")
            });
            parts.join("  ")
        });
        let world = studio.app.world_mut();
        let mut grids = world.query::<&LightGrid>();
        let grids: Vec<_> = grids.iter(world).map(|g| g.size.to_string()).collect();
        println!(
            "{:14}{with:>24}{without:>24}   {}",
            feature.name,
            grids.join(" ")
        );
    }
}

/// The middle one of `values`, or 0 if there are none.
pub fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}
