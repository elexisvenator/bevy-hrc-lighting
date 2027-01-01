//! Drawing a grid's scene inputs on the GPU ([`Painter`]) against the CPU
//! ([`Painting`]): every cell's emission, absorption and openness, for
//! shapes and layers at several placements and cell sizes. The GPU draws
//! into half floats, so values agree to their rounding (about 1e-3 of the
//! value). Then the engine lights the GPU's drawing and the CPU reference
//! lights the CPU's, and the light agrees as closely as half-float scene
//! textures allow.
//!
//! Every test skips, with a message, when there is no GPU adapter.

use glam::{Affine2, IVec2, UVec2, Vec2, Vec3};
use hrc_lighting::gpu::paint::FORMAT;
use hrc_lighting::gpu::textures::{fluence_from_rgba, output_texture};
use hrc_lighting::gpu::{Background, GpuLayer, Headless, HrcEngine, Painter, Storage};
use hrc_lighting::reference::hrc::{self, GridSettings};
use hrc_lighting::shapes::{Layer, Painting, Placement, Shape, over_rect};
use hrc_lighting::{Aim, EdgeRing, LightMaterial, Lobe, Lobes, Tag};
use wgpu::util::{DeviceExt, TextureDataOrder};

fn gpu() -> Option<Headless> {
    let gpu = Headless::new();
    match &gpu {
        Some(g) => println!("GPU: {}", g.name),
        None => eprintln!("skipping: no GPU adapter"),
    }
    gpu
}

