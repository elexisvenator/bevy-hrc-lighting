//! GPU timings per grid size, with GPU timestamps around every dispatch,
//! printed next to the paper's. Run in release:
//!
//! ```text
//! cargo run --release -p hrc_lighting --example bench -- [--scene NAME] [--range CELLS] [--sun DEGREES] [--directional [--spread]] [--aimed] [--bounce] [SIZES...]
//! cargo run --release -p hrc_lighting --example bench -- --screens [--rounds N] [--scene NAME] [--range CELLS]
//! ```
//!
//! `SIZES` are `N` for an `N × N` grid or `WxH` for an oblong one, and
//! default to 256 512 1024 2048. Sizes whose buffers don't fit the device
//! are skipped. Without timestamp support it falls back to wall clock time
//! for whole frames. `--range` limits how far light travels (see
//! `GridSettings::range`), which stops the cascade early. `--sun` adds direct
//! sunlight from that angle, and its pass. `--scene` picks a test scene
//! (`examples/scenes`) other than the occluder, such as `stress`; oblong
//! grids crop it from the square one. `--directional` keeps each
//! quadrant's light apart and writes the direction texture
//! (`LightDirection::Mean`), and `--spread` how far it spreads too
//! (`LightDirection::MeanAndSpread`). `--aimed` keeps light that shines one way
//! (`GridSettings::aimed`): the scene `torches` has some, and with others it
//! times what the setting costs where nothing is aimed.
//! `--bounce` adds the bounce pass (`Bounce`).
//! `--view WxH` lights only that many cells in the middle
//! (`HrcEngine::set_view`), and `--turns` the rest from one quadrant a
//! frame.
//!
//! `--screens` times the grids that cover a 1920 × 1080 screen and a
//! 2400 × 1600 one with a cell every 2 or 4 pixels: the
//! smallest square grid, the smallest oblong one with power-of-two sides,
//! and the smallest with sides that are multiples of 64. Each grid is timed
//! `--rounds` times (2 by default), interleaved, and the fastest kept.
//!
//! `--paint` times drawing a grid's inputs from shapes and a layer
//! (`Painter`) at 512² and 1024², for a few counts of shapes, by wall
//! clock over many draws in one submission.
//!
//! `--snap` measures how much the light changes when a 512² grid moves
//! by 1, 2, 4 … 128 cells over a 256² scene in an empty world: the display
//! RMSE and worst difference between the light before and after, cell for
//! cell in the world. It says how far to snap a grid that follows the
//! camera.
//!
//! `--bands` measures how wide a band round a view bounce light needs lit
//! for the view to look the same, with pictures in the folder `PICTURES`;
//! with `--turns`, what taking turns out of view does instead.
//!
//! `--shimmer` measures how unsteady the light is as a lamp moves through a
//! room by less than a cell a frame, at each cell size, for a big lamp and a
//! torch, as they are and steady; with `--bounce`, with bounce light too.

mod scenes;

use std::collections::BTreeMap;
use std::time::Instant;

use glam::UVec2;
use hrc_lighting::gpu::textures::{SceneTextures, output_texture};
use hrc_lighting::gpu::wgpu::{
    self, BufferDescriptor, BufferUsages, Features, PollType, QuerySetDescriptor, QueryType,
};
use hrc_lighting::gpu::{Dispatch, Headless, HrcEngine, Pass};
use hrc_lighting::reference::hrc::{GridSettings, LightDirection};
use hrc_lighting::scene::SIDE_STEP;
use hrc_lighting::{Lobes, Sun};

/// Frames timed per size, after warming up.
const FRAMES: usize = 30;
const WARM_UP: usize = 3;

/// The paper's totals (RTX 3080 laptop GPU, f16), in ms.
fn paper(size: UVec2) -> Option<f64> {
    if size.x != size.y {
        return None;
    }
    match size.x {
        256 => Some(0.55),
        512 => Some(1.85),
        1024 => Some(7.67),
        2048 => Some(33.9),
        _ => None,
    }
}

/// `N` or `WxH`.
fn parse_size(arg: &str) -> UVec2 {
    let number = |s: &str| s.parse::<u32>().expect("sizes are N or WxH");
    match arg.split_once('x') {
        Some((w, h)) => UVec2::new(number(w), number(h)),
        None => UVec2::splat(number(arg)),
    }
}

fn show(size: UVec2) -> String {
    if size.x == size.y {
        format!("{}²", size.x)
    } else {
        format!("{}×{}", size.x, size.y)
    }
}

/// What to run.
struct Bench {
    gpu: Headless,
    scene: String,
    settings: GridSettings,
    sun: Option<Sun>,
    bounce: Option<hrc_lighting::Bounce>,
    /// Light only this many cells, in the middle.
    view: Option<UVec2>,
    /// And the rest from one quadrant a frame, in turn.
    turns: bool,
    /// GPU timestamps around each dispatch, else wall clock per frame.
    timed: bool,
    /// The device's largest buffer.
    limit: u64,
}

/// One size's timings.
struct Timing {
    /// The whole frame, in ms.
    total: f64,
    /// Each pass's share, in ms.
    by_pass: BTreeMap<String, f64>,
    memory: u64,
    built: f64,
    /// Per dispatch, with timestamps.
    dispatches: Vec<Dispatch>,
    times: Vec<f64>,
}

impl Bench {
    fn fits(&self, size: UVec2) -> bool {
        HrcEngine::largest_buffer(size, self.settings, self.gpu.storage) <= self.limit
    }

