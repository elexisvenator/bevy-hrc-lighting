//! The GPU engine against the CPU reference, pass by pass.
//!
//! After running one quadrant, every ray level, cone level and the
//! quadrant's light are read back and compared value by value, finding each
//! ray and cone through the engine's own layout. The tolerance is float rounding only: the worst
//! error measured is about 5e-7 of the value, and the limit is 1e-5.
//!
//! Every test skips, with a message, when there is no GPU adapter.

#[path = "../examples/scenes/mod.rs"]
mod scenes;

use glam::{IVec2, UVec2, Vec2, Vec3};
use hrc_lighting::gpu::textures::{SceneTextures, fluence_from_rgba, output_texture};
use hrc_lighting::gpu::{Headless, HrcEngine, Storage};
use hrc_lighting::reference::hrc::cones::Cones;
use hrc_lighting::reference::hrc::rays::{ray_angle, ray_levels};
use hrc_lighting::reference::hrc::{self, Quadrant, QuadrantView, Settings};
use hrc_lighting::reference::sun;
use hrc_lighting::{Beam, EdgeRing, Fluence, Lobe, Material, Scene, Sun, Tag};

const SIZE: u32 = 64;

fn gpu() -> Option<Headless> {
    let gpu = Headless::new();
    match &gpu {
        Some(g) => println!("GPU: {}", g.name),
        None => eprintln!("skipping: no GPU adapter"),
    }
    gpu
}

/// The test scenes, plus a small one that exercises every channel and the
/// grid's edges.
fn examples() -> Vec<(String, Scene, EdgeRing)> {
    let mut all: Vec<_> = scenes::all(SIZE)
        .into_iter()
        .map(|e| (e.name.to_string(), e.scene, e.ring))
        .collect();
    let mut edges = Scene::new(16);
    edges.fill_rect(
        IVec2::new(0, 3),
        IVec2::new(2, 12),
        Material::lamp(Vec3::new(3.0, 1.0, 0.2)),
    );
    edges.fill_rect(IVec2::new(9, 0), IVec2::new(10, 7), Material::wall());
    edges.fill_rect(
        IVec2::new(5, 9),
        IVec2::new(16, 16),
        Material::medium(Vec3::new(0.9, 0.6, 0.3)),
    );
    edges.fill_circle(
        Vec2::new(12.0, 12.0),
        1.5,
        Material::glow(Vec3::new(0.0, 2.0, 1.0)),
    );
    let ring = EdgeRing::from_fn(64, |a| {
        Vec3::new(a.cos().max(0.0), 0.3, (-a.sin()).max(0.0))
    });
    all.push(("edges".to_string(), edges, ring));
    all.push(building());
    all.extend(oblongs());
    all
}

/// A room with a gap in one wall and a lamp inside, in open space lit from
/// one side like a planet: what a light range's open space is for.
fn building() -> (String, Scene, EdgeRing) {
    let mut scene = Scene::new(SIZE);
    scene.fill_rect(IVec2::splat(16), IVec2::splat(48), Material::wall());
    scene.fill_rect(IVec2::splat(18), IVec2::splat(46), Material::EMPTY);
    scene.fill_rect(IVec2::new(16, 28), IVec2::new(18, 36), Material::EMPTY);
    scene.fill_circle(
        Vec2::new(38.0, 40.0),
        2.5,
        Material::lamp(Vec3::new(4.0, 3.0, 2.0)),
    );
    for y in 0..SIZE as i32 {
        for x in 0..SIZE as i32 {
            let hull = (16..48).contains(&x) && (16..48).contains(&y);
            scene.set_open(IVec2::new(x, y), !hull);
        }
    }
    let ring = EdgeRing::from_fn(64, |a| Vec3::new(0.4, 0.5, 0.8) * (-a.cos()).max(0.0));
    ("building".to_string(), scene, ring)
}

/// Oblong grids, wide and tall: a hull in open space, with a gap in one wall,
/// glass in another, a lamp inside and smoke at a corner, so both quadrant
/// widths, the edges and the cut's open space all get used. Some sides are
/// multiples of 64 rather than powers of two, so some levels' last probe
/// column falls short of the edge.
fn oblongs() -> Vec<(String, Scene, EdgeRing)> {
    [
        UVec2::new(64, 16),
        UVec2::new(16, 64),
        UVec2::new(128, 32),
        UVec2::new(192, 64),
        UVec2::new(64, 192),
        UVec2::new(320, 192),
    ]
    .into_iter()
    .map(|size| {
        let mut scene = Scene::with_size(size);
        let s = size.as_ivec2();
        let (lo, hi, mid) = (s / 4, s * 3 / 4, s / 2);
        scene.fill_rect(lo, hi, Material::wall());
        scene.fill_rect(lo + 2, hi - 2, Material::EMPTY);
        scene.fill_rect(
            IVec2::new(lo.x, mid.y - 2),
            IVec2::new(lo.x + 2, mid.y + 2),
            Material::EMPTY,
        );
        scene.fill_rect(
            IVec2::new(mid.x - 3, hi.y - 2),
            IVec2::new(mid.x + 3, hi.y),
            Material::medium(Vec3::new(0.6, 0.8, 0.9)),
        );
        let inside = |c: IVec2| c.cmpge(lo).all() && c.cmplt(hi).all();
        for y in 0..s.y {
            for x in 0..s.x {
                scene.set_open(IVec2::new(x, y), !inside(IVec2::new(x, y)));
            }
        }
        scene.fill_circle(
            size.as_vec2() * Vec2::new(0.6, 0.55),
            1.5,
            Material::lamp(Vec3::new(4.0, 3.0, 2.0)),
        );
        scene.fill_circle(Vec2::splat(3.0), 3.0, Material::medium(Vec3::splat(0.8)));
        let ring = EdgeRing::from_fn(64, |a| {
            Vec3::new(0.4, 0.5, 0.8) * (-a.cos()).max(0.0)
                + Vec3::new(0.1, 0.0, 0.2) * a.sin().max(0.0)
        });
        (format!("oblong {}x{}", size.x, size.y), scene, ring)
    })
    .collect()
}

/// Largest error relative to the values' size, over pairs of equal-length
/// slices.
struct Worst {
    error: f32,
    at: String,
}

impl Worst {
    fn new() -> Self {
        Self {
            error: 0.0,
            at: String::new(),
        }
    }

    fn check(&mut self, cpu: f32, gpu: f32, at: impl FnOnce() -> String) {
        let error = (cpu - gpu).abs() / (1.0 + cpu.abs().max(gpu.abs()));
        if error > self.error || error.is_nan() {
            self.error = if error.is_nan() { f32::INFINITY } else { error };
            self.at = format!("{} (CPU {cpu}, GPU {gpu})", at());
        }
    }

    fn assert_below(&self, tolerance: f32, what: &str) {
        println!("{what}: worst error {:.2e} {}", self.error, self.at);
        assert!(
            self.error <= tolerance,
            "{what}: error {} at {}",
            self.error,
            self.at
        );
    }
}

fn outside(ring: &EdgeRing, quadrant: Quadrant) -> impl Fn(u32, u32) -> Vec3 + '_ {
    move |n, c| {
        let turn = quadrant.angle();
        ring.integrate(turn + ray_angle(n, c), turn + ray_angle(n, c + 1))
    }
}

/// Runs every quadrant of every example on the GPU and hands each pass's
/// buffers, with the CPU's, to `check`.
fn for_each_quadrant(
    gpu: &Headless,
    mut check: impl FnMut(&str, Quadrant, &Scene, &EdgeRing, &HrcEngine),
) {
    for (name, scene, ring) in examples() {
        let engine =
            HrcEngine::keeping_cones(&gpu.device, scene.size(), Settings::default(), Storage::F32);
        engine.set_edge(&gpu.queue, &ring);
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
        for quadrant in Quadrant::ALL {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode_quadrant(&mut encoder, &textures.inputs(), quadrant);
            gpu.queue.submit([encoder.finish()]);
            check(&name, quadrant, &scene, &ring, &engine);
        }
    }
}