/// A small building in the open, in world units around the origin: a hull of
/// two triangles closing open space, walls a quarter unit thick (drawn at
/// least a cell wide), a window, lamps big and small, a strip light, and a
/// cloud of smoke as a layer. And rectangles: a square lamp, a thin wall, a
/// pane of glass squashed askew, and a polygon of haze with a dent.
fn building() -> (Vec<Shape>, Layer) {
    let (a, b, c, d) = (
        Vec2::new(-11.3, 7.1),
        Vec2::new(12.6, 7.1),
        Vec2::new(12.6, -6.9),
        Vec2::new(-11.3, -6.9),
    );
    let wall = LightMaterial::wall();
    let mut shapes = vec![
        Shape::triangle([a, b, c], LightMaterial::EMPTY).with_open(-1.0),
        Shape::triangle([a, c, d], LightMaterial::EMPTY).with_open(-1.0),
    ];
    for (from, to) in [
        (a, b),
        (b, c),
        (c, d),
        (d, a),
        (Vec2::new(0.4, 7.1), Vec2::new(0.4, -2.0)),
    ] {
        shapes.push(Shape::line(from, to, 0.25, wall).at_least(1.0));
    }
    shapes.push(Shape::line(
        Vec2::new(12.6, 2.0),
        Vec2::new(12.6, -2.5),
        0.4,
        LightMaterial::medium(Vec3::new(0.9, 0.95, 0.8)),
    ));
    shapes.push(
        Shape::disc(
            Vec2::new(-6.2, 3.3),
            1.3,
            LightMaterial::lamp(Vec3::new(4.0, 3.0, 2.0)),
        )
        .aimed(Aim {
            half_angle: 0.5,
            softness: 0.4,
            angle: -0.6,
        }),
    );
    // Over the edge of the last, so some cells are its instead.
    shapes.push(
        Shape::triangle(
            [
                Vec2::new(-7.0, 1.0),
                Vec2::new(-5.0, 1.0),
                Vec2::new(-6.0, 2.6),
            ],
            LightMaterial::lamp(Vec3::new(1.0, 1.0, 5.0)),
        )
        .aimed(Aim {
            half_angle: 1.5,
            softness: 1.0,
            angle: 3.9,
        }),
    );
    shapes.push(Shape::disc(
        Vec2::new(6.07, -3.81),
        0.12,
        LightMaterial::glow(Vec3::new(40.0, 60.0, 90.0)),
    ));
    shapes.push(Shape::line(
        Vec2::new(-9.5, -5.5),
        Vec2::new(-2.2, -4.1),
        0.08,
        LightMaterial::glow(Vec3::new(0.0, 20.0, 5.0)),
    ));
    let glass = LightMaterial::medium(Vec3::new(0.5, 0.7, 0.9));
    let turned = |shape: Shape, x, y, angle| {
        shape.transformed(Affine2::from_angle_translation(angle, Vec2::new(x, y)))
    };
    shapes.extend([
        turned(
            Shape::rect(
                Vec2::ZERO,
                Vec2::new(1.7, 1.1),
                LightMaterial::lamp(Vec3::new(3.0, 5.0, 2.0)),
            )
            .aimed(Aim {
                half_angle: 0.3,
                softness: 0.0,
                angle: 0.2,
            }),
            8.4,
            4.2,
            0.5,
        ),
        turned(
            Shape::rect(Vec2::ZERO, Vec2::new(5.0, 0.2), wall),
            5.2,
            -5.4,
            -0.3,
        ),
        turned(
            Shape::rect(
                Vec2::ZERO,
                Vec2::new(0.3, 0.2),
                LightMaterial::lamp(Vec3::splat(6.0)),
            ),
            -4.0,
            -3.1,
            0.0,
        ),
        turned(
            Shape::rect(Vec2::ZERO, Vec2::new(2.0, 1.5), glass),
            0.0,
            0.0,
            0.7,
        )
        .transformed(Affine2::from_scale_angle_translation(
            Vec2::new(1.6, 0.5),
            0.0,
            Vec2::new(-8.0, -2.0),
        )),
    ]);
    let dented = [
        (-4.0, 6.0),
        (-1.0, 6.0),
        (-1.0, 3.0),
        (-2.5, 4.5),
        (-4.0, 3.0),
    ];
    shapes.extend(Shape::polygon(&dented.map(Vec2::from), glass));
    // Lamps that move, whose edges fade: a torch, and a strip light.
    shapes.push(
        Shape::disc(
            Vec2::new(3.3, 4.4),
            0.4,
            LightMaterial::lamp(Vec3::new(9.0, 8.0, 7.0)),
        )
        .aimed(Aim {
            half_angle: 0.8,
            softness: 0.2,
            angle: 2.0,
        })
        .steady(),
    );
    shapes.push(
        Shape::line(
            Vec2::new(-3.1, -1.2),
            Vec2::new(-1.4, 0.3),
            1.2,
            LightMaterial::lamp(Vec3::new(1.0, 2.0, 3.0)),
        )
        .steady(),
    );
    // And a torch that touches a wall, which hides some of its light.
    shapes.push(
        Shape::disc(
            Vec2::new(1.1, 1.7),
            0.4,
            LightMaterial::lamp(Vec3::new(5.0, 6.0, 9.0)),
        )
        .aimed(Aim {
            half_angle: 2.5,
            softness: 0.5,
            angle: 0.5,
        })
        .steady(),
    );
    let mut smoke = Painting::new(UVec2::new(8, 6), LightMaterial::EMPTY, 0.0);
    for y in 0..6 {
        for x in 0..8 {
            let thick = 0.05 * (x + y) as f32;
            smoke.set(
                IVec2::new(x, y),
                LightMaterial {
                    emission: Vec3::new(0.02, 0.0, 0.0) * x as f32,
                    absorption: Vec3::splat(thick),
                },
                0.0,
            );
        }
    }
    let layer = Layer {
        texels: smoke,
        over: over_rect(Vec2::new(2.0, -5.0), Vec2::new(10.0, 6.5)),
    };
    (shapes, layer)
}

/// Placements: cells of 1 and of ½ unit, off the world's grid lines, and
/// an oblong grid.
fn placements() -> Vec<(UVec2, Placement)> {
    vec![
        (
            UVec2::splat(32),
            Placement::centred(Vec2::new(0.3, -0.2), UVec2::splat(32), 1.0),
        ),
        (
            UVec2::splat(64),
            Placement::centred(Vec2::new(0.13, 0.41), UVec2::splat(64), 0.5),
        ),
        (
            UVec2::new(64, 32),
            Placement::centred(Vec2::new(-0.6, 0.0), UVec2::new(64, 32), 0.75),
        ),
    ]
}

