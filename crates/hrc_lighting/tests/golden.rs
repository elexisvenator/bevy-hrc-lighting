//! Golden images: the GPU engine's output for the test scenes, as displayed,
//! against PNGs saved from the f32 engine in `tests/golden/`. They guard
//! optimisations that can't match the CPU to float rounding (f16 storage)
//! against visible change.
//!
//! On failure, `target/golden-diff/<scene>.png` shows the golden image, the
//! new one and their difference (×16). To accept a change on purpose, rerun
//! with `LIGHTING_BLESS=1`. Skips when there is no GPU.

#[path = "../examples/scenes/mod.rs"]
mod scenes;

use std::path::{Path, PathBuf};

use glam::{UVec2, Vec3};
use hrc_lighting::debug;
use hrc_lighting::gpu::textures::{SceneTextures, fluence_from_rgba, output_texture};
use hrc_lighting::gpu::{Headless, HrcEngine, Storage};
use hrc_lighting::reference::hrc::GridSettings;
use hrc_lighting::reference::{self, hrc};
use hrc_lighting::{Fluence, Sun};
use image::{Rgb, RgbImage};

const SIZE: u32 = 128;
/// Largest change allowed in any channel of any pixel, in 8-bit levels.
const MAX_LEVELS: u8 = 3;
/// Largest RMSE allowed over the image, in 8-bit levels.
const RMSE_LEVELS: f32 = 0.5;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn diff_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden-diff")
}