#[test]
fn rays_match_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    for_each_quadrant(&gpu, |name, quadrant, scene, _, engine| {
        let cpu = ray_levels(&QuadrantView::new(scene, quadrant));
        // The GPU skips the top level and probe column 0, which never reach
        // the output, and
        // levels 0 and 1, traced where they are used, aren't stored.
        for level in &cpu[2..cpu.len() - 1] {
            let n = level.n();
            let values = gpu.read_buffer(engine.ray_buffer(n));
            let slots = values.as_chunks::<8>().0;
            let mut seen = vec![false; slots.len()];
            for probe in level.probes().filter(|p| p.x > 0) {
                for k in 0..level.rays() as u32 {
                    let c = level.get(probe, k);
                    let Some(slot) = engine.ray_slot(quadrant, n, probe, k) else {
                        // The GPU stores no ray that never touches the grid.
                        assert!(
                            c.radiance == Vec3::ZERO && c.transmittance == Vec3::ONE,
                            "level {n} probe {probe} ray {k} isn't stored but isn't empty"
                        );
                        continue;
                    };
                    assert!(!seen[slot], "level {n} probe {probe} ray {k} shares a slot");
                    seen[slot] = true;
                    let g = &slots[slot];
                    let at = || {
                        format!(
                            "{name} q{} level {n} probe {probe} ray {k}",
                            quadrant.index()
                        )
                    };
                    for i in 0..3 {
                        worst.check(c.radiance[i], g[i], at);
                        worst.check(c.transmittance[i], g[4 + i], at);
                    }
                }
            }
            // Shallow directions leave the end of their stride unused, so not
            // every slot is seen.
        }
    });
    worst.assert_below(1e-5, "rays");
}

#[test]
fn cones_match_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    for_each_quadrant(&gpu, |name, quadrant, scene, ring, engine| {
        let view = QuadrantView::new(scene, quadrant);
        let rays = ray_levels(&view);
        let cones = Cones::merge(&rays, &view, outside(ring, quadrant));
        // Level 0 is merged inside the accumulate pass and never stored; the
        // quadrant light test covers it.
        for level in cones.levels().iter().skip(1) {
            let n = level.n();
            let values = gpu.read_buffer(engine.cone_buffer(n));
            let slots = values.as_chunks::<4>().0;
            let mut seen = vec![false; slots.len()];
            for probe in level.probes().filter(|p| p.x > 0) {
                for c in 0..level.cones() as u32 {
                    let slot = engine.cone_slot(quadrant, n, probe, c);
                    assert!(
                        !seen[slot],
                        "level {n} probe {probe} cone {c} shares a slot"
                    );
                    seen[slot] = true;
                    let g = &slots[slot];
                    let v = level.get(probe, c);
                    let at = || {
                        format!(
                            "{name} q{} level {n} probe {probe} cone {c}",
                            quadrant.index()
                        )
                    };
                    for i in 0..3 {
                        worst.check(v[i], g[i], at);
                    }
                }
            }
            // The buffer is sized for the quadrant with most cones, so on an
            // oblong grid one gathering along the shorter side fills only the
            // start of it. Small grids keep the opposite quadrant's before
            // quadrants 2 and 3's.
            let used = seen.iter().filter(|&&s| s).count();
            let first = engine.cone_slot(quadrant, n, IVec2::new(1 << n, 0), 0);
            assert!(
                seen[first..first + used].iter().all(|&s| s),
                "GPU cone level {n} of quadrant {} has gaps",
                quadrant.index()
            );
        }
    });
    worst.assert_below(1e-5, "cones");
}

#[test]
fn each_quadrants_light_matches_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    for_each_quadrant(&gpu, |name, quadrant, scene, ring, engine| {
        let cpu = hrc::quadrant_fluence(scene, ring, quadrant, Settings::default());
        let values = engine.fluence_values(&gpu.read_buffer(engine.fluence_buffer()));
        let g = fluence_from_rgba(scene.size(), &values);
        compare(
            &mut worst,
            &cpu,
            &g,
            &format!("{name} q{}", quadrant.index()),
        );
    });
    worst.assert_below(1e-5, "quadrant light");
}

#[test]
fn whole_engine_matches_cpu() {
    let Some(gpu) = gpu() else { return };
    let settings = [
        Settings::default(),
        Settings {
            blur: false,
            near_field: true,
            ..Settings::default()
        },
        Settings {
            blur: true,
            near_field: false,
            ..Settings::default()
        },
        Settings {
            range: Some(12),
            ..Settings::default()
        },
        Settings {
            blur: false,
            range: Some(5),
            ..Settings::default()
        },
    ];
    let mut worst = Worst::new();
    for (name, scene, ring) in examples() {
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
        let output = output_texture(&gpu.device, scene.size(), Storage::F32);
        let view = output.create_view(&Default::default());
        for s in settings {
            let engine = HrcEngine::new(&gpu.device, scene.size(), s, Storage::F32);
            engine.set_edge(&gpu.queue, &ring);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode(&mut encoder, &textures.inputs(), &view);
            gpu.queue.submit([encoder.finish()]);
            let g = fluence_from_rgba(scene.size(), &gpu.read_texture(&output));
            let cpu = hrc::fluence_with(&scene, &ring, s);
            compare(&mut worst, &cpu, &g, &format!("{name} {s:?}"));
        }
    }
    worst.assert_below(1e-5, "whole engine");
}

/// Lighting only a view gives its cells exactly the light they get when all
/// the grid is lit: every bit of the light, its parts and its tilts. A
/// blinding scene is lit in full first, so anything the view reads but left
/// out shows.
#[test]
fn a_view_is_lit_the_same() {
    let Some(gpu) = gpu() else { return };
    let settings = [(None, true), (Some(12), false), (Some(40), true)];
    let settings = settings.map(|(range, directional)| Settings {
        range,
        directional,
        spread: range.is_some(),
        ..Settings::default()
    });
    let mut views = 0;
    for (name, scene, ring) in examples() {
        let size = scene.size();
        let mut blinding = Scene::with_size(size);
        let glare = Material::lamp(Vec3::splat(900.0));
        blinding.fill_rect(IVec2::ZERO, size.as_ivec2(), glare);
        let [textures, glare] = [&scene, &blinding]
            .map(|s| SceneTextures::new(&gpu.device, &gpu.queue, s, Storage::F32.scene_format()));
        let output = output_texture(&gpu.device, size, Storage::F32);
        let view = output.create_view(&Default::default());
        for s in settings {
            let mut engine = HrcEngine::new(&gpu.device, size, s, Storage::F32);
            engine.set_edge(&gpu.queue, &ring);
            let light = |engine: &HrcEngine, textures: &SceneTextures| {
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                engine.encode(&mut encoder, &textures.inputs(), &view);
                gpu.queue.submit([encoder.finish()]);
            };
            let read = |engine: &HrcEngine| {
                let parts = s.directional.then(|| {
                    let parts = gpu.read_directions(engine.direction_texture());
                    let spreads = engine.spread_texture().map(|s| gpu.read_texture(s));
                    (parts, gpu.read_texture(engine.tilt_texture()), spreads)
                });
                (gpu.read_texture(&output), parts)
            };
            light(&engine, &textures);
            let (all, all_parts) = read(&engine);
            // The middle, a corner, a strip along one edge, and one tile.
            let whole = size.as_ivec2();
            for (min, max) in [
                (whole / 4, whole * 3 / 4),
                (whole * 2 / 3, whole),
                (IVec2::ZERO, IVec2::new(whole.x, 16)),
                (IVec2::new(0, whole.y / 2), IVec2::new(16, whole.y / 2 + 1)),
            ] {
                engine.set_view(&gpu.queue, None, None);
                light(&engine, &glare);
                engine.set_view(&gpu.queue, Some((min, max)), None);
                light(&engine, &textures);
                let (some, some_parts) = read(&engine);
                for y in min.y..max.y {
                    for x in min.x..max.x {
                        let i = (y * whole.x + x) as usize;
                        let at = || format!("{name} {s:?} {min} to {max}, cell {x}, {y}");
                        let texel = i * 4..i * 4 + 4;
                        assert_eq!(all[texel.clone()], some[texel.clone()], "{}", at());
                        if let (Some(a), Some(b)) = (&all_parts, &some_parts) {
                            assert_eq!(a.0[i], b.0[i], "parts of {}", at());
                            assert_eq!(a.1[texel.clone()], b.1[texel.clone()], "tilts of {}", at());
                            if let (Some(a), Some(b)) = (&a.2, &b.2) {
                                assert_eq!(a[texel.clone()], b[texel], "spread of {}", at());
                            }
                        }
                    }
                }
                views += 1;
            }
        }
    }
    println!("{views} views lit the same");
}