    fn run(&self, size: UVec2) -> Timing {
        let gpu = &self.gpu;
        let example = if size.x == size.y {
            scenes::by_name(&self.scene, size.x)
        } else {
            scenes::oblong(&self.scene, size)
        }
        .expect("no scene by that name");
        let started = Instant::now();
        let mut engine = HrcEngine::new(&gpu.device, size, self.settings, gpu.storage);
        let built = started.elapsed().as_secs_f64() * 1e3;
        engine.set_lobes(&gpu.queue, example.scene.lobes());
        engine.set_sun(&gpu.queue, self.sun);
        engine.set_bounce(&gpu.queue, self.bounce);
        let lit = self.view.map(|view| {
            let min = (size.as_ivec2() - view.as_ivec2()) / 2;
            (min, min + view.as_ivec2())
        });
        engine.set_view(&gpu.queue, lit, None);
        let textures = SceneTextures::new(
            &gpu.device,
            &gpu.queue,
            &example.scene,
            gpu.storage.scene_format(),
        );
        let output = output_texture(&gpu.device, size, gpu.storage);
        let view = output.create_view(&Default::default());
        let memory = HrcEngine::memory(size, self.settings, gpu.storage) >> 20;

        if !self.timed {
            let frame = || {
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                engine.encode(&mut encoder, &textures.inputs(), &view);
                gpu.queue.submit([encoder.finish()]);
                gpu.device.poll(PollType::wait_indefinitely()).unwrap();
            };
            (0..WARM_UP).for_each(|_| frame());
            let start = Instant::now();
            (0..FRAMES).for_each(|_| frame());
            let total = start.elapsed().as_secs_f64() * 1e3 / FRAMES as f64;
            return Timing {
                total,
                by_pass: BTreeMap::new(),
                memory,
                built,
                dispatches: Vec::new(),
                times: Vec::new(),
            };
        }

        let dispatches = engine.dispatches();
        let count = dispatches.len() as u32 + 1;
        let queries = gpu.device.create_query_set(&QuerySetDescriptor {
            label: Some("bench"),
            ty: QueryType::Timestamp,
            count,
        });
        let resolved = gpu.device.create_buffer(&BufferDescriptor {
            label: Some("timestamps"),
            size: count as u64 * 8,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let period_ms = gpu.queue.get_timestamp_period() as f64 * 1e-6;
        let mut samples: Vec<Vec<f64>> = vec![Vec::new(); dispatches.len()];
        // Taking turns, frames go round four turns, four more as the grid
        // jumps to and fro, only the view and all the grid, so all are timed
        // at the same clock speed.
        let round = if self.turns { 10 } else { 1 };
        let mut by_kind = vec![Vec::new(); round];
        for frame in 0..WARM_UP * round + FRAMES * round {
            if self.turns {
                let kind = frame % round;
                let lit = lit.filter(|_| kind != 9);
                let rest = match kind {
                    0..4 => Some(glam::IVec2::ZERO),
                    4 | 6 => Some(glam::IVec2::splat(16)),
                    5 | 7 => Some(glam::IVec2::splat(-16)),
                    _ => None,
                };
                engine.set_view(&gpu.queue, lit, rest);
            }
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode_timed(&mut encoder, &textures.inputs(), &view, &queries);
            encoder.resolve_query_set(&queries, 0..count, &resolved, 0);
            gpu.queue.submit([encoder.finish()]);
            let ticks = read_u64s(gpu, &resolved);
            if frame >= WARM_UP * round {
                for (i, pair) in ticks.windows(2).enumerate() {
                    samples[i].push(pair[1].wrapping_sub(pair[0]) as f64 * period_ms);
                }
                let all = ticks[ticks.len() - 1].wrapping_sub(ticks[0]);
                by_kind[frame % round].push(all as f64 * period_ms);
            }
        }
        // By pass, the turns' mean.
        let times: Vec<f64> = if self.turns {
            let kinds: Vec<f64> = by_kind.into_iter().map(median).collect();
            println!(
                "whole {:.2}, only the view {:.2}, turns {:.2?}, with jumps {:.2?} ms",
                kinds[9],
                kinds[8],
                &kinds[..4],
                &kinds[4..8]
            );
            let turn =
                |s: &[f64], t: usize| median(s.iter().skip(t).step_by(10).copied().collect());
            let mean = |s: Vec<f64>| (0..4).map(|t| turn(&s, t)).sum::<f64>() / 4.0;
            samples.into_iter().map(mean).collect()
        } else {
            samples.into_iter().map(median).collect()
        };
        let mut by_pass: BTreeMap<String, f64> = BTreeMap::new();
        for (d, t) in dispatches.iter().zip(&times) {
            *by_pass.entry(format!("{:?}", d.pass)).or_default() += t;
        }
        Timing {
            total: times.iter().sum(),
            by_pass,
            memory,
            built,
            dispatches,
            times,
        }
    }
}

fn main() {
    let mut settings = GridSettings::default();
    let mut sun = None;
    let mut bounce = None;
    let mut view = None;
    let mut turns = false;
    let mut scene = String::from("occluder");
    let mut sizes: Vec<UVec2> = Vec::new();
    let mut screens = false;
    let mut paint = false;
    let mut snap = false;
    let mut bands = false;
    let mut shimmer = false;
    let mut rounds = 2;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--scene" {
            scene = args.next().expect("--scene takes a scene name");
        } else if arg == "--range" {
            let cells = args.next().expect("--range takes a number of cells");
            settings.range = Some(cells.parse().expect("--range takes a number of cells"));
        } else if arg == "--sun" {
            let degrees: f32 = args
                .next()
                .and_then(|d| d.parse().ok())
                .expect("--sun takes an angle in degrees");
            sun = Some(Sun {
                angle: degrees.to_radians(),
                light: glam::Vec3::splat(20.0),
                bounce: 0.01,
            });
        } else if arg == "--directional" {
            if !settings.directional() {
                settings.direction = LightDirection::Mean;
            }
        } else if arg == "--aimed" {
            settings.aimed = true;
        } else if arg == "--spread" {
            settings.direction = LightDirection::MeanAndSpread;
        } else if arg == "--bounce" {
            bounce = Some(hrc_lighting::Bounce::default());
        } else if arg == "--view" {
            view = Some(parse_size(&args.next().expect("--view takes a size")));
        } else if arg == "--turns" {
            turns = true;
        } else if arg == "--paint" {
            paint = true;
        } else if arg == "--snap" {
            snap = true;
        } else if arg == "--shimmer" {
            shimmer = true;
        } else if arg == "--bands" {
            bands = true;
        } else if arg == "--screens" {
            screens = true;
        } else if arg == "--rounds" {
            rounds = args
                .next()
                .and_then(|r| r.parse().ok())
                .expect("--rounds takes a number");
        } else {
            sizes.push(parse_size(&arg));
        }
    }
    let gpu = Headless::new().expect("no GPU adapter");
    let timed = gpu
        .device
        .features()
        .contains(Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_PASSES);
    println!(
        "GPU: {}; {:?} storage; {}",
        gpu.name,
        gpu.storage,
        if timed {
            "GPU timestamps around each dispatch"
        } else {
            "no timestamps inside passes: wall clock per frame"
        }
    );
    if cfg!(debug_assertions) {
        println!("warning: debug build; run with --release for real numbers");
    }
    let limits = gpu.device.limits();
    let limit = limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size);
    let bench = Bench {
        gpu,
        scene,
        settings,
        sun,
        bounce,
        view,
        turns,
        timed,
        limit,
    };
    if snap {
        snap_shimmer(&bench.gpu, &bench.scene);
    } else if bands {
        let pictures = std::env::var("PICTURES").ok();
        if bench.turns {
            turn_lag(&bench.gpu, bench.settings);
        } else {
            bounce_bands(&bench.gpu, bench.settings, pictures.as_deref());
        }
    } else if shimmer {
        lamp_shimmer(&bench.gpu, bench.settings, bench.bounce);
    } else if paint {
        paint_timings(&bench.gpu, rounds);
    } else if screens {
        screen_grids(&bench, rounds);
    } else {
        let sizes = if sizes.is_empty() {
            [256, 512, 1024, 2048].map(UVec2::splat).to_vec()
        } else {
            sizes
        };
        by_size(&bench, &sizes);
    }
}