/// The layer's texels as GPU textures.
fn layer_textures(gpu: &Headless, layer: &Layer) -> (wgpu::Texture, wgpu::Texture) {
    let size = layer.texels.size();
    let upload = |label, values: Vec<f32>| {
        let data: Vec<u8> = values
            .into_iter()
            .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
            .collect();
        gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            &data,
        )
    };
    let t = &layer.texels;
    let emission = t
        .emission()
        .iter()
        .flat_map(|e| [e.x, e.y, e.z, 0.0])
        .collect();
    let absorption = t
        .absorption()
        .iter()
        .zip(t.openness())
        .flat_map(|(a, &o)| [a.x, a.y, a.z, o])
        .collect();
    (
        upload("layer emission", emission),
        upload("layer absorption", absorption),
    )
}

/// How many lobes there are before the building's.
const OTHER_LOBES: u8 = 199;

/// Draws the building at `placement` on the GPU, and the same on the CPU.
fn paint_both(
    gpu: &Headless,
    size: UVec2,
    placement: &Placement,
    turn: Affine2,
) -> (Painter, Painting, Lobes) {
    let (shapes, mut layer) = building();
    layer.over = turn * layer.over;
    // The shapes' come after a lot of others.
    let mut lobes = Lobes::default();
    for i in 0..OTHER_LOBES {
        lobes.place(Lobe {
            half_angle: 1.0 + 0.01 * f32::from(i),
            softness: 0.123,
        });
    }
    let in_grid: Vec<_> = shapes
        .iter()
        .map(|s| s.in_grid(placement, &mut lobes))
        .collect();

    let mut cpu = Painting::new(size, LightMaterial::EMPTY, 1.0);
    cpu.draw_layer(&layer, placement);
    cpu.draw_shapes(&in_grid);

    let (emission, absorption) = layer_textures(gpu, &layer);
    let (ev, av) = (
        emission.create_view(&Default::default()),
        absorption.create_view(&Default::default()),
    );
    let mut painter = Painter::new(&gpu.device, size);
    painter.set_aimed(&gpu.device, true);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    painter.paint(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        placement,
        Background::SPACE,
        &[GpuLayer {
            emission: &ev,
            absorption: &av,
            surface: None,
            size: layer.texels.size(),
            over: layer.over,
        }],
        &in_grid,
    );
    gpu.queue.submit([encoder.finish()]);
    (painter, cpu, lobes)
}

#[test]
fn gpu_paints_what_the_cpu_does() {
    let Some(gpu) = gpu() else { return };
    let mut worst: f32 = 0.0;
    let turns = [
        Affine2::IDENTITY,
        Affine2::from_angle(0.4),
        Affine2::from_angle(-2.0) * Affine2::from_scale(Vec2::new(-0.6, 1.3)),
        Affine2::from_angle(std::f32::consts::FRAC_PI_2),
        Affine2::from_scale(Vec2::new(1.0, 0.4)) * Affine2::from_angle(0.8),
    ];
    for ((size, placement), turn) in placements()
        .into_iter()
        .flat_map(|at| turns.map(|turn| (at, turn)))
    {
        let (painter, cpu, _) = paint_both(&gpu, size, &placement, turn);
        let emission = gpu.read_texture(painter.emission());
        let absorption = gpu.read_texture(painter.absorption());
        let tags = gpu.read_tags(painter.tags().expect("drawn"));
        let wanted: Vec<u32> = cpu.tags().iter().map(|tag| tag.bits()).collect();
        assert_eq!(tags, wanted, "{size} at {placement:?}");
        for lobe in [OTHER_LOBES, OTHER_LOBES + 1] {
            let of_lobe = |tag: &&Tag| tag.is_aimed() && tag.lobe() == lobe;
            assert!(cpu.tags().iter().filter(of_lobe).count() > 1, "{lobe}");
        }
        let mut covered = 0;
        for y in 0..size.y as i32 {
            for x in 0..size.x as i32 {
                let cell = IVec2::new(x, y);
                let i = (y as u32 * size.x + x as u32) as usize * 4;
                let (m, open) = cpu.get(cell);
                let pairs = [
                    (m.emission.x, emission[i]),
                    (m.emission.y, emission[i + 1]),
                    (m.emission.z, emission[i + 2]),
                    (m.absorption.x, absorption[i]),
                    (m.absorption.y, absorption[i + 1]),
                    (m.absorption.z, absorption[i + 2]),
                    (open, absorption[i + 3]),
                ];
                for (c, g) in pairs {
                    // Half floats keep 11 significant bits.
                    let error = (c - g).abs() / c.abs().max(1.0);
                    worst = worst.max(error);
                    assert!(
                        error < 2e-3,
                        "{size} at {placement:?}, {turn:?}: cell {cell}: CPU {c}, GPU {g}"
                    );
                }
                covered += i32::from(m.emission.length() > 0.0);
            }
        }
        assert!(covered > 50, "only {covered} cells glow");
    }
    println!("worst error {worst:.2e}");
}