/// Going from view to view, more of them than an engine keeps the runs of
/// and some again and again, each is lit as when all the grid is. So is one
/// that stays while a grid sharing the runs goes through them, whether its
/// view is set again or not.
#[test]
fn kept_views_are_lit_the_same() {
    let Some(gpu) = gpu() else { return };
    for size in [UVec2::new(192, 128), UVec2::new(1088, 768)] {
        let settings = Settings {
            range: Some(40),
            ..Settings::default()
        };
        let mut scene = Scene::with_size(size);
        for i in 0..size.element_product() / 1500 {
            let at = UVec2::new(i * 97 % size.x, i * 61 % size.y);
            let what = match i % 4 {
                0 => Material::lamp(Vec3::new(4.0, (i % 5) as f32, 2.0)),
                1 => Material::medium(Vec3::new(0.1, 0.3, 0.02)),
                _ => Material::wall(),
            };
            scene.fill_circle(at.as_vec2(), 2.5, what);
        }
        let mut blinding = Scene::with_size(size);
        let glare = Material::lamp(Vec3::splat(900.0));
        blinding.fill_rect(IVec2::ZERO, size.as_ivec2(), glare);
        let [scene, blinding] = [&scene, &blinding]
            .map(|s| SceneTextures::new(&gpu.device, &gpu.queue, s, Storage::F32.scene_format()));
        let output = output_texture(&gpu.device, size, Storage::F32);
        let output_view = output.create_view(&Default::default());
        let light = |engine: &HrcEngine, textures: &SceneTextures| {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode(&mut encoder, &textures.inputs(), &output_view);
            gpu.queue.submit([encoder.finish()]);
        };
        let mut roaming = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
        let mut staying = roaming.sharing();
        let flood = roaming.sharing();
        light(&roaming, &scene);
        let whole = gpu.read_texture(&output);
        let check = |engine: &HrcEngine, (min, max): (IVec2, IVec2), what: &str| {
            // So that anything read but left out shows.
            light(&flood, &blinding);
            light(engine, &scene);
            let some = gpu.read_texture(&output);
            for y in min.y..max.y {
                let row = |x: i32| (y * size.x as i32 + x) as usize * 4;
                let row = row(min.x)..row(max.x);
                assert!(
                    whole[row.clone()] == some[row],
                    "{what}, {size}, {min}, row {y}"
                );
            }
        };
        let stay = (IVec2::new(32, 48), IVec2::new(80, 96));
        staying.set_view(&gpu.queue, Some(stay), None);
        let mut steps: Vec<i32> = (0..20).collect();
        steps.extend([3, 19, 3, 0, 12, 19, 5, 0]);
        for (i, step) in steps.into_iter().enumerate() {
            let min = IVec2::new(step % 7, step % 5) * 16;
            let view = (min, min + IVec2::new(64, 32 + 16 * (step % 3)));
            roaming.set_view(&gpu.queue, Some(view), None);
            check(&roaming, view, "roaming");
            if i % 6 == 5 {
                check(&staying, stay, "staying");
                staying.set_view(&gpu.queue, Some(stay), None);
                check(&staying, stay, "set again");
            }
        }
    }
}

/// Directional, the total is the light without, and each quadrant's part
/// of it is that quadrant's own light, colour and all: what `encode_only`
/// lights it with, blurred the same way. It's packed to 9 bits a channel,
/// so to 1/512 of its brightest one.
#[test]
fn directional_light_splits_into_quadrants() {
    let Some(gpu) = gpu() else { return };
    let mut worst_total = Worst::new();
    let mut worst_part = 0.0f32;
    for (name, scene, ring) in examples() {
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
        let output = output_texture(&gpu.device, scene.size(), Storage::F32);
        let view = output.create_view(&Default::default());
        let run = |settings: Settings, only: Option<Quadrant>| {
            let engine = HrcEngine::new(&gpu.device, scene.size(), settings, Storage::F32);
            engine.set_edge(&gpu.queue, &ring);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            match only {
                Some(q) => engine.encode_only(&mut encoder, &textures.inputs(), &view, q),
                None => engine.encode(&mut encoder, &textures.inputs(), &view),
            }
            gpu.queue.submit([encoder.finish()]);
            let light = gpu.read_texture(&output);
            let parts = (settings.directional && only.is_none())
                .then(|| gpu.read_directions(engine.direction_texture()));
            (light, parts)
        };
        let directional = Settings {
            directional: true,
            ..Settings::default()
        };
        let (plain, _) = run(Settings::default(), None);
        let (light, parts) = run(directional, None);
        let parts = parts.unwrap();
        compare(
            &mut worst_total,
            &fluence_from_rgba(scene.size(), &plain),
            &fluence_from_rgba(scene.size(), &light),
            &format!("{name} total"),
        );
        for q in Quadrant::ALL {
            let (alone, _) = run(directional, Some(q));
            for (cell, part) in parts.iter().enumerate() {
                let own = Vec3::from_slice(&alone[cell * 4..cell * 4 + 3]);
                let part = part[q.index() as usize];
                let error = (part - own).abs().max_element() / own.max_element().max(1e-3);
                assert!(
                    error < 2e-3,
                    "{name} q{} cell {cell}: {part}, alone {own}",
                    q.index()
                );
                worst_part = worst_part.max(error);
            }
        }
    }
    println!("worst error {worst_part:.2e} of a quadrant's light");
    worst_total.assert_below(1e-5, "directional total");
}