/// Each size's total and passes, then the last one's levels and quadrants.
fn by_size(bench: &Bench, sizes: &[UVec2]) {
    let mut last = None;
    for &size in sizes {
        if !bench.fits(size) {
            println!(
                "{:>9}: skipped, needs a {} MiB buffer; the device allows {} MiB",
                show(size),
                HrcEngine::largest_buffer(size, bench.settings, bench.gpu.storage) >> 20,
                bench.limit >> 20
            );
            continue;
        }
        let t = bench.run(size);
        let paper = paper(size).map_or(String::new(), |ms| format!("   paper {ms:.2} ms"));
        if !bench.timed {
            println!(
                "{:>9}: {:8.2} ms (wall clock)   {} MiB{paper}",
                show(size),
                t.total,
                t.memory
            );
            continue;
        }
        let passes: Vec<String> = [
            Pass::Sun,
            Pass::Prepare,
            Pass::Trace,
            Pass::Extend,
            Pass::Merge,
            Pass::Accumulate,
            Pass::Resolve,
        ]
        .iter()
        .filter_map(|p| Some(format!("{p:?} {:.2}", t.by_pass.get(&format!("{p:?}"))?)))
        .collect();
        println!(
            "{:>9}: {:8.2} ms   {} MiB{paper}   built in {:.0} ms\n           {}",
            show(size),
            t.total,
            t.memory,
            t.built,
            passes.join(", ")
        );
        last = Some((size, t));
    }

    // Per level for the last size, all quadrants added together.
    if let Some((size, t)) = last {
        let size = show(size);
        println!("\n{size}, ms per level (four quadrants):");
        let mut by_level: BTreeMap<(String, u32), f64> = BTreeMap::new();
        for (Dispatch { pass, level, .. }, time) in t.dispatches.iter().zip(&t.times) {
            *by_level.entry((format!("{pass:?}"), *level)).or_default() += time;
        }
        for pass in ["Trace", "Extend", "Merge"] {
            let line: Vec<String> = by_level
                .iter()
                .filter(|((p, _), _)| p == pass)
                .map(|((_, n), time)| format!("{n}: {time:.2}"))
                .collect();
            println!("  {pass:<10} {}", line.join("  "));
        }
        // Quadrants 1 and 3 read the scene transposed, so a gap between them
        // and 0 and 2 points at memory access patterns. On an oblong grid
        // they also gather along the other side.
        println!("{size}, ms per quadrant:");
        for pass in [Pass::Trace, Pass::Extend, Pass::Merge, Pass::Accumulate] {
            let mut by_quadrant = [0.0; 4];
            for (d, time) in t.dispatches.iter().zip(&t.times) {
                if let (true, Some(q)) = (d.pass == pass, d.quadrant) {
                    by_quadrant[q.index() as usize] += time;
                }
            }
            let line: Vec<String> = by_quadrant.iter().map(|t| format!("{t:6.2}")).collect();
            println!("  {:<10} {}", format!("{pass:?}"), line.join("  "));
        }
    }
}

/// The screens `--screens` covers: name and pixels.
const SCREENS: [(&str, UVec2); 2] = [
    ("1080p", UVec2::new(1920, 1080)),
    ("2400×1600", UVec2::new(2400, 1600)),
];
/// Pixels per cell.
const CELL_PIXELS: [u32; 2] = [2, 4];

/// The grids that cover `cells`, by kind: the smallest square one and the
/// smallest oblong one with power-of-two sides, then the smallest with any
/// sides a grid can have (multiples of 64 where they're smaller).
fn covering(cells: UVec2) -> Vec<(&'static str, UVec2)> {
    let fit = |c: u32| c.next_power_of_two().min(c.next_multiple_of(SIDE_STEP));
    vec![
        (
            "square",
            UVec2::splat(cells.max_element().next_power_of_two()),
        ),
        (
            "pow2",
            UVec2::new(cells.x.next_power_of_two(), cells.y.next_power_of_two()),
        ),
        ("×64", UVec2::new(fit(cells.x), fit(cells.y))),
    ]
}

