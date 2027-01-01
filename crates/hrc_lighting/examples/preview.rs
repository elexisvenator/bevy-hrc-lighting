//! Renders the test scenes and saves PNGs: for each scene its materials, the
//! brute-force reference, CPU HRC, GPU HRC (when there's a GPU), and where
//! HRC differs from the reference (orange brighter, blue darker, ×8), plus a
//! contact sheet of all of them. Prints timings, each CPU HRC variant's
//! error against the reference, and how far the GPU is from the CPU.
//!
//! ```text
//! cargo run -p hrc_lighting --example preview -- [OUT_DIR] [RAYS] [SIZE]
//! ```
//!
//! `OUT_DIR` defaults to `target/lighting-previews`, `RAYS` to 2048 and
//! `SIZE` to 128.

mod scenes;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use hrc_lighting::gpu::textures::{SceneTextures, fluence_from_rgba, output_texture};
use hrc_lighting::gpu::wgpu::PollType;
use hrc_lighting::gpu::{Headless, HrcEngine};
use hrc_lighting::reference::{brute, hrc};
use hrc_lighting::{EdgeRing, Fluence, Scene, debug};

const ZOOM: u32 = 3;
const DIFFERENCE_GAIN: f32 = 8.0;
/// GPU runs to average the time over, after one to warm up.
const GPU_RUNS: u32 = 20;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "target/lighting-previews".into()),
    );
    let rays: u32 = args
        .next()
        .map_or(2048, |r| r.parse().expect("RAYS must be a number"));
    let size: u32 = args
        .next()
        .map_or(128, |s| s.parse().expect("SIZE must be a number"));

    let variants = [
        (
            "paper",
            hrc::GridSettings {
                blur: true,
                near_field: false,
                ..hrc::GridSettings::default()
            },
        ),
        (
            "no blur",
            hrc::GridSettings {
                blur: false,
                near_field: true,
                ..hrc::GridSettings::default()
            },
        ),
        ("default", hrc::GridSettings::default()),
    ];
    let gpu = Headless::new();
    match &gpu {
        Some(g) => println!("GPU: {}", g.name),
        None => println!("no GPU adapter: showing CPU HRC only"),
    }

    let mut rows = Vec::new();
    for example in scenes::all(size) {
        let (scene, ring, exposure) = (&example.scene, &example.ring, example.exposure);
        let start = Instant::now();
        let reference = brute::fluence(scene, ring, rays);
        let brute_time = start.elapsed();
        let start = Instant::now();
        let lit = hrc::fluence(scene, ring);
        let hrc_time = start.elapsed();
        let errors: Vec<String> = variants
            .iter()
            .map(|(name, settings)| {
                let f = hrc::fluence_with(scene, ring, *settings);
                format!(
                    "{name} {:.4}",
                    debug::display_rmse(&reference, &f, exposure)
                )
            })
            .collect();
        println!(
            "{:<9} {size}²: brute {rays} rays {brute_time:.2?}, CPU HRC {hrc_time:.2?}; RMSE {}",
            example.name,
            errors.join(", ")
        );

        let mut panels = vec![
            debug::scene_image(scene),
            debug::lit_image(scene, &reference, exposure),
            debug::lit_image(scene, &lit, exposure),
        ];
        let shown = match &gpu {
            Some(gpu) => {
                let (on_gpu, time) = run_gpu(gpu, scene, ring);
                println!(
                    "          GPU HRC {time:.2?} per frame (wall clock, submit to finish); \
                     largest difference from CPU {:.1e} of the value",
                    largest_difference(&lit, &on_gpu)
                );
                panels.push(debug::lit_image(scene, &on_gpu, exposure));
                on_gpu
            }
            None => lit,
        };
        panels.push(debug::difference_image(
            &reference,
            &shown,
            exposure,
            DIFFERENCE_GAIN,
        ));
        let panels: Vec<_> = panels
            .iter()
            .map(|p| debug::enlarge(p, ZOOM * 128 / size))
            .collect();
        let row = debug::row(&panels, 4);
        debug::save(&row, out.join(format!("{}.png", example.name))).expect("could not save PNG");
        rows.push(row);
    }
    let sheet = out.join("preview.png");
    debug::save(&debug::column(&rows, 4), &sheet).expect("could not save PNG");
    println!("saved {}", sheet.display());
}

/// The GPU's fluence, and its average time per frame.
fn run_gpu(gpu: &Headless, scene: &Scene, ring: &EdgeRing) -> (Fluence, Duration) {
    let size = scene.size();
    let engine = HrcEngine::new(&gpu.device, size, hrc::GridSettings::default(), gpu.storage);
    engine.set_edge(&gpu.queue, ring);
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, scene, gpu.storage.scene_format());
    let output = output_texture(&gpu.device, size, gpu.storage);
    let view = output.create_view(&Default::default());
    let frame = || {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        gpu.device
            .poll(PollType::wait_indefinitely())
            .expect("waiting for the GPU");
    };
    frame();
    let start = Instant::now();
    for _ in 0..GPU_RUNS {
        frame();
    }
    let time = start.elapsed() / GPU_RUNS;
    (fluence_from_rgba(size, &gpu.read_texture(&output)), time)
}

fn largest_difference(a: &Fluence, b: &Fluence) -> f32 {
    a.values()
        .iter()
        .zip(b.values())
        .map(|(x, y)| ((*x - *y).abs() / (1.0 + x.abs().max(y.abs()))).max_element())
        .fold(0.0, f32::max)
}