/// Direct sunlight counts as light from the quadrants facing the sun: all
/// of it from `+x` for a sun straight along `+x`, half each from `+x` and
/// `+y` for one between them.
#[test]
fn sunlight_comes_from_the_sun() {
    let Some(gpu) = gpu() else { return };
    let mut scene = Scene::new(32);
    for y in 0..32 {
        for x in 0..32 {
            scene.set_open(IVec2::new(x, y), true);
        }
    }
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
    let output = output_texture(&gpu.device, scene.size(), Storage::F32);
    let view = output.create_view(&Default::default());
    let settings = Settings {
        directional: true,
        ..Settings::default()
    };
    for (angle, want) in [
        (0.0, [1.0, 0.0, 0.0, 0.0]),
        (std::f32::consts::FRAC_PI_4, [0.5, 0.5, 0.0, 0.0]),
        (std::f32::consts::PI, [0.0, 0.0, 1.0, 0.0]),
    ] {
        let mut engine = HrcEngine::new(&gpu.device, scene.size(), settings, Storage::F32);
        engine.set_sun(
            &gpu.queue,
            Some(Sun {
                angle,
                light: Vec3::ONE,
                bounce: 0.0,
            }),
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let light = gpu.read_directions(engine.direction_texture())[16 * 32 + 16];
        let all: Vec3 = light.iter().sum();
        for q in 0..4 {
            let share = light[q].x / all.x;
            assert!(
                (share - want[q]).abs() < 2e-3,
                "sun at {angle}: share {q} is {}, not {}",
                share,
                want[q]
            );
        }
    }
}

/// Every cell's light as one direction in the grid's frame: each quadrant's
/// average, by luminance (see `HrcEngine::tilt_texture`).
fn light_directions(gpu: &Headless, engine: &HrcEngine) -> Vec<Vec2> {
    let wedges = gpu.read_directions(engine.direction_texture());
    let tilts = gpu.read_texture(engine.tilt_texture());
    let ways = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
    let texels = wedges.iter().zip(tilts.chunks(4));
    texels
        .map(|(wedges, tilt)| {
            (0..4)
                .map(|q| {
                    let light = wedges[q].dot(Vec3::new(0.2126, 0.7152, 0.0722));
                    let sine = tilt[q] / light.max(1e-6);
                    let cosine = (1.0 - sine * sine).max(0.0).sqrt();
                    light * (cosine * ways[q] + sine * ways[(q + 1) % 4])
                })
                .sum()
        })
        .collect()
}

/// The tilts put a lamp's light where the lamp is, and keep it there as
/// the lamp moves: a cell at a time, the direction never strays by more
/// than about the angle one cell takes up at the lamp. Taking it from how
/// the light changes between cells instead strayed by 5° to 30°, more the
/// further away.
#[test]
fn tilts_point_at_a_lamp() {
    let Some(gpu) = gpu() else { return };
    let size = UVec2::splat(256);
    let settings = Settings {
        directional: true,
        ..Settings::default()
    };
    for storage in [Storage::F32, gpu.storage] {
        let engine = HrcEngine::new(&gpu.device, size, settings, storage);
        engine.set_edge(&gpu.queue, &EdgeRing::dark());
        let output = output_texture(&gpu.device, size, storage);
        let view = output.create_view(&Default::default());
        let mut worst = 0.0f32;
        for step in 0..12 {
            let lamp = Vec2::new(100.0 + step as f32, 120.0 + (step / 3) as f32);
            let mut scene = Scene::with_size(size);
            scene.fill_circle(lamp, 2.0, Material::lamp(Vec3::new(4.0, 3.0, 2.0)));
            let textures =
                SceneTextures::new(&gpu.device, &gpu.queue, &scene, storage.scene_format());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode(&mut encoder, &textures.inputs(), &view);
            gpu.queue.submit([encoder.finish()]);
            let directions = light_directions(&gpu, &engine);
            for y in (4..252).step_by(7) {
                for x in (4..252).step_by(7) {
                    let to_lamp = lamp - Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let distance = to_lamp.length();
                    if distance < 15.0 {
                        continue;
                    }
                    let off = to_lamp.angle_to(directions[y * 256 + x]).abs();
                    // In cells at the lamp.
                    worst = worst.max(off * distance);
                }
            }
        }
        println!("{storage:?}: at most {worst:.2} cells off at the lamp");
        assert!(worst < 2.5, "{storage:?}: {worst} cells off at the lamp");
    }
}

/// Light from all round has no tilt, and sunlight has the sun's.
#[test]
fn tilts_of_the_sky_and_sun() {
    let Some(gpu) = gpu() else { return };
    let mut scene = Scene::new(32);
    for y in 0..32 {
        for x in 0..32 {
            scene.set_open(IVec2::new(x, y), true);
        }
    }
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
    let output = output_texture(&gpu.device, scene.size(), Storage::F32);
    let view = output.create_view(&Default::default());
    let settings = Settings {
        directional: true,
        ..Settings::default()
    };
    let run = |ring: EdgeRing, sun: Option<Sun>| {
        let mut engine = HrcEngine::new(&gpu.device, scene.size(), settings, Storage::F32);
        engine.set_edge(&gpu.queue, &ring);
        engine.set_sun(&gpu.queue, sun);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let centre = 16 * 32 + 16;
        let tilts = gpu.read_texture(engine.tilt_texture())[centre * 4..][..4].to_vec();
        (tilts, light_directions(&gpu, &engine)[centre])
    };
    let (sky, _) = run(EdgeRing::uniform(Vec3::ONE), None);
    assert!(sky.iter().all(|t| t.abs() < 5e-3), "the sky tilts {sky:?}");
    for angle in [0.35, 2.0, -2.6, -0.8f32] {
        let sun = Sun {
            angle,
            light: Vec3::ONE,
            bounce: 0.0,
        };
        let (_, way) = run(EdgeRing::dark(), Some(sun));
        let off = Vec2::from_angle(angle).angle_to(way).abs();
        assert!(off < 5e-3, "sun at {angle}: its light comes from {way}");
    }
}

/// One lamp's light on a grid that keeps how far light spreads: its engine,
/// after a frame.
fn spread_from(gpu: &Headless, storage: Storage, scene: &Scene) -> HrcEngine {
    let settings = Settings {
        directional: true,
        spread: true,
        ..Settings::default()
    };
    let engine = HrcEngine::new(&gpu.device, scene.size(), settings, storage);
    engine.set_edge(&gpu.queue, &EdgeRing::dark());
    let output = output_texture(&gpu.device, scene.size(), storage);
    let view = output.create_view(&Default::default());
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, scene, storage.scene_format());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    engine.encode(&mut encoder, &textures.inputs(), &view);
    gpu.queue.submit([encoder.finish()]);
    engine
}

/// The spread from the quadrant that a cell takes most of its light from, as a
/// standard deviation in radians.
fn spreads(gpu: &Headless, engine: &HrcEngine) -> Vec<f32> {
    let wedges = gpu.read_directions(engine.direction_texture());
    let tilts = gpu.read_texture(engine.tilt_texture());
    let texture = engine.spread_texture().expect("spreads");
    let spreads = gpu.read_texture(texture);
    let luminance = |light: Vec3| light.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    (0..wedges.len())
        .map(|i| {
            let light = |q: usize| luminance(wedges[i][q]);
            let q = (0..4)
                .max_by(|&a, &b| light(a).total_cmp(&light(b)))
                .expect("four quadrants");
            let sine = tilts[i * 4 + q] / light(q).max(1e-9);
            spreads[i * 4 + q] * std::f32::consts::FRAC_1_SQRT_2 / (1.0 - sine * sine).sqrt()
        })
        .collect()
}

/// Light spreads as wide as its lamp looks: from a disc of radius `r` at a
/// distance `d`, evenly over ±asin(r / d). The cascade blurs that by a cell or
/// two at the lamp, however far it is.
#[test]
fn light_spreads_as_wide_as_its_lamp() {
    let Some(gpu) = gpu() else { return };
    for (storage, radii) in [
        (Storage::F32, &[6.0][..]),
        (gpu.storage, &[2.0, 6.0, 16.0f32][..]),
    ] {
        for &radius in radii {
            let lamp = Vec2::new(100.0, 120.0);
            let mut scene = Scene::with_size(UVec2::splat(256));
            scene.fill_circle(lamp, radius, Material::lamp(Vec3::new(4.0, 3.0, 2.0)));
            let engine = spread_from(&gpu, storage, &scene);
            let found = spreads(&gpu, &engine);
            let mut rows = std::collections::BTreeMap::<i32, Vec<f32>>::new();
            for y in (4..252).step_by(5) {
                for x in (4..252).step_by(5) {
                    let to_lamp = lamp - Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let distance = to_lamp.length();
                    let half = (radius / distance.max(radius)).asin();
                    // Wholly in one quadrant.
                    let off = to_lamp
                        .abs()
                        .min_element()
                        .atan2(to_lamp.abs().max_element());
                    if distance < 3.0 * radius || off + half > 0.7 {
                        continue;
                    }
                    // In cells at the lamp: the radius it seems to have.
                    let seems = found[y * 256 + x] * 3.0f32.sqrt() * distance;
                    rows.entry(distance as i32 / 30 * 30)
                        .or_default()
                        .push(seems);
                }
            }
            for (distance, mut seen) in rows {
                seen.sort_by(f32::total_cmp);
                let at = |share: f32| seen[((seen.len() - 1) as f32 * share) as usize];
                let (low, middle, high) = (at(0.05), at(0.5), at(0.95));
                println!(
                    "{storage:?} radius {radius} from {distance}: {low:.1} {middle:.1} {high:.1}"
                );
                assert!(
                    low > radius && high < radius + 2.6,
                    "{storage:?}: a lamp {radius} in radius seems {low} to {high}, {distance} off"
                );
            }
        }
    }
}