/// Times each screen's covering grids and prints them side by side.
fn screen_grids(bench: &Bench, rounds: usize) {
    let mut rows = Vec::new();
    for (screen, pixels) in SCREENS {
        for per in CELL_PIXELS {
            let cells = UVec2::new(pixels.x.div_ceil(per), pixels.y.div_ceil(per));
            for (kind, grid) in covering(cells) {
                rows.push((screen, per, cells, kind, grid));
            }
        }
    }
    let mut grids: Vec<UVec2> = rows.iter().map(|r| r.4).collect();
    grids.sort_by_key(|g| (g.x * g.y, g.x));
    grids.dedup();
    grids.retain(|&g| {
        let fits = bench.fits(g);
        if !fits {
            println!("{}: skipped, a buffer is too big for the device", show(g));
        }
        fits
    });
    // A throwaway run first, so the clocks are up before anything counts.
    if let Some(&first) = grids.first() {
        bench.run(first);
    }
    let mut best: BTreeMap<(u32, u32), Timing> = BTreeMap::new();
    for _ in 0..rounds {
        for &g in &grids {
            let t = bench.run(g);
            let key = (g.x, g.y);
            if best.get(&key).is_none_or(|b| t.total < b.total) {
                best.insert(key, t);
            }
        }
    }
    println!(
        "\n{:<10} {:>7} {:>10}  {:<7} {:>10} {:>9} {:>6} {:>9}",
        "screen", "px/cell", "cells", "grid", "size", "ms", "MiB", "vs square"
    );
    let mut square_ms = None;
    for (screen, per, cells, kind, grid) in rows {
        let Some(t) = best.get(&(grid.x, grid.y)) else {
            continue;
        };
        if kind == "square" {
            square_ms = Some(t.total);
        }
        let versus = match (kind, square_ms) {
            ("square", _) | (_, None) => String::new(),
            (_, Some(s)) => format!("{:+.0}%", (t.total / s - 1.0) * 100.0),
        };
        println!(
            "{:<10} {:>7} {:>10}  {:<7} {:>10} {:>9.2} {:>6} {:>9}",
            screen,
            per,
            format!("{}×{}", cells.x, cells.y),
            kind,
            show(grid),
            t.total,
            t.memory,
            versus
        );
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn read_u64s(gpu: &Headless, buffer: &wgpu::Buffer) -> Vec<u64> {
    gpu.read_buffer(buffer)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| w[0].to_bits() as u64 | (w[1].to_bits() as u64) << 32)
        .collect()
}

/// Times `Painter` drawing `count` shapes (a third each lamps, walls and
/// triangles, scattered over the grid) and, with a 1024² layer
/// over the whole grid, upright and turned.
fn paint_timings(gpu: &Headless, rounds: usize) {
    use glam::{Affine2, Vec2, Vec3};
    use hrc_lighting::LightMaterial;
    use hrc_lighting::gpu::{Background, GpuLayer, Painter};
    use hrc_lighting::shapes::{Placement, Shape, over_rect};

    const DRAWS: u32 = 200;
    let layer_texture = || {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("layer"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: hrc_lighting::gpu::paint::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    };
    let (le, la) = (layer_texture(), layer_texture());
    let (lev, lav) = (
        le.create_view(&Default::default()),
        la.create_view(&Default::default()),
    );
    // A cheap, repeatable scatter.
    let mut seed = 0x9e37_79b9_u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    println!("\ngrid   shapes  layer      ms a draw");
    for size in [512, 1024] {
        let placement = Placement::centred(Vec2::ZERO, UVec2::splat(size), 1.0);
        let half = size as f32 / 2.0;
        let mut painter = Painter::new(&gpu.device, UVec2::splat(size));
        for count in [0, 1000, 5000, 20000] {
            let shapes: Vec<_> = (0..count)
                .map(|i| {
                    let at = Vec2::new(random() * 2.0 - 1.0, random() * 2.0 - 1.0) * half;
                    let shape = match i % 3 {
                        0 => Shape::disc(at, 0.5 + 4.0 * random(), LightMaterial::lamp(Vec3::ONE)),
                        1 => {
                            Shape::line(at, at + Vec2::new(40.0, 10.0), 0.5, LightMaterial::wall())
                                .at_least(1.0)
                        }
                        _ => Shape::triangle(
                            [at, at + Vec2::new(30.0, 0.0), at + Vec2::new(0.0, 20.0)],
                            LightMaterial::EMPTY,
                        )
                        .with_open(-1.0),
                    };
                    shape.in_grid(&placement, &mut Lobes::default())
                })
                .collect();
            for layer in ["none", "upright", "turned"] {
                let turn = if layer == "turned" { 0.4 } else { 0.0 };
                let layers = [GpuLayer {
                    emission: &lev,
                    absorption: &lav,
                    surface: None,
                    size: UVec2::splat(1024),
                    over: Affine2::from_angle(turn)
                        * over_rect(Vec2::splat(-half), Vec2::splat(half)),
                }];
                let layers: &[GpuLayer] = if layer == "none" { &[] } else { &layers };
                let mut best = f64::MAX;
                for _ in 0..rounds.max(1) + 1 {
                    let mut encoder = gpu.device.create_command_encoder(&Default::default());
                    for _ in 0..DRAWS {
                        painter.paint(
                            &gpu.device,
                            &gpu.queue,
                            &mut encoder,
                            &placement,
                            Background::SPACE,
                            layers,
                            &shapes,
                        );
                    }
                    gpu.device.poll(PollType::wait_indefinitely()).unwrap();
                    let start = Instant::now();
                    gpu.queue.submit([encoder.finish()]);
                    gpu.device.poll(PollType::wait_indefinitely()).unwrap();
                    best = best.min(start.elapsed().as_secs_f64() * 1e3 / f64::from(DRAWS));
                }
                println!("{size}²  {count:>7}  {layer:<7}  {best:>9.4}");
            }
        }
    }
}

/// Light from a 512² grid moved by each power of two up to 128 cells over a
/// 256² scene in the middle of an empty world, lit from inside alone, so
/// the scene is always wholly in the grid and only the cascade's probes
/// move against it: against the light before the move, over the cells
/// both see, as displayed (exposure 1, Reinhard, as
/// `debug::display_rmse`).
fn snap_shimmer(gpu: &Headless, name: &str) {
    use glam::{IVec2, Vec3};
    use hrc_lighting::{Fluence, Scene};

    const GRID: u32 = 512;
    let example = scenes::by_name(name, 256).expect("unknown scene");
    let light = |offset: UVec2| -> Fluence {
        let mut crop = Scene::new(GRID);
        for y in 0..GRID as i32 {
            for x in 0..GRID as i32 {
                // The scene sits at 128..384 of a grid that hasn't moved.
                let from = IVec2::new(x, y) + offset.as_ivec2() - 128;
                crop.set(IVec2::new(x, y), example.scene.get(from));
                crop.set_open(IVec2::new(x, y), example.scene.open(from));
            }
        }
        let size = UVec2::splat(GRID);
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &crop, gpu.storage.scene_format());
        let output = output_texture(&gpu.device, size, gpu.storage);
        let view = output.create_view(&Default::default());
        let engine = HrcEngine::new(&gpu.device, size, GridSettings::default(), gpu.storage);
        engine.set_edge(&gpu.queue, &example.ring);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        hrc_lighting::gpu::textures::fluence_from_rgba(size, &gpu.read_texture(&output))
    };
    let shown = |v: Vec3| {
        let v = (v / std::f32::consts::TAU).max(Vec3::ZERO);
        v / (Vec3::ONE + v)
    };
    let before = light(UVec2::ZERO);
    println!("\n{name} (256²) in an empty world, a {GRID}² grid moved over it");
    println!("shift (cells)   along x: RMSE   worst     along y: RMSE   worst");
    for k in (0..=7).map(|i| 1u32 << i) {
        let mut row = format!("{k:>13}");
        for along in [UVec2::new(k, 0), UVec2::new(0, k)] {
            let after = light(along);
            let (mut sum, mut worst, mut n) = (0.0f64, 0.0f32, 0u32);
            for y in 0..GRID - along.y {
                for x in 0..GRID - along.x {
                    let a = shown(before.get(UVec2::new(x, y) + along));
                    let b = shown(after.get(UVec2::new(x, y)));
                    let d = a - b;
                    sum += f64::from(d.length_squared()) / 3.0;
                    worst = worst.max(d.abs().max_element());
                    n += 1;
                }
            }
            let rmse = (sum / f64::from(n)).sqrt();
            row += &format!("   {rmse:>13.2e} {worst:>7.4}");
        }
        println!("{row}");
    }
    println!("(one step of an 8-bit display is {:.4})", 1.0 / 255.0);
}

/// How far past the view bounce light has to be lit (`HrcEngine::set_view`):
/// a building of rooms, and one of halls, lit whole and then only in a view
/// and a band round it, for views in several places. The differences are on
/// open cells of the view as displayed, in steps of 255. With `pictures`,
/// writes the last view's light there, whole and with each band.
fn bounce_bands(gpu: &Headless, settings: GridSettings, pictures: Option<&str>) {
    use glam::{IVec2, Vec2, Vec3};
    use hrc_lighting::EdgeRing;
    use hrc_lighting::gpu::{Background, Outputs, Painter};
    use hrc_lighting::shapes::Placement;

    const SIZE: UVec2 = UVec2::new(1024, 704);
    const VIEW: IVec2 = IVec2::new(480, 272);
    /// Frames for bounce to settle.
    const SETTLE: usize = 12;

    let shown = |v: &[f32]| {
        let v = (Vec3::from_slice(&v[..3]) / std::f32::consts::TAU).max(Vec3::ZERO);
        (v / (Vec3::ONE + v)).powf(1.0 / 2.2) * 255.0
    };
    let settings = GridSettings {
        direction: LightDirection::Mean,
        ..settings
    };
    let placement = Placement::centred(Vec2::ZERO, SIZE, 1.0);
    for (name, room, lamp) in [
        ("rooms of 12 × 10 m", Vec2::new(48.0, 40.0), 3.0),
        ("halls of 50 × 40 m", Vec2::new(200.0, 160.0), 6.0),
    ] {
        let shapes: Vec<_> = building(SIZE, room, lamp)
            .into_iter()
            .map(|s| s.in_grid(&placement, &mut Lobes::default()))
            .collect();
        let mut painter = Painter::new(&gpu.device, SIZE);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        painter.paint(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &placement,
            Background::EMPTY,
            &[],
            &shapes,
        );
        gpu.queue.submit([encoder.finish()]);
        let mut engine = HrcEngine::new(&gpu.device, SIZE, settings, gpu.storage);
        engine.set_edge(&gpu.queue, &EdgeRing::dark());
        let output = output_texture(&gpu.device, SIZE, gpu.storage);
        let view = output.create_view(&Default::default());
        let mut light = |bounce: bool, lit: Option<(IVec2, IVec2)>| {
            engine.set_bounce(&gpu.queue, bounce.then(hrc_lighting::Bounce::default));
            for frame in 0..if bounce { SETTLE } else { 1 } {
                engine.set_view(&gpu.queue, lit, None);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                let outputs = Outputs {
                    light: &view,
                    direction: None,
                    previous: (frame > 0).then_some(IVec2::ZERO),
                };
                engine.encode_to(&mut encoder, &painter.inputs(), &outputs);
                gpu.queue.submit([encoder.finish()]);
            }
            gpu.read_texture(&output)
        };
        let whole = light(true, None);
        let without = light(false, None);
        println!("\n{name}, {} × {} cells in view", VIEW.x, VIEW.y);
        println!("band (cells)   RMSE   over 1 step   over 3 steps   worst, in 255 steps");
        let mut compare = |label: String, band: Option<i32>| {
            let (mut sum, mut n, mut over, mut far, mut worst) = (0.0, 0u32, 0u32, 0u32, 0.0f32);
            for (i, place) in [(-80, -48), (0, 0), (48, 32), (112, 80)].iter().enumerate() {
                let min = (SIZE.as_ivec2() - VIEW) / 2 + IVec2::new(place.0, place.1) / 16 * 16;
                let max = min + VIEW;
                let lit = match band {
                    Some(band) => light(true, Some((min - band, max + band))),
                    None => without.clone(),
                };
                let mut picture = Vec::new();
                for y in min.y..max.y {
                    for x in min.x..max.x {
                        let at = 4 * (y * SIZE.x as i32 + x) as usize;
                        let (a, b) = (shown(&whole[at..at + 4]), shown(&lit[at..at + 4]));
                        picture.extend(b.to_array().map(|v| v as u8));
                        if whole[at + 3] > 0.5 {
                            continue;
                        }
                        let d = (a - b).abs().max_element();
                        sum += f64::from(d * d);
                        n += 1;
                        over += u32::from(d > 1.0);
                        far += u32::from(d > 3.0);
                        worst = worst.max(d);
                    }
                }
                if let (Some(dir), 1) = (pictures, i) {
                    let file = format!("{dir}/{}-{label}.ppm", &name[..5]);
                    let mut bytes = format!("P6 {} {} 255\n", VIEW.x, VIEW.y).into_bytes();
                    bytes.extend(picture);
                    std::fs::write(&file, bytes).expect("can't write the picture");
                }
            }
            let share = |n_over: u32| 100.0 * f64::from(n_over) / f64::from(n);
            println!(
                "{label:>12} {:6.2} {:12.2}% {:13.2}% {worst:12.1}",
                (sum / f64::from(n)).sqrt(),
                share(over),
                share(far)
            );
        };
        compare("no bounce".into(), None);
        for band in [0, 16, 32, 48, 64, 96, 128] {
            compare(format!("{band}"), Some(band));
        }
        compare("whole".into(), Some(1024));
    }
}

/// Rooms of `room` world units filling `size`, round the origin, their walls
/// strongly coloured, with a lamp each but for every third.
fn building(size: UVec2, room: glam::Vec2, lamp: f32) -> Vec<hrc_lighting::shapes::Shape> {
    use glam::{Vec2, Vec3};
    use hrc_lighting::LightMaterial;
    use hrc_lighting::shapes::Shape;

    const WALL: f32 = 4.0;

    let mut shapes = Vec::new();
    let count = (size.as_vec2() / room / 2.0).ceil().as_ivec2();
    for y in -count.y..=count.y {
        for x in -count.x..=count.x {
            let at = Vec2::new(x as f32, y as f32) * room;
            // Walls crossing here, with a gap at the crossing.
            for (along, half) in [(Vec2::X, room.x / 2.0), (Vec2::Y, room.y / 2.0)] {
                for side in [-1.0, 1.0] {
                    let from = at + side * along * 6.0;
                    let to = at + side * along * half;
                    let colour = match (x + 2 * y).rem_euclid(3) {
                        0 => Vec3::new(0.7, 0.3, 0.2),
                        1 => Vec3::splat(0.7),
                        _ => Vec3::new(0.2, 0.5, 0.7),
                    };
                    let wall = Shape::line(from, to, WALL, LightMaterial::wall());
                    shapes.push(wall.with_albedo(colour));
                }
            }
            if (x + y).rem_euclid(3) != 0 {
                let glow = LightMaterial::lamp(Vec3::new(10.0, 9.0, 7.0));
                shapes.push(Shape::disc(at + room * Vec2::new(0.4, 0.6), lamp, glow));
            }
        }
    }
    shapes
}

/// What lighting the grid out of view from one quadrant a frame, in turn
/// (`HrcEngine::set_view`), does to a view: the same buildings as
/// `bounce_bands`, with one more lamp in a dark room just out of view, that
/// stands still, moves at 5 m/s or flashes, or with the grid moving a step
/// of 16 cells every `STEP` frames, as panning at 20 m/s does. Against lighting everything every
/// frame, on open cells of the view as displayed, in steps of 255.
fn turn_lag(gpu: &Headless, settings: GridSettings) {
    use glam::{IVec2, Vec2, Vec3};
    use hrc_lighting::gpu::{Background, Outputs, Painter};
    use hrc_lighting::shapes::{Placement, Shape};
    use hrc_lighting::{EdgeRing, LightMaterial};

    const SIZE: UVec2 = UVec2::new(1024, 704);
    const VIEW: IVec2 = IVec2::new(480, 272);
    const SETTLE: usize = 40;
    const FRAMES: usize = 48;
    /// Frames from one flash's change to the next.
    const FLASH: usize = 24;
    const STEP: usize = 12;

    let settings = GridSettings {
        direction: LightDirection::Mean,
        ..settings
    };
    let min = (SIZE.as_ivec2() - VIEW) / 2;
    println!("\nlight out of view from one quadrant a frame, against all four");
    println!("(change: how unevenly a cell changes from frame to frame, on average)");
    for (name, room, size, at) in [
        ("rooms", Vec2::new(48.0, 40.0), 3.0, Vec2::new(264.0, 60.0)),
        (
            "halls",
            Vec2::new(200.0, 160.0),
            6.0,
            Vec2::new(270.0, -80.0),
        ),
    ] {
        for case in ["still", "moving", "flashing", "panning"] {
            let mut runs = [false, true].map(|turns| {
                let mut painter = Painter::new(&gpu.device, SIZE);
                let mut engine = HrcEngine::new(&gpu.device, SIZE, settings, gpu.storage);
                engine.set_edge(&gpu.queue, &EdgeRing::dark());
                engine.set_bounce(&gpu.queue, Some(hrc_lighting::Bounce::default()));
                let output = output_texture(&gpu.device, SIZE, gpu.storage);
                let view = output.create_view(&Default::default());
                let mut frames = Vec::new();
                let mut last: Option<Placement> = None;
                for frame in 0..SETTLE + FRAMES {
                    let steps = if case == "panning" { frame / STEP } else { 0 };
                    let centre = Vec2::X * 16.0 * steps as f32;
                    let placement = Placement::centred(centre, SIZE, 1.0);
                    let previous = last
                        .replace(placement)
                        .map(|last| last.to_grid(placement.top_left).round().as_ivec2());
                    // To and fro, 20 cells a second at 60 frames.
                    let to_and_fro = ((frame as f32 / 3.0) % 32.0 - 16.0).abs() - 8.0;
                    let (moved, on) = match case {
                        "moving" => (to_and_fro, true),
                        "flashing" => (0.0, (frame / FLASH).is_multiple_of(2)),
                        _ => (0.0, true),
                    };
                    let mut shapes = building(SIZE, room, size);
                    if on {
                        let glow = LightMaterial::lamp(Vec3::new(10.0, 3.0, 2.0));
                        shapes.push(Shape::disc(at + Vec2::Y * moved, size, glow));
                    }
                    let shapes: Vec<_> = shapes
                        .iter()
                        .map(|s| s.in_grid(&placement, &mut Lobes::default()))
                        .collect();
                    let mut encoder = gpu.device.create_command_encoder(&Default::default());
                    painter.paint(
                        &gpu.device,
                        &gpu.queue,
                        &mut encoder,
                        &placement,
                        Background::EMPTY,
                        &[],
                        &shapes,
                    );
                    engine.set_view(
                        &gpu.queue,
                        turns.then_some((min, min + VIEW)),
                        turns.then(|| previous.unwrap_or_default()),
                    );
                    let outputs = Outputs {
                        light: &view,
                        direction: None,
                        previous,
                    };
                    engine.encode_to(&mut encoder, &painter.inputs(), &outputs);
                    gpu.queue.submit([encoder.finish()]);
                    if frame < SETTLE {
                        continue;
                    }
                    let light = gpu.read_texture(&output);
                    let cells = (min.y..min.y + VIEW.y)
                        .flat_map(|y| (min.x..min.x + VIEW.x).map(move |x| (x, y)))
                        .map(|(x, y)| 4 * (y as usize * SIZE.x as usize + x as usize))
                        .filter(|&i| light[i + 3] <= 0.5);
                    let shown = |i: usize| {
                        let v = Vec3::from_slice(&light[i..i + 3]) / std::f32::consts::TAU;
                        (v / (Vec3::ONE + v)).max(Vec3::ZERO).powf(1.0 / 2.2) * 255.0
                    };
                    frames.push(cells.map(shown).collect::<Vec<_>>());
                }
                frames
            });
            let [whole, turns] = &mut runs;
            let mut worst = Vec::new();
            let (mut sum, mut over) = (0.0, 0usize);
            for (a, b) in whole.iter().zip(turns.iter()) {
                let d = a.iter().zip(b).map(|(a, b)| (a - b).abs().max_element());
                let d: Vec<f32> = d.collect();
                worst.push(d.iter().copied().fold(0.0, f32::max));
                sum += d.iter().map(|d| f64::from(d * d)).sum::<f64>();
                over += d.iter().filter(|&&d| d > 1.0).count();
            }
            let n = whole.len() * whole[0].len();
            let uneven = |frames: &[Vec<Vec3>]| {
                let mut sum = 0.0;
                for w in frames.windows(3) {
                    for ((a, b), c) in w[0].iter().zip(&w[1]).zip(&w[2]) {
                        sum += f64::from((*b - (*a + *c) / 2.0).abs().max_element());
                    }
                }
                sum / ((frames.len() - 2) * frames[0].len()) as f64
            };
            println!(
                "{name} {case:>8}: RMSE {:.3}, over 1 step {:.2}%, worst {:.1}; change {:.4}, all four {:.4}",
                (sum / n as f64).sqrt(),
                100.0 * over as f64 / n as f64,
                worst.iter().copied().fold(0.0, f32::max),
                uneven(turns),
                uneven(whole),
            );
            if case == "panning" {
                let first = SETTLE.next_multiple_of(STEP) - SETTLE;
                let jump = &worst[first..first + STEP];
                println!("  worst per frame from a step on: {jump:.1?}");
            }
            if case == "flashing" {
                // A change comes at every multiple of FLASH.
                // The first turns the lamp on, the second off.
                let first = SETTLE.next_multiple_of(FLASH) - SETTLE;
                let off = &worst[first + FLASH..first + FLASH + 14];
                println!("  worst per frame after turning off: {off:.1?}");
                println!(
                    "  worst per frame after a change: {:.1?}",
                    &worst[first..first + 14]
                );
            }
        }
    }
}

/// How unsteady the light in a room is as a lamp circles in it, moving by a
/// fraction of a cell a frame: the same world at each cell size. For each
/// point of the floor, how far each frame is from the mean of the frames
/// before and after, over the point's mean, as an RMS over time; then the
/// middle and worst twentieth of the points. Smooth change is nearly none
/// of it. For a big lamp and for a torch, with crisp edges and
/// [steady](hrc_lighting::shapes::Shape::steady).
fn lamp_shimmer(gpu: &Headless, settings: GridSettings, bounce: Option<hrc_lighting::Bounce>) {
    use glam::{IVec2, Vec2, Vec3};
    use hrc_lighting::gpu::{Background, Outputs, Painter};
    use hrc_lighting::shapes::{Placement, Shape};
    use hrc_lighting::{Aim, EdgeRing, LightMaterial};

    /// World units across the grid, whatever its cells.
    const WORLD: f32 = 2048.0;
    const ROOM: f32 = 300.0;
    const LAMP: f32 = 16.0;
    const TORCH: f32 = 2.0;
    const PATH: f32 = 90.0;
    const STEP: f32 = 0.9;
    const STEPS: usize = 32;
    /// Points this near the lamp's path are left out.
    const NEAR: f32 = 48.0;

    // Frames before the first that's kept, for bounce to settle.
    let settle = if bounce.is_some() { 12 } else { 0 };
    let per_unit = |m: LightMaterial| LightMaterial {
        emission: m.emission / 2.0,
        absorption: m.absorption / 2.0,
    };
    let luminance = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    // RMS over time of what isn't smooth, over the mean; `None` in the dark.
    let unsteady = |v: &[f32], scale: Option<f32>| {
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let rough = v.windows(3).map(|w| (w[1] - (w[0] + w[2]) / 2.0).powi(2));
        let rms = (rough.sum::<f32>() / (v.len() - 2) as f32).sqrt();
        match scale {
            Some(scale) => rms * scale,
            None => rms / mean.max(1e-6),
        }
    };
    let spread = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        (v[v.len() / 2], v[v.len() * 19 / 20])
    };
    println!("\na lamp circling in a room; middle and worst twentieth of points");
    println!(
        "lamp           cell   grid   mean light   unsteady %      main wedge %      its direction °"
    );
    let kinds = [
        ("big", LAMP, false),
        ("big, steady", LAMP, true),
        ("torch", TORCH, false),
        ("torch, steady", TORCH, true),
    ];
    let cells = [2.0, 4.0, 8.0];
    for ((kind, radius, steady), cell) in kinds
        .into_iter()
        .flat_map(|kind| cells.map(|cell| (kind, cell)))
    {
        let torch = radius == TORCH;
        let size = UVec2::splat((WORLD / cell) as u32);
        let placement = Placement::centred(Vec2::ZERO, size, cell);
        let settings = GridSettings {
            direction: LightDirection::Mean,
            aimed: settings.aimed || torch,
            ..settings
        };
        let mut engine = HrcEngine::new(&gpu.device, size, settings, gpu.storage);
        engine.set_edge(&gpu.queue, &EdgeRing::dark());
        engine.set_lobes(&gpu.queue, &[Aim::default().lobe()]);
        engine.set_bounce(&gpu.queue, bounce);
        let mut painter = Painter::new(&gpu.device, size);
        painter.set_aimed(&gpu.device, settings.aimed);
        let output = output_texture(&gpu.device, size, gpu.storage);
        let view = output.create_view(&Default::default());
        let wall = per_unit(LightMaterial::wall());
        let corners = [
            Vec2::new(-ROOM, -ROOM),
            Vec2::new(ROOM, -ROOM),
            Vec2::new(ROOM, ROOM),
            Vec2::new(-ROOM, ROOM),
        ];
        let walls = (0..4).map(|i| {
            Shape::line(corners[i], corners[(i + 1) % 4], 16.0, wall).with_albedo(Vec3::splat(0.5))
        });
        let walls: Vec<_> = walls
            .map(|s| s.in_grid(&placement, &mut Lobes::default()))
            .collect();
        // Points of the floor, in the world, and the cells they're in.
        let points: Vec<usize> = (-17..=17)
            .flat_map(|y| (-17..=17).map(move |x| Vec2::new(x as f32, y as f32) * 16.0 + 1.0))
            .filter(|p| (p.length() - PATH).abs() > NEAR)
            .map(|p| {
                let at: IVec2 = placement.to_grid(p).as_ivec2();
                at.y as usize * size.x as usize + at.x as usize
            })
            .collect();
        let mut light = vec![Vec::new(); points.len()];
        let mut wedges = vec![Vec::new(); points.len()];
        let mut angles = vec![Vec::new(); points.len()];
        for frame in 0..settle + STEPS {
            let a = 0.3 + frame as f32 * STEP / PATH;
            let lamp = per_unit(LightMaterial::lamp(Vec3::splat(10.0)));
            let mut shapes = walls.clone();
            let mut lamp = Shape::disc(PATH * Vec2::from_angle(a), radius, lamp);
            if steady {
                lamp = lamp.steady();
            }
            if torch {
                lamp = lamp.aimed(Aim {
                    angle: -0.35,
                    ..Aim::default()
                });
            }
            shapes.push(lamp.in_grid(&placement, &mut Lobes::default()));
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            painter.paint(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &placement,
                Background::EMPTY,
                &[],
                &shapes,
            );
            let outputs = Outputs {
                light: &view,
                direction: None,
                previous: (frame > 0).then_some(IVec2::ZERO),
            };
            engine.encode_to(&mut encoder, &painter.inputs(), &outputs);
            gpu.queue.submit([encoder.finish()]);
            if frame < settle {
                continue;
            }
            let lit = gpu.read_texture(&output);
            let directions = gpu.read_directions(engine.direction_texture());
            let tilts = gpu.read_texture(engine.tilt_texture());
            for (i, &p) in points.iter().enumerate() {
                light[i].push(luminance(Vec3::from_slice(&lit[4 * p..4 * p + 3])));
                wedges[i].push(directions[p].map(luminance));
                angles[i].push([0, 1, 2, 3].map(|q| tilts[4 * p + q]));
            }
        }
        let all: f32 = light.iter().flatten().sum::<f32>() / (light.len() * STEPS) as f32;
        // Where hardly any gets, how much it changes hardly matters.
        let enough = |v: &Vec<f32>| v.iter().sum::<f32>() / STEPS as f32 > all / 2.0;
        let lit: Vec<bool> = light.iter().map(enough).collect();
        let kept = |v: &mut Vec<Vec<f32>>| {
            let mut lit = lit.iter();
            v.retain(|_| *lit.next().unwrap());
        };
        for (i, lit) in lit.iter().enumerate().rev() {
            if !lit {
                wedges.remove(i);
                angles.remove(i);
            }
        }
        kept(&mut light);
        let total = spread(light.iter().map(|v| unsteady(v, None)).collect());
        // The wedge with most light, over the whole time.
        let main: Vec<usize> = wedges
            .iter()
            .map(|v| {
                let sums = [0, 1, 2, 3].map(|q| v.iter().map(|w| w[q]).sum::<f32>());
                (0..4).max_by(|&a, &b| sums[a].total_cmp(&sums[b])).unwrap()
            })
            .collect();
        let of_main = |i: usize| -> Vec<f32> { wedges[i].iter().map(|w| w[main[i]]).collect() };
        let wedge = spread(
            (0..light.len())
                .map(|i| unsteady(&of_main(i), None))
                .collect(),
        );
        let turn = |i: usize| -> Vec<f32> {
            let sines = angles[i].iter().zip(&wedges[i]);
            let q = main[i];
            sines
                .map(|(t, w)| (t[q] / w[q].max(1e-6)).clamp(-1.0, 1.0).asin())
                .collect()
        };
        let direction = spread(
            (0..light.len())
                .map(|i| unsteady(&turn(i), Some(180.0 / std::f32::consts::PI)))
                .collect(),
        );
        println!(
            "{kind:<14} {cell:>4} {:>6} {all:>12.4} {:>7.2} {:>6.2} {:>9.2} {:>6.2} {:>10.2} {:>6.2}",
            show(size),
            total.0 * 100.0,
            total.1 * 100.0,
            wedge.0 * 100.0,
            wedge.1 * 100.0,
            direction.0,
            direction.1,
        );
    }
}