/// The engine lights the GPU's drawing as the CPU reference lights the
/// CPU's.
#[test]
fn painted_building_lights_like_the_cpu() {
    let Some(gpu) = gpu() else { return };
    let ring = EdgeRing::from_fn(64, |a| Vec3::new(0.5, 0.4, 0.3) * a.cos().max(0.0));
    let mut worst: f32 = 0.0;
    for (size, placement) in placements() {
        let turn = Affine2::from_angle(0.4);
        let (painter, cpu, lobes) = paint_both(&gpu, size, &placement, turn);
        let mut scene = cpu.scene();
        scene.set_lobes(lobes.as_slice().to_vec());
        let output = output_texture(&gpu.device, size, Storage::F32);
        let view = output.create_view(&Default::default());
        let engine = HrcEngine::new(
            &gpu.device,
            size,
            GridSettings {
                aimed: true,
                ..GridSettings::default()
            },
            Storage::F32,
        );
        engine.set_edge(&gpu.queue, &ring);
        engine.set_lobes(&gpu.queue, scene.lobes());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        engine.encode(&mut encoder, &painter.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let g = fluence_from_rgba(size, &gpu.read_texture(&output));
        let c = hrc::fluence(&scene, &ring);
        let rmse = hrc_lighting::debug::display_rmse(&c, &g, 1.0);
        worst = worst.max(rmse);
        assert!(rmse < 1e-3, "{size}: display RMSE {rmse}");
    }
    println!("display RMSE up to {worst:.2e}");
}

/// A cell that a layer's wall and floor share takes the wall's colour for
/// bounce light: only walls bounce it. A cell with no wall in it keeps the
/// layer's colour, for walls drawn over it with none of their own.
#[test]
fn walls_colour_the_cells_they_share_with_floor() {
    let Some(gpu) = gpu() else { return };
    // Cells of two texels: the left cell half wall, the right all floor.
    let texture = |label, texels: [[f32; 4]; 4]| {
        let data: Vec<u8> = texels
            .into_iter()
            .chain(texels)
            .flatten()
            .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
            .collect();
        let texture = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 4,
                    height: 2,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            &data,
        );
        texture.create_view(&Default::default())
    };
    let none = [0.0; 4];
    let wall = LightMaterial::wall().absorption.extend(0.0).to_array();
    let (dark, pale) = ([0.05, 0.05, 0.05, 1.0], [0.8, 0.8, 0.8, 1.0]);
    let emission = texture("layer emission", [none; 4]);
    let absorption = texture("layer absorption", [wall, none, none, none]);
    let surface = texture("layer surface", [dark, pale, pale, pale]);

    let size = UVec2::splat(16);
    let placement = Placement::centred(Vec2::ZERO, size, 2.0);
    let mut painter = Painter::new(&gpu.device, size);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    painter.paint(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        &placement,
        Background::EMPTY,
        &[GpuLayer {
            emission: &emission,
            absorption: &absorption,
            surface: Some(&surface),
            size: UVec2::new(4, 2),
            over: over_rect(Vec2::ZERO, Vec2::new(4.0, 2.0)),
        }],
        &[],
    );
    gpu.queue.submit([encoder.finish()]);
    let painted = gpu.read_texture(painter.surface().expect("on from the start"));
    let albedo = |x: usize| {
        let i = (7 * 16 + x) * 4;
        painted[i] / painted[i + 3]
    };
    assert!((albedo(8) - 0.05).abs() < 0.005, "shared {}", albedo(8));
    assert!((albedo(9) - 0.8).abs() < 0.005, "floor {}", albedo(9));
}