/// Keeping how far light spreads changes neither the light nor its directions:
/// but for rounding in full floats, and packed, it's as close to those as half floats
/// are without it.
#[test]
fn spread_leaves_the_light_alone() {
    let Some(gpu) = gpu() else { return };
    // Smoke, a building with an edge ring, and an oblong grid: every way light
    // is merged, in a third of the time all the scenes take.
    for (name, scene, ring) in examples().into_iter().skip(3).step_by(3).take(3) {
        let lights = [
            (Storage::F32, false),
            (Storage::F32, true),
            (gpu.storage, false),
            (gpu.storage, true),
        ];
        let lights = lights.map(|(storage, spread)| {
            let settings = Settings {
                directional: true,
                spread,
                ..Settings::default()
            };
            let engine = HrcEngine::new(&gpu.device, scene.size(), settings, storage);
            engine.set_edge(&gpu.queue, &ring);
            let format = storage.scene_format();
            let textures = SceneTextures::new(&gpu.device, &gpu.queue, &scene, format);
            let output = output_texture(&gpu.device, scene.size(), storage);
            let view = output.create_view(&Default::default());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode(&mut encoder, &textures.inputs(), &view);
            gpu.queue.submit([encoder.finish()]);
            assert_eq!(engine.spread_texture().is_some(), spread);
            (
                gpu.read_texture(&output),
                gpu.read_texture(engine.tilt_texture()),
            )
        });
        let [plain, spread, half, packed] = &lights;
        // The furthest apart any cell is, over its brightest channel.
        let apart = |a: &[f32], b: &[f32], values: usize| {
            let cells = a.chunks(4).zip(b.chunks(4)).zip(plain.0.chunks(4));
            cells
                .map(|((a, b), light)| {
                    let most = light[0].max(light[1]).max(light[2]).max(1e-3);
                    let off = (0..values).map(|i| (a[i] - b[i]).abs() / most);
                    off.fold(0.0, f32::max)
                })
                .fold(0.0, f32::max)
        };
        let [full, half, packed] =
            [spread, half, packed].map(|l| [apart(&plain.0, &l.0, 3), apart(&plain.1, &l.1, 4)]);
        println!("{name}: full floats {full:?}, half {half:?}, packed {packed:?}");
        assert!(full[0] < 1e-5, "{name}: {full:?}");
        // Tilts from opposite ways cancel, which leaves more of the rounding.
        assert!(full[1] < 2e-4, "{name}: {full:?}");
        for (half, packed) in half.into_iter().zip(packed) {
            assert!(packed < half + 1e-3, "{name}: {packed}, not {half}");
        }
    }
}

/// Suns from several directions, steep and shallow, that bounce.
fn suns() -> Vec<Sun> {
    [0.0, 0.4, std::f32::consts::FRAC_PI_2, 2.0, -2.6, -0.8]
        .into_iter()
        .map(|angle| Sun {
            angle,
            light: Vec3::new(3.0, 2.5, 2.0),
            bounce: 0.05,
        })
        .collect()
}

/// The sun pass writes the CPU's visibility and bounce, cell for cell.
#[test]
fn sun_pass_matches_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    for (name, scene, _) in examples() {
        let size = scene.size();
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
        let mut engine = HrcEngine::new(&gpu.device, size, Settings::default(), Storage::F32);
        for s in suns() {
            engine.set_sun(&gpu.queue, Some(s));
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode_quadrant(&mut encoder, &textures.inputs(), Quadrant::ALL[0]);
            gpu.queue.submit([encoder.finish()]);
            let g = gpu.read_texture(engine.sunlit_texture());
            let seen = sun::visibility(&scene, s.angle);
            let bounced = sun::with_bounce(&scene, &s, &seen);
            for (i, (texel, &v)) in g.as_chunks::<4>().0.iter().zip(&seen).enumerate() {
                let at = || format!("{name} sun {} cell {i}", s.angle);
                let e = bounced.emission()[i];
                for c in 0..3 {
                    worst.check(e[c], texel[c], at);
                }
                worst.check(v, texel[3], at);
            }
        }
    }
    worst.assert_below(1e-5, "sun pass");
}

/// A whole frame with the sun matches the CPU's, and turning the sun off
/// again leaves no trace of it.
#[test]
fn whole_engine_with_the_sun_matches_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    for (name, scene, ring) in examples() {
        let size = scene.size();
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
        let output = output_texture(&gpu.device, size, Storage::F32);
        let view = output.create_view(&Default::default());
        let settings = Settings {
            range: Some(12),
            ..Settings::default()
        };
        let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
        engine.set_edge(&gpu.queue, &ring);
        let mut run = |sun: Option<Sun>| {
            engine.set_sun(&gpu.queue, sun);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            engine.encode(&mut encoder, &textures.inputs(), &view);
            gpu.queue.submit([encoder.finish()]);
            fluence_from_rgba(size, &gpu.read_texture(&output))
        };
        for s in suns().into_iter().step_by(2) {
            let cpu = sun::fluence(&scene, &ring, settings, &s);
            compare(
                &mut worst,
                &cpu,
                &run(Some(s)),
                &format!("{name} sun {}", s.angle),
            );
        }
        let cpu = hrc::fluence_with(&scene, &ring, settings);
        compare(
            &mut worst,
            &cpu,
            &run(None),
            &format!("{name} after the sun"),
        );
    }
    worst.assert_below(1e-5, "whole engine with the sun");
}

/// Changing the edge ring between frames changes the light from outside.
#[test]
fn edge_ring_can_change() {
    let Some(gpu) = gpu() else { return };
    let scene = Scene::new(16);
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format());
    let output = output_texture(&gpu.device, UVec2::splat(16), Storage::F32);
    let view = output.create_view(&Default::default());
    let engine = HrcEngine::new(
        &gpu.device,
        UVec2::splat(16),
        Settings::default(),
        Storage::F32,
    );
    let run = |ring: &EdgeRing| {
        engine.set_edge(&gpu.queue, ring);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        fluence_from_rgba(UVec2::splat(16), &gpu.read_texture(&output))
    };
    assert!(
        run(&EdgeRing::dark())
            .values()
            .iter()
            .all(|v| *v == Vec3::ZERO)
    );
    let lit = run(&EdgeRing::uniform(Vec3::ONE));
    for v in lit.values() {
        assert!((v.x - std::f32::consts::TAU).abs() < 1e-4, "{v}");
    }
}

/// Half-float storage stays close to the CPU: the displayed image barely
/// moves, and no cell's light is off by more than a few percent.
#[test]
fn f16_storage_stays_close_to_cpu() {
    let Some(gpu) = gpu() else { return };
    if gpu.storage != Storage::F16 {
        println!("{} can't pack half floats; skipping", gpu.name);
        return;
    }
    let mut worst = Worst::new();
    let mut worst_display: f32 = 0.0;
    for (name, scene, ring) in examples() {
        let size = scene.size();
        let textures =
            SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F16.scene_format());
        let output = output_texture(&gpu.device, size, Storage::F16);
        let view = output.create_view(&Default::default());
        let engine = HrcEngine::new(&gpu.device, size, Settings::default(), Storage::F16);
        engine.set_edge(&gpu.queue, &ring);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let g = fluence_from_rgba(size, &gpu.read_texture(&output));
        let cpu = hrc::fluence(&scene, &ring);
        compare(&mut worst, &cpu, &g, &name);
        worst_display = worst_display.max(hrc_lighting::debug::display_rmse(&cpu, &g, 1.0));
    }
    println!("f16: display RMSE up to {worst_display:.2e}");
    assert!(worst_display < 1e-3, "display RMSE {worst_display}");
    worst.assert_below(3e-2, "f16 whole engine");
}

/// Lamps that shine one way, big and small, near each other, in each other's
/// light, in haze, behind walls and at the grid's edges, among ordinary ones.
/// None as bright as another, so which is the brighter isn't up to rounding.
fn aimed_scenes() -> Vec<(String, Scene, EdgeRing)> {
    let mut all = examples();
    for (i, (name, scene, _)) in all.iter_mut().enumerate() {
        let size = scene.size().as_vec2();
        scene.set_lobes(vec![
            Lobe {
                half_angle: 0.3,
                softness: 0.4,
            },
            Lobe {
                half_angle: 1.5,
                softness: 1.0,
            },
            Lobe {
                half_angle: 3.0,
                softness: 0.2,
            },
        ]);
        let turn = i as f32;
        for (j, (x, y, radius, lobe, angle)) in [
            (0.3, 0.3, 1.6, 0, 0.2 + turn),
            (0.36, 0.33, 1.2, 0, 0.5 + turn),
            (0.7, 0.35, 2.2, 1, 2.0 + turn),
            (0.62, 0.6, 1.0, 1, 4.0),
            (0.5, 0.8, 0.8, 2, 5.0 - turn),
            (0.0, 0.5, 1.5, 0, 0.0),
            // One that isn't set, so it shines all round.
            (0.9, 0.9, 1.0, 9, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            let at = size * Vec2::new(x, y);
            let light = Vec3::new(1.0, 0.7, 0.4) * (1.0 + 0.37 * j as f32);
            let tag = Tag::new(lobe, angle);
            scene.fill_circle(at, radius, Material::lamp(light));
            for y in 0..scene.size().y as i32 {
                for x in 0..scene.size().x as i32 {
                    let cell = IVec2::new(x, y);
                    if (cell.as_vec2() + 0.5).distance(at) <= radius {
                        scene.set_tag(cell, tag);
                    }
                }
            }
        }
        name.push_str(", aimed");
    }
    all
}

/// Lights `scene` with `engine`.
fn lit_with(gpu: &Headless, engine: &HrcEngine, scene: &Scene, ring: &EdgeRing) -> Fluence {
    let format = engine.storage().scene_format();
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, scene, format);
    let output = output_texture(&gpu.device, scene.size(), engine.storage());
    engine.set_edge(&gpu.queue, ring);
    engine.set_lobes(&gpu.queue, scene.lobes());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let view = output.create_view(&Default::default());
    engine.encode(&mut encoder, &textures.inputs(), &view);
    gpu.queue.submit([encoder.finish()]);
    fluence_from_rgba(scene.size(), &gpu.read_texture(&output))
}