#[test]
fn gpu_output_matches_golden_images() {
    let Some(gpu) = Headless::new() else {
        eprintln!("skipping: no GPU adapter");
        return;
    };
    let bless = std::env::var_os("LIGHTING_BLESS").is_some();
    let mut failures = Vec::new();
    for example in scenes::all(SIZE) {
        let engine = HrcEngine::new(
            &gpu.device,
            UVec2::splat(SIZE),
            GridSettings::default(),
            gpu.storage,
        );
        engine.set_edge(&gpu.queue, &example.ring);
        let textures = SceneTextures::new(
            &gpu.device,
            &gpu.queue,
            &example.scene,
            gpu.storage.scene_format(),
        );
        let output = output_texture(&gpu.device, UVec2::splat(SIZE), gpu.storage);
        let view = output.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let fluence = fluence_from_rgba(UVec2::splat(SIZE), &gpu.read_texture(&output));
        let image = debug::fluence_image(&fluence, example.exposure);

        let path = golden_dir().join(format!("{}.png", example.name));
        if bless || !path.exists() {
            debug::save(&image, &path).expect("could not save golden image");
            println!("{}: saved {}", example.name, path.display());
            continue;
        }
        let golden = image::open(&path)
            .expect("could not read golden image")
            .to_rgb8();
        let (max, rmse) = compare(&golden, &image);
        println!(
            "{}: largest change {max} levels, RMSE {rmse:.3} levels",
            example.name
        );
        if max > MAX_LEVELS || rmse > RMSE_LEVELS {
            let diff = diff_dir().join(format!("{}.png", example.name));
            let sheet = debug::row(&[golden, image.clone(), difference(&image, &path)], 4);
            debug::save(&debug::enlarge(&sheet, 3), &diff).expect("could not save diff");
            failures.push(format!(
                "{}: largest change {max} levels, RMSE {rmse:.3}; see {}",
                example.name,
                diff.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Largest per-channel change and RMSE, in 8-bit levels.
fn compare(a: &RgbImage, b: &RgbImage) -> (u8, f32) {
    assert_eq!(a.dimensions(), b.dimensions());
    let mut max = 0;
    let mut sum = 0.0;
    for (p, q) in a.pixels().zip(b.pixels()) {
        for i in 0..3 {
            let d = p[i].abs_diff(q[i]);
            max = max.max(d);
            sum += (d as f32).powi(2);
        }
    }
    let n = (a.width() * a.height() * 3) as f32;
    (max, (sum / n).sqrt())
}

/// Each channel's change from the golden image at `path`, ×16, grey where
/// unchanged.
fn difference(new: &RgbImage, path: &Path) -> RgbImage {
    let golden = image::open(path).unwrap().to_rgb8();
    RgbImage::from_fn(new.width(), new.height(), |x, y| {
        let (p, q) = (golden.get_pixel(x, y), new.get_pixel(x, y));
        Rgb(std::array::from_fn(|i| {
            (128 + 16 * (q[i] as i32 - p[i] as i32)).clamp(0, 255) as u8
        }))
    })
}

/// Grid size for the stress scene: nine levels.
const STRESS_SIZE: u32 = 512;

/// The stress scene's setups: every feature at once, then with the sun pass
/// and a light range (open space, fading), then without the blur or the
/// near field.
fn stress_setups() -> Vec<(&'static str, GridSettings, Option<Sun>)> {
    let sun = Sun {
        angle: scenes::STRESS_SUN,
        // The edge ring's sun disc: 60 across 0.08 radians.
        light: Vec3::new(1.0, 0.95, 0.85) * 60.0 * 0.08,
        bounce: 0.05,
    };
    vec![
        ("stress", GridSettings::default(), None),
        (
            "stress-sun-range",
            GridSettings {
                range: Some(STRESS_SIZE / 4),
                ..GridSettings::default()
            },
            Some(sun),
        ),
        (
            "stress-raw",
            GridSettings {
                blur: false,
                near_field: false,
                ..GridSettings::default()
            },
            None,
        ),
    ]
}

/// The stress scene at 512² against the CPU reference, which is the
/// baseline: its images are golden images in `tests/golden/`, guarding the
/// reference itself; the GPU with f32 storage must match it to float
/// rounding; with f16 storage, within a few percent per cell and the golden
/// thresholds as displayed. Every run writes a sheet per setup to
/// `target/stress/`: the scene, the CPU's light, the GPU's with f32 and f16
/// storage, and f16's difference from the CPU ×16.
#[test]
fn stress_scene_matches_cpu_baseline() {
    let Some(gpu) = Headless::new() else {
        eprintln!("skipping: no GPU adapter");
        return;
    };
    let bless = std::env::var_os("LIGHTING_BLESS").is_some();
    let example = scenes::stress(STRESS_SIZE);
    let scene = &example.scene;
    let mut failures = Vec::new();
    for (name, settings, sun) in stress_setups() {
        let ring = scenes::stress_sky(sun.is_none());
        let started = std::time::Instant::now();
        let cpu = match &sun {
            Some(s) => reference::sun::fluence(scene, &ring, settings, s),
            None => hrc::fluence_with(scene, &ring, settings),
        };
        let cpu_time = started.elapsed();
        let cpu_image = debug::fluence_image(&cpu, example.exposure);

        let path = golden_dir().join(format!("{name}-cpu.png"));
        if bless || !path.exists() {
            debug::save(&cpu_image, &path).expect("could not save golden image");
            println!("{name}: saved {}", path.display());
        } else {
            let golden = image::open(&path).unwrap().to_rgb8();
            let (max, rmse) = compare(&golden, &cpu_image);
            println!(
                "{name} CPU against its golden image: largest change {max} levels, RMSE {rmse:.3}"
            );
            if max > MAX_LEVELS || rmse > RMSE_LEVELS {
                failures.push(format!(
                    "{name}: the CPU reference changed: {max} levels, RMSE {rmse:.3}"
                ));
            }
        }

        let mut images = vec![debug::scene_image(scene), cpu_image.clone()];
        let mut storages = vec![(Storage::F32, 1e-5)];
        if gpu.storage == Storage::F16 {
            storages.push((Storage::F16, 3e-2));
        }
        for (storage, tolerance) in storages {
            let g = run_engine(&gpu, scene, &ring, settings, sun, storage);
            let (error, at) = worst_error(&cpu, &g);
            let image = debug::fluence_image(&g, example.exposure);
            let (max, rmse) = compare(&cpu_image, &image);
            let display = debug::display_rmse(&cpu, &g, 1.0);
            println!(
                "{name} GPU {storage:?}: worst error {error:.2e} at {at}; displayed: largest change {max} levels, RMSE {rmse:.3} levels, display RMSE {display:.2e} (CPU took {cpu_time:.1?})"
            );
            // Light is never negative; rounding that makes it so (say, a
            // wall letting through −1e-7) slips under the tolerance.
            let least = g
                .values()
                .iter()
                .map(|v| v.min_element())
                .fold(0.0, f32::min);
            if least < 0.0 {
                failures.push(format!("{name} GPU {storage:?}: negative light {least}"));
            }
            if error > tolerance || max > MAX_LEVELS || rmse > RMSE_LEVELS {
                failures.push(format!(
                    "{name} GPU {storage:?}: worst error {error:.2e} at {at}, {max} levels, RMSE {rmse:.3}"
                ));
            }
            if storage == Storage::F16 {
                images.push(image);
                images.push(difference_from(&cpu_image, images.last().unwrap()));
            } else {
                images.push(image);
            }
        }
        let sheet = debug::row(&images, 4);
        let out = diff_dir().join(format!("../stress/{name}.png"));
        debug::save(&sheet, &out).expect("could not save sheet");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn run_engine(
    gpu: &Headless,
    scene: &hrc_lighting::Scene,
    ring: &hrc_lighting::EdgeRing,
    settings: GridSettings,
    sun: Option<Sun>,
    storage: Storage,
) -> Fluence {
    let size = scene.size();
    let mut engine = HrcEngine::new(&gpu.device, size, settings, storage);
    engine.set_edge(&gpu.queue, ring);
    engine.set_sun(&gpu.queue, sun);
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, scene, storage.scene_format());
    let output = output_texture(&gpu.device, size, storage);
    let view = output.create_view(&Default::default());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    engine.encode(&mut encoder, &textures.inputs(), &view);
    gpu.queue.submit([encoder.finish()]);
    fluence_from_rgba(size, &gpu.read_texture(&output))
}

/// The largest error relative to the values' size, and where.
fn worst_error(cpu: &Fluence, gpu: &Fluence) -> (f32, String) {
    let mut worst = (0.0_f32, String::new());
    for (i, (c, g)) in cpu.values().iter().zip(gpu.values()).enumerate() {
        for k in 0..3 {
            let error = (c[k] - g[k]).abs() / (1.0 + c[k].abs().max(g[k].abs()));
            if error > worst.0 || error.is_nan() {
                let size = cpu.size().x as usize;
                worst = (
                    if error.is_nan() { f32::INFINITY } else { error },
                    format!(
                        "cell ({}, {}) (CPU {}, GPU {})",
                        i % size,
                        i / size,
                        c[k],
                        g[k]
                    ),
                );
            }
        }
    }
    worst
}

/// Each channel's change from `reference`, ×16, grey where unchanged.
fn difference_from(reference: &RgbImage, new: &RgbImage) -> RgbImage {
    RgbImage::from_fn(new.width(), new.height(), |x, y| {
        let (p, q) = (reference.get_pixel(x, y), new.get_pixel(x, y));
        Rgb(std::array::from_fn(|i| {
            (128 + 16 * (q[i] as i32 - p[i] as i32)).clamp(0, 255) as u8
        }))
    })
}