const AIMED: Settings = Settings {
    blur: true,
    near_field: true,
    range: None,
    directional: false,
    spread: false,
    aimed: true,
};

/// An engine with `settings`, and the [`aimed_scenes`] of its size.
fn aimed_scenes_with(
    gpu: &Headless,
    size: UVec2,
    settings: Settings,
    storage: Storage,
) -> (HrcEngine, Vec<(String, Scene, EdgeRing)>) {
    let mut scenes = aimed_scenes();
    scenes.retain(|(_, scene, _)| scene.size() == size);
    assert!(!scenes.is_empty());
    (HrcEngine::new(&gpu.device, size, settings, storage), scenes)
}

/// Light that shines one way does as on the CPU.
fn aimed_light_matches_cpu(size: UVec2, settings: Settings) {
    let Some(gpu) = gpu() else { return };
    let mut worst = Worst::new();
    let (engine, scenes) = aimed_scenes_with(&gpu, size, settings, Storage::F32);
    for (name, scene, ring) in scenes {
        let cpu = hrc::fluence_with(&scene, &ring, settings);
        compare(
            &mut worst,
            &cpu,
            &lit_with(&gpu, &engine, &scene, &ring),
            &name,
        );
    }
    worst.assert_below(1e-4, "aimed light");
}

#[test]
fn aimed_light_matches_cpu_square() {
    aimed_light_matches_cpu(UVec2::splat(SIZE), AIMED);
}

#[test]
fn aimed_light_matches_cpu_with_a_range() {
    let range = Some(12);
    aimed_light_matches_cpu(UVec2::new(64, 192), Settings { range, ..AIMED });
}

/// The other variant of the passes.
#[test]
fn aimed_light_matches_cpu_with_spread() {
    let settings = Settings {
        directional: true,
        spread: true,
        ..AIMED
    };
    aimed_light_matches_cpu(UVec2::new(128, 32), settings);
}

/// Without [`Settings::aimed`], lamps that shine one way shine all round.
#[test]
fn aimed_light_can_be_off() {
    let Some(gpu) = gpu() else { return };
    let settings = Settings {
        aimed: false,
        ..AIMED
    };
    let mut worst = Worst::new();
    let (engine, scenes) = aimed_scenes_with(&gpu, UVec2::splat(SIZE), settings, Storage::F32);
    for (name, scene, ring) in scenes {
        let mut round = scene.clone();
        round.set_lobes(Vec::new());
        let [cpu, one_way] = [&round, &scene].map(|s| hrc::fluence_with(s, &ring, settings));
        let sum = |light: &Fluence| light.values().iter().map(|v| v.x).sum::<f32>();
        assert!(sum(&one_way) < 0.97 * sum(&cpu), "{name}: nothing aimed");
        compare(
            &mut worst,
            &cpu,
            &lit_with(&gpu, &engine, &scene, &ring),
            &name,
        );
    }
    worst.assert_below(1e-4, "aimed light, off");
}

/// Half floats, 4096 ways to shine and one tag to a ray lose next to nothing.
fn aimed_light_fits_in_half_floats(size: UVec2, settings: Settings) {
    let Some(gpu) = gpu() else { return };
    if gpu.storage != Storage::F16 {
        println!("{} can't pack half floats; skipping", gpu.name);
        return;
    }
    let (engine, scenes) = aimed_scenes_with(&gpu, size, settings, Storage::F16);
    for (name, scene, ring) in scenes {
        let cpu = hrc::fluence_with(&scene, &ring, settings);
        let lit = lit_with(&gpu, &engine, &scene, &ring);
        let error = hrc_lighting::debug::display_rmse(&cpu, &lit, 1.0);
        println!("{name}: display RMSE {error:.2e}");
        assert!(error < 1e-3, "{name}: display RMSE {error}");
    }
}

#[test]
fn aimed_light_fits_in_half_floats_square() {
    aimed_light_fits_in_half_floats(UVec2::splat(SIZE), AIMED);
}

#[test]
fn aimed_light_fits_in_half_floats_with_spread() {
    let settings = Settings {
        directional: true,
        spread: true,
        ..AIMED
    };
    aimed_light_fits_in_half_floats(UVec2::new(192, 64), settings);
}

fn compare(worst: &mut Worst, cpu: &Fluence, gpu: &Fluence, what: &str) {
    let size = cpu.size();
    for y in 0..size.y {
        for x in 0..size.x {
            let cell = glam::UVec2::new(x, y);
            let (c, g) = (cpu.get(cell), gpu.get(cell));
            for i in 0..3 {
                worst.check(c[i], g[i], || format!("{what} cell {cell}"));
            }
        }
    }
}

/// Two engines sharing what they work in, encoded one after the other, each
/// light their own scene just as engines of their own would, sun, edge and
/// all.
#[test]
fn engines_sharing_buffers_light_alike() {
    let Some(gpu) = gpu() else { return };
    let size = UVec2::splat(64);
    let settings = Settings {
        directional: true,
        ..Settings::default()
    };
    let mut scenes = [Scene::with_size(size), Scene::with_size(size)];
    let lamp = Material::lamp(Vec3::new(4.0, 3.0, 2.0));
    scenes[0].fill_circle(Vec2::new(20.0, 30.0), 3.0, lamp);
    scenes[1].fill_circle(Vec2::new(44.0, 12.0), 2.0, lamp);
    scenes[1].fill_rect(IVec2::new(10, 30), IVec2::new(50, 33), Material::wall());
    let rings = [EdgeRing::uniform(Vec3::splat(0.2)), EdgeRing::dark()];
    let textures = scenes
        .each_ref()
        .map(|s| SceneTextures::new(&gpu.device, &gpu.queue, s, Storage::F32.scene_format()));
    // Lights both scenes in one submission.
    let light = |engines: [HrcEngine; 2]| {
        let outputs = [0, 1].map(|_| output_texture(&gpu.device, size, Storage::F32));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for (i, engine) in engines.iter().enumerate() {
            engine.set_edge(&gpu.queue, &rings[i]);
            let view = outputs[i].create_view(&Default::default());
            engine.encode(&mut encoder, &textures[i].inputs(), &view);
        }
        gpu.queue.submit([encoder.finish()]);
        [0, 1].map(|i| {
            let directions = gpu.read_directions(engines[i].direction_texture());
            (gpu.read_texture(&outputs[i]), directions)
        })
    };
    let sun = Some(Sun {
        angle: 0.7,
        light: Vec3::splat(3.0),
        bounce: 0.01,
    });
    let engine = || HrcEngine::new(&gpu.device, size, settings, Storage::F32);
    let (mut a, mut b) = (engine(), engine());
    a.set_sun(&gpu.queue, sun);
    let (own_a, own_b) = (a, {
        b.set_sun(&gpu.queue, None);
        b
    });
    let apart = light([own_a, own_b]);
    let mut first = engine();
    let second = first.sharing();
    first.set_sun(&gpu.queue, sun);
    let shared = light([first, second]);
    assert!(apart[0].0.iter().any(|&v| v > 0.1) && apart[0].0 != apart[1].0);
    assert!(apart == shared, "sharing buffers changed the light");
}

/// An engine that keeps the rest of its grid lit in turns holds that light in
/// the buffers it shares, so it lights everything again after another engine
/// has used them, or after lighting only its view.
#[test]
fn turns_start_again_after_other_light() {
    let Some(gpu) = gpu() else { return };
    let size = UVec2::splat(64);
    let settings = Settings {
        directional: true,
        ..Settings::default()
    };
    let mut scene = Scene::with_size(size);
    let lamp = Material::lamp(Vec3::new(4.0, 3.0, 2.0));
    scene.fill_circle(Vec2::new(20.0, 30.0), 3.0, lamp);
    let mut blinding = Scene::with_size(size);
    let glare = Material::lamp(Vec3::splat(900.0));
    blinding.fill_rect(IVec2::ZERO, size.as_ivec2(), glare);
    let [scene, blinding] = [&scene, &blinding]
        .map(|s| SceneTextures::new(&gpu.device, &gpu.queue, s, Storage::F32.scene_format()));
    let light = |engine: &HrcEngine, textures: &SceneTextures| {
        let output = output_texture(&gpu.device, size, Storage::F32);
        let view = output.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        gpu.read_texture(&output)
    };
    let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
    let other = engine.sharing();
    let view = Some((IVec2::splat(16), IVec2::splat(32)));
    let whole = light(&engine, &scene);
    // Out of view, lit in turns, it isn't blurred.
    let unblurred = Settings {
        blur: false,
        ..settings
    };
    let unblurred = HrcEngine::new(&gpu.device, size, unblurred, Storage::F32);
    let unblurred = light(&unblurred, &scene);
    let in_turns = |lit: &[f32]| {
        (0..size.element_product() as usize).all(|i| {
            let cell = IVec2::new(i as i32 % 64, i as i32 / 64);
            let seen = cell.cmpge(IVec2::splat(16)).all() && cell.cmplt(IVec2::splat(32)).all();
            let want = if seen { &whole } else { &unblurred };
            lit[4 * i..4 * i + 3] == want[4 * i..4 * i + 3]
        })
    };
    assert!(whole != unblurred);
    for _ in 0..5 {
        engine.set_view(&gpu.queue, view, Some(IVec2::ZERO));
        assert!(in_turns(&light(&engine, &scene)), "in turns");
    }
    light(&other, &blinding);
    engine.set_view(&gpu.queue, view, Some(IVec2::ZERO));
    assert!(light(&engine, &scene) == whole, "after another engine");
    // Glare out of view, which only turns or a fresh start replace.
    engine.set_view(&gpu.queue, None, None);
    light(&engine, &blinding);
    engine.set_view(&gpu.queue, view, None);
    light(&engine, &scene);
    engine.set_view(&gpu.queue, view, Some(IVec2::ZERO));
    assert!(light(&engine, &scene) == whole, "after only the view");
}

/// When a grid lit in turns moves, the light it holds stays put in the
/// world: the view is lit as by all quadrants at once, the rest that was in
/// the grid holds what it had, cells the grid moves onto are never lit by
/// what was kept in their place, and four frames on all of it is right. Only
/// the view is blurred.
#[test]
fn held_light_stays_put_when_the_grid_moves() {
    let Some(gpu) = gpu() else { return };
    // Oblong, so the quadrants keep their light in different orders.
    let size = UVec2::new(192, 128);
    let settings = Settings {
        directional: true,
        range: Some(8),
        ..Settings::default()
    };
    // Further than any light gets.
    let reach = settings.reach().unwrap() as i32 + 1;
    let scene_at = |at: IVec2| {
        let mut scene = Scene::with_size(size);
        for y in -4..12 {
            for x in -4..12 {
                let p = IVec2::new(37 * x + 11 * (y % 3), 41 * y + 7 * (x % 4)) - at;
                let light = Vec3::new(1.0 + (x & 3) as f32, 2.0, 1.0 + 9.0 * (y & 1) as f32);
                scene.fill_circle(p.as_vec2(), 2.5, Material::lamp(light));
                scene.fill_rect(p + 9, p + IVec2::new(24, 12), Material::wall());
            }
        }
        SceneTextures::new(&gpu.device, &gpu.queue, &scene, Storage::F32.scene_format())
    };
    let engine = |blur| {
        let settings = Settings { blur, ..settings };
        let engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
        engine.set_edge(&gpu.queue, &EdgeRing::dark());
        engine
    };
    let (mut turns, whole, unblurred) = (engine(true), engine(true), engine(false));
    let light = |engine: &HrcEngine, textures: &SceneTextures| {
        let output = output_texture(&gpu.device, size, Storage::F32);
        let view = output.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        gpu.read_texture(&output)
    };
    // Far enough in that every quadrant's light, up to four moves old, still
    // covers it, or all of it would be lit at once.
    let view = (IVec2::new(48, 80), IVec2::new(96, 96));
    let mut at = IVec2::ZERO;
    let mut last = [at; 4];
    let (mut kept, mut fresh) = (0, 0);
    let moves = [
        (0, 0),
        (16, 0),
        (0, 0),
        (-16, 16),
        (-16, -16),
        (0, -16),
        (32, 16),
        // Most of the way round the buffer, a step a frame.
        (16, -16),
        (16, -16),
        (16, -16),
        (16, -16),
        (16, -16),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        // So far that the view wasn't lit: everything is lit again.
        (-96, 0),
    ];
    for (frame, &(x, y)) in moves.iter().enumerate() {
        let moved = IVec2::new(x, y);
        let before = at;
        at += moved;
        last.rotate_right(1);
        last[0] = at;
        let textures = scene_at(at);
        turns.set_view(&gpu.queue, Some(view), Some(moved));
        let (some, all) = (light(&turns, &textures), light(&whole, &textures));
        let raw = light(&unblurred, &textures);
        // Whether all of it was lit at once, as if in view.
        let relit = frame == 0 || moved.x < -64;
        let settled = last.iter().all(|&l| l == at) || relit;
        for y in 0..size.y as i32 {
            for x in 0..size.x as i32 {
                let cell = IVec2::new(x, y);
                let i = 4 * (y as u32 * size.x + x as u32) as usize;
                let seen = cell.cmpge(view.0).all() && cell.cmplt(view.1).all();
                let whole = if seen || relit { &all } else { &raw };
                let (a, b) = (&some[i..i + 3], &whole[i..i + 3]);
                // Whether the grid of `then` had it, `margin` or more in.
                let inside = |then: IVec2, margin: i32| {
                    let c = cell + at - then;
                    c.cmpge(IVec2::splat(margin)).all() && c.cmplt(size.as_ivec2() - margin).all()
                };
                if seen || settled || last.iter().all(|&l| inside(l, reach)) {
                    assert!(a == b, "frame {frame}, {cell}: {a:?}, not {b:?}");
                    kept += u32::from(!seen && !settled);
                } else if !inside(before, 0) {
                    let least = a.iter().zip(b).all(|(a, b)| *a <= b * 1.0001);
                    assert!(least, "frame {frame}, new {cell}: {a:?} over {b:?}");
                    fresh += 1;
                }
            }
        }
    }
    println!("{kept} cells held, {fresh} new");
    assert!(kept > 10_000 && fresh > 10_000, "{kept} and {fresh}");
}

/// The output's alpha says how much each cell blocks: walls and lamps
/// that are out do, lit lamps and open floor don't, and a glimmer beside a
/// bright lamp does, marked as a lamp by its sign.
#[test]
fn output_says_what_blocks() {
    let Some(gpu) = gpu() else { return };
    let mut scene = Scene::new(64);
    let lamp = |radiance: f32| Material::lamp(Vec3::splat(radiance));
    scene.fill_circle(Vec2::new(20.0, 20.0), 4.0, lamp(5.0));
    scene.fill_rect(IVec2::new(40, 10), IVec2::new(44, 50), Material::wall());
    scene.fill_circle(Vec2::new(20.0, 50.0), 3.0, lamp(0.0));
    scene.set(IVec2::new(27, 20), lamp(0.05));
    for storage in [Storage::F32, gpu.storage] {
        let engine = HrcEngine::new(&gpu.device, scene.size(), Settings::default(), storage);
        let textures = SceneTextures::new(&gpu.device, &gpu.queue, &scene, storage.scene_format());
        let output = output_texture(&gpu.device, scene.size(), storage);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let view = output.create_view(&Default::default());
        engine.encode(&mut encoder, &textures.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let texels = gpu.read_texture(&output);
        let blocks = |x: usize, y: usize| texels[(y * 64 + x) * 4 + 3];
        assert_eq!(blocks(20, 20), 0.0, "a lit lamp");
        assert_eq!(blocks(17, 20), 0.0, "a lit lamp's edge");
        assert_eq!(blocks(30, 30), 0.0, "open floor");
        assert!(blocks(41, 30) > 100.0, "a wall: {}", blocks(41, 30));
        assert!(blocks(20, 50) > 7.0, "a dead lamp: {}", blocks(20, 50));
        assert!(blocks(27, 20) < -7.0, "a glimmer: {}", blocks(27, 20));
    }
}

/// What `engine` lights `scene` with, RGBA a cell.
fn lit_by(gpu: &Headless, engine: &HrcEngine, scene: &Scene) -> Vec<f32> {
    let storage = Storage::F32;
    let textures = SceneTextures::new(&gpu.device, &gpu.queue, scene, storage.scene_format());
    let output = output_texture(&gpu.device, scene.size(), storage);
    let view = output.create_view(&Default::default());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    engine.encode(&mut encoder, &textures.inputs(), &view);
    gpu.queue.submit([encoder.finish()]);
    gpu.read_texture(&output)
}

/// The settings that keep light differently: in halves, by quadrant, and
/// with its spread.
fn kept_as() -> [Settings; 3] {
    [(false, false), (true, false), (true, true)].map(|(directional, spread)| Settings {
        directional,
        spread,
        ..Settings::default()
    })
}

/// Whichever way a beam points, it lights what's ahead by how wide a round
/// lamp looks from there, nothing beside or behind it or past a wall, and says it comes
/// from its lamp.
#[test]
fn beams_shine_as_lamps_one_way() {
    let Some(gpu) = gpu() else { return };
    let (size, at, radius) = (UVec2::splat(128), Vec2::splat(64.0), 4.0);
    let radiance = Vec3::new(4.0, 3.0, 2.0);
    let empty = Scene::with_size(size);
    let mut worst = 0.0f32;
    for settings in kept_as() {
        let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
        for i in 0..7 {
            let angle = 0.1 + i as f32 * std::f32::consts::TAU / 7.0;
            let beam = Beam {
                at,
                angle,
                radiance,
                radius,
                half_angle: 0.4,
                softness: 0.3,
                reach: 1000.0,
            };
            let ahead = Vec2::from_angle(angle);
            let mut walled = Scene::with_size(size);
            let wall = at + 30.0 * ahead;
            walled.fill_circle(wall, 5.0, Material::wall());
            engine.set_beams(vec![beam]);
            let light = lit_by(&gpu, &engine, &empty);
            let tilts = settings
                .directional
                .then(|| light_directions(&gpu, &engine));
            let blocked = lit_by(&gpu, &engine, &walled);
            for (i, cell) in light.chunks(4).enumerate() {
                let to = Vec2::new((i % 128) as f32, (i / 128) as f32) + 0.5 - at;
                let off = to.angle_to(ahead).abs();
                let what = || format!("{settings:?}, {angle}, {to}");
                // Clear of the blur, which mixes cells side by side.
                if off > 0.4 && to.length() * (off - 0.4).min(1.0).sin() > 2.0 {
                    assert!(cell[..3] == [0.0; 3], "beside, {}: {cell:?}", what());
                }
                if off < 0.2 && to.length() > 12.0 {
                    let looks = 2.0 * (radius / to.length()).asin();
                    for c in 0..3 {
                        worst = worst.max((cell[c] / (looks * radiance[c]) - 1.0).abs());
                    }
                    if let Some(tilts) = &tilts {
                        let from = tilts[i].angle_to(-to).abs();
                        assert!(from < 0.05, "from {from} off, {}", what());
                    }
                    if off * to.length() < 1.0 && to.length() > 38.0 {
                        let got = blocked[4 * i] / cell[0];
                        assert!(got < 1e-3, "{got} past a wall, {}", what());
                    }
                }
            }
        }
    }
    println!("at worst {worst} off");
    assert!(worst < 0.01, "{worst}");
}

/// Beams light a view as they do the whole grid, and light lit in turns
/// holds them once, however long it's kept and wherever the grid goes.
#[test]
fn beams_light_views_the_same() {
    let Some(gpu) = gpu() else { return };
    let size = UVec2::new(192, 128);
    let mut scene = Scene::with_size(size);
    scene.fill_rect(IVec2::new(90, 20), IVec2::new(94, 70), Material::wall());
    let beam = |at: Vec2, angle| Beam {
        at,
        angle,
        radiance: Vec3::new(9.0, 7.0, 4.0),
        radius: 2.0,
        half_angle: 0.8,
        softness: 0.5,
        reach: 150.0,
    };
    let beams = vec![
        beam(Vec2::new(40.0, 60.0), 0.2),
        beam(Vec2::new(150.0, 30.0), 2.4),
        beam(Vec2::new(100.0, 120.0), -1.5),
    ];
    let same = |a: &[f32], b: &[f32], (min, max): (IVec2, IVec2), what: &str| {
        for y in min.y..max.y {
            let row = |x: i32| (y * size.x as i32 + x) as usize * 4;
            let row = row(min.x)..row(max.x);
            // Cells out of view don't say what they block.
            let colours = |v: &[f32]| {
                let cells = v[row.clone()].chunks(4);
                cells.flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()
            };
            assert!(colours(a) == colours(b), "{what}, row {y}");
        }
    };
    for settings in kept_as() {
        let new = |blur| {
            let settings = Settings { blur, ..settings };
            let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
            engine.set_beams(beams.clone());
            engine
        };
        let mut engine = new(true);
        let whole = lit_by(&gpu, &engine, &scene);
        for min in [IVec2::new(16, 32), IVec2::new(96, 48), IVec2::new(48, 0)] {
            let view = (min, min + IVec2::new(80, 48));
            engine.set_view(&gpu.queue, Some(view), None);
            let some = lit_by(&gpu, &engine, &scene);
            same(&some, &whole, view, &format!("{settings:?}, view {min}"));
        }
        if !settings.directional {
            continue;
        }
        // In turns, all but the view isn't blurred.
        let raw = lit_by(&gpu, &new(false), &scene);
        engine.set_view(&gpu.queue, None, None);
        lit_by(&gpu, &engine, &scene);
        let view = (IVec2::new(64, 48), IVec2::new(112, 80));
        let all = size.as_ivec2();
        for frame in 0..6 {
            engine.set_view(&gpu.queue, Some(view), Some(IVec2::ZERO));
            let lit = lit_by(&gpu, &engine, &scene);
            let what = format!("{settings:?}, turn {frame}");
            same(&lit, &whole, view, &what);
            for (min, max) in [
                (IVec2::ZERO, IVec2::new(all.x, view.0.y)),
                (IVec2::new(0, view.1.y), all),
                (IVec2::new(0, view.0.y), IVec2::new(view.0.x, view.1.y)),
                (IVec2::new(view.1.x, view.0.y), IVec2::new(all.x, view.1.y)),
            ] {
                same(&lit, &raw, (min, max), &what);
            }
        }
        // The grid moves, and the beams with the world.
        let moved = IVec2::new(16, -16);
        let mut there = Scene::with_size(size);
        let to = IVec2::new(90, 20) - moved;
        there.fill_rect(to, to + IVec2::new(4, 50), Material::wall());
        let there_beams: Vec<_> = beams
            .iter()
            .map(|b| Beam {
                at: b.at - moved.as_vec2(),
                ..*b
            })
            .collect();
        let mut fresh = new(true);
        fresh.set_beams(there_beams.clone());
        let whole = lit_by(&gpu, &fresh, &there);
        engine.set_view(&gpu.queue, Some(view), Some(moved));
        engine.set_beams(there_beams);
        let lit = lit_by(&gpu, &engine, &there);
        same(&lit, &whole, view, &format!("{settings:?}, moved"));
    }
}
