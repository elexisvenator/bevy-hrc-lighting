//! Bounce light ([`Bounce`]): light carried from frame to frame off walls,
//! floors and media. These check what it should do rather than match a
//! reference: walls take on their albedo's colour and lend it to the room,
//! a wall one cell thick doesn't pass light through by glowing on its dark
//! side, fog glows only where light crosses it, the light settles, and with
//! no last frame nothing bounces.
//!
//! Every test skips, with a message, when there is no GPU adapter.

use glam::{IVec2, UVec2, Vec2, Vec3};
use hrc_lighting::gpu::textures::output_texture;
use hrc_lighting::gpu::{Background, Bounce, Headless, HrcEngine, Outputs, Painter, Storage};
use hrc_lighting::reference::hrc::{GridSettings, LightDirection};
use hrc_lighting::shapes::{Placement, Shape};
use hrc_lighting::{Aim, EdgeRing, LightMaterial, Lobes};

const SIZE: u32 = 128;

fn gpu() -> Option<Headless> {
    let gpu = Headless::new();
    match &gpu {
        Some(g) => println!("GPU: {}", g.name),
        None => eprintln!("skipping: no GPU adapter"),
    }
    gpu
}

/// A grid of `SIZE` cells of one world unit, centred on the origin, so a
/// cell's world centre is `(x − 63.5, 63.5 − y)`.
fn placement() -> Placement {
    Placement::centred(Vec2::ZERO, UVec2::splat(SIZE), 1.0)
}

/// The light after `frames` frames of `shapes`, and the emission the
/// cascade read in the last of them.
struct Lit {
    light: Vec<f32>,
    bounced: Vec<f32>,
}

impl Lit {
    fn at(&self, cell: IVec2) -> Vec3 {
        let i = (cell.y as usize * SIZE as usize + cell.x as usize) * 4;
        Vec3::from_slice(&self.light[i..i + 3])
    }

    fn emitted(&self, cell: IVec2) -> Vec3 {
        let i = (cell.y as usize * SIZE as usize + cell.x as usize) * 4;
        Vec3::from_slice(&self.bounced[i..i + 3])
    }
}

fn run(gpu: &Headless, shapes: &[Shape], bounce: Option<Bounce>, frames: usize) -> Lit {
    run_with(gpu, shapes, bounce, frames, Some(IVec2::ZERO))
}

fn run_with(
    gpu: &Headless,
    shapes: &[Shape],
    bounce: Option<Bounce>,
    frames: usize,
    previous: Option<IVec2>,
) -> Lit {
    run_viewing(gpu, shapes, bounce, frames, previous, |_| {})
}

/// `run_with`, with `set_view` called before each frame.
fn run_viewing(
    gpu: &Headless,
    shapes: &[Shape],
    bounce: Option<Bounce>,
    frames: usize,
    previous: Option<IVec2>,
    set_view: impl Fn(&mut HrcEngine),
) -> Lit {
    let settings = directional();
    run_with_settings(gpu, shapes, bounce, frames, previous, settings, set_view)
}

fn directional() -> GridSettings {
    GridSettings {
        direction: LightDirection::Mean,
        ..GridSettings::default()
    }
}

/// `run_viewing`, with `settings`.
fn run_with_settings(
    gpu: &Headless,
    shapes: &[Shape],
    bounce: Option<Bounce>,
    frames: usize,
    previous: Option<IVec2>,
    settings: GridSettings,
    set_view: impl Fn(&mut HrcEngine),
) -> Lit {
    let size = UVec2::splat(SIZE);
    let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
    engine.set_edge(&gpu.queue, &EdgeRing::dark());
    engine.set_bounce(&gpu.queue, bounce);
    let mut painter = Painter::new(&gpu.device, size);
    painter.set_aimed(&gpu.device, settings.aimed);
    let output = output_texture(&gpu.device, size, Storage::F32);
    let view = output.create_view(&Default::default());
    let mut lobes = Lobes::default();
    let in_grid: Vec<_> = shapes
        .iter()
        .map(|s| s.in_grid(&placement(), &mut lobes))
        .collect();
    engine.set_lobes(&gpu.queue, lobes.as_slice());
    for _ in 0..frames {
        set_view(&mut engine);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        painter.paint(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &placement(),
            Background::EMPTY,
            &[],
            &in_grid,
        );
        let outputs = Outputs {
            light: &view,
            direction: None,
            previous,
        };
        engine.encode_to(&mut encoder, &painter.inputs(), &outputs);
        gpu.queue.submit([encoder.finish()]);
    }
    let bounced = if bounce.is_some() {
        gpu.read_texture(engine.emission_texture())
    } else {
        Vec::new()
    };
    Lit {
        light: gpu.read_texture(&output),
        bounced,
    }
}

/// A closed room 80 cells across with walls 4 thick, grey but for the right
/// wall, which is `right`, and a white lamp in the middle.
fn room(right: Vec3) -> Vec<Shape> {
    let wall = LightMaterial::wall();
    let grey = Vec3::splat(0.5);
    let (lo, hi) = (-40.0, 40.0);
    let side = |a: Vec2, b: Vec2, albedo: Vec3| Shape::line(a, b, 4.0, wall).with_albedo(albedo);
    vec![
        side(Vec2::new(lo, hi), Vec2::new(hi, hi), grey),
        side(Vec2::new(lo, lo), Vec2::new(hi, lo), grey),
        side(Vec2::new(lo, lo), Vec2::new(lo, hi), grey),
        side(Vec2::new(hi, lo), Vec2::new(hi, hi), right),
        Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(Vec3::splat(4.0))),
    ]
}

/// The cell `x` cells right of the room's middle, on its middle row.
fn across(x: i32) -> IVec2 {
    IVec2::new(64 + x, 64)
}

/// A red wall glows red, and lends the room near it a red tint; without
/// bounce, the light is white.
#[test]
fn walls_bleed_their_colour() {
    let Some(gpu) = gpu() else { return };
    let red = Vec3::new(0.9, 0.1, 0.1);
    let plain = run(&gpu, &room(red), None, 1);
    let lit = run(&gpu, &room(red), Some(Bounce::default()), 30);

    // The red wall's face (x = +38, the cell next to its inside edge) emits
    // red. The grey wall's opposite face reflects the room's light, which
    // the red wall has tinted, so it's reddish too, but less so.
    let red_face = lit.emitted(across(38));
    let grey_face = lit.emitted(across(-39));
    println!("red face emits {red_face}, grey face {grey_face}");
    assert!(red_face.x > 5.0 * red_face.y, "red face {red_face}");
    assert!(grey_face.y > 0.0);
    assert!(grey_face.x / grey_face.y < red_face.x / red_face.y);

    // Near the red wall the light leans red, more than near the grey one.
    let near_red = lit.at(across(34));
    let near_grey = lit.at(across(-34));
    let tint = |c: Vec3| c.x / c.y;
    println!(
        "near red {near_red} (plain {}), near grey {near_grey}",
        plain.at(across(34))
    );
    assert!((tint(plain.at(across(34))) - 1.0).abs() < 1e-4);
    assert!(tint(near_red) > 1.05, "near the red wall: {near_red}");
    assert!(tint(near_red) > tint(near_grey));
    // And bounce adds light.
    assert!(near_grey.y > plain.at(across(-34)).y);
}

/// After a few dozen frames the light stops changing: each bounce gives
/// back less than it got.
#[test]
fn bounce_settles() {
    let Some(gpu) = gpu() else { return };
    let shapes = room(Vec3::splat(0.8));
    let bounce = Some(Bounce::default());
    let a = run(&gpu, &shapes, bounce, 40);
    let b = run(&gpu, &shapes, bounce, 41);
    let mut worst = 0.0f32;
    for y in 8..120 {
        for x in 8..120 {
            let cell = IVec2::new(x, y);
            let (p, q) = (a.at(cell), b.at(cell));
            worst = worst.max((p - q).abs().max_element() / p.max_element().max(1e-3));
        }
    }
    println!("frame 40 to 41 changes by at most {worst:.2e}");
    assert!(worst < 1e-3, "still changing by {worst}");
}

/// Nor does it grow for ever with no direction to go by, even between white
/// walls close together. It's about as bright as with one.
#[test]
fn bounce_settles_without_a_direction() {
    let Some(gpu) = gpu() else { return };
    let wall = |x: f32| {
        let (a, b) = (Vec2::new(x, -60.0), Vec2::new(x, 60.0));
        Shape::line(a, b, 4.0, LightMaterial::wall()).with_albedo(Vec3::splat(0.8))
    };
    let lamp = LightMaterial::lamp(Vec3::splat(4.0));
    let shapes = [wall(-10.0), wall(10.0), Shape::disc(Vec2::ZERO, 2.0, lamp)];
    let light = |settings, frames| {
        let (bounce, still) = (Some(Bounce::default()), Some(IVec2::ZERO));
        let lit = run_with_settings(&gpu, &shapes, bounce, frames, still, settings, |_| {});
        lit.at(across(5)).x
    };
    let (a, b) = (
        light(GridSettings::default(), 60),
        light(GridSettings::default(), 120),
    );
    let with = light(directional(), 60);
    println!("{a} after 60 frames, {b} after 120, {with} with a direction");
    assert!((a - b).abs() < 1e-3 * a, "{a} then {b}");
    assert!((0.6..1.4).contains(&(b / with)), "{b} against {with}");
}

/// A wall one cell thick with a lamp on one side: bounce mustn't light the
/// other side by making the wall glow there.
#[test]
fn thin_walls_dont_leak() {
    let Some(gpu) = gpu() else { return };
    let wall = LightMaterial::wall();
    let shapes = vec![
        Shape::line(Vec2::new(0.0, -50.0), Vec2::new(0.0, 50.0), 1.0, wall)
            .at_least(1.0)
            .with_albedo(Vec3::ONE),
        Shape::disc(
            Vec2::new(-10.0, 0.0),
            2.0,
            LightMaterial::lamp(Vec3::splat(4.0)),
        ),
    ];
    let plain = run(&gpu, &shapes, None, 1);
    let lit = run(&gpu, &shapes, Some(Bounce::default()), 20);
    let behind = across(8);
    println!(
        "behind the wall: {} with bounce, {} without",
        lit.at(behind),
        plain.at(behind)
    );
    assert!(lit.at(behind).max_element() <= plain.at(behind).max_element() + 1e-4);
}

/// Fog glows where it's lit, as its scattering times the light over 2π, and
/// nothing else in open floor does. (To within a percent: a disc's material
/// is scaled a little so its cells add up to its true area.)
#[test]
fn fog_glows_where_lit() {
    let Some(gpu) = gpu() else { return };
    let haze = LightMaterial::medium(Vec3::splat(0.9));
    let sigma = -(0.9f32.ln());
    let shapes = vec![
        Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(Vec3::splat(4.0))),
        Shape::disc(Vec2::new(20.0, 0.0), 6.0, haze).with_scatter(sigma),
    ];
    let lit = run(&gpu, &shapes, Some(Bounce::default()), 1);
    let fog = across(20);
    let floor = across(-20);
    // One frame: the emission is from the light before it, which is none.
    assert_eq!(lit.emitted(fog), Vec3::ZERO);
    let lit = run(&gpu, &shapes, Some(Bounce::default()), 2);
    let want = sigma * run(&gpu, &shapes, None, 1).at(fog) / std::f32::consts::TAU;
    println!(
        "fog emits {} (want {want}), floor {}",
        lit.emitted(fog),
        lit.emitted(floor)
    );
    assert!((lit.emitted(fog) - want).abs().max_element() < 1e-2 * want.max_element());
    assert_eq!(lit.emitted(floor), Vec3::ZERO);
}

/// Fog with an albedo scatters light in its hue, as much of its brightest
/// channel as fog with none does, and shades what's behind it no differently.
#[test]
fn coloured_fog_tints_what_it_scatters() {
    let Some(gpu) = gpu() else { return };
    let haze = LightMaterial::medium(Vec3::splat(0.9));
    let lamp = Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(Vec3::splat(4.0)));
    let fog = Shape::disc(Vec2::new(20.0, 0.0), 6.0, haze).with_scatter(-(0.9f32.ln()));
    let blue = fog.with_albedo(Vec3::new(0.1, 0.2, 0.4));
    let run = |fog, bounce, frames| run(&gpu, &[lamp, fog], bounce, frames);
    // The lamp itself reflects a little, as walls do.
    let bounce = Some(Bounce {
        walls: 0.0,
        ..Bounce::default()
    });
    let (grey, blue_fog) = (run(fog, bounce, 2), run(blue, bounce, 2));
    let cell = across(20);
    let (white, tinted) = (grey.emitted(cell), blue_fog.emitted(cell));
    println!("grey fog emits {white}, blue {tinted}");
    assert!(white.min_element() > 0.0);
    let want = white * Vec3::new(0.25, 0.5, 1.0);
    assert!((tinted - want).abs().max_element() < 1e-3 * want.max_element());
    // Back beside the lamp, on the fog's side and the other.
    for cell in [across(10), across(-20)] {
        let more = |lit: &Lit| lit.at(cell) - run(fog, None, 1).at(cell);
        let (white, tinted) = (more(&grey), more(&blue_fog));
        assert!(tinted.x < 0.5 * tinted.z, "{cell}: {tinted}");
        assert!((tinted.z / white.z - 1.0).abs() < 0.02, "{white} {tinted}");
    }
    let shade = |fog| run(fog, None, 1).at(across(40));
    assert_eq!(shade(fog), shade(blue));
}

/// Light that shines one way comes back off a wall or out of fog going every
/// way, so it reaches what the lamp itself doesn't.
#[test]
fn aimed_light_bounces_all_round() {
    let Some(gpu) = gpu() else { return };
    let mut shapes = room(Vec3::new(0.9, 0.1, 0.1));
    let lamp = shapes.pop().expect("the room's lamp");
    shapes.push(lamp.aimed(Aim::default()));
    let haze = LightMaterial::medium(Vec3::splat(0.9));
    shapes.push(Shape::disc(Vec2::new(20.0, 0.0), 6.0, haze).with_scatter(-(0.9f32.ln())));
    let settings = GridSettings {
        aimed: true,
        ..directional()
    };
    let run = |bounce, frames| {
        let previous = Some(IVec2::ZERO);
        run_with_settings(&gpu, &shapes, bounce, frames, previous, settings, |_| {})
    };
    let ahead = across(30);
    let behind = across(-20);
    // Beside the fog, and out of the lamp's light.
    let beside = across(20) - IVec2::new(0, 24);

    let plain = run(None, 1);
    let brightest = plain.at(ahead).max_element();
    assert!(brightest > 0.1, "ahead: {}", plain.at(ahead));
    for dark in [behind, beside] {
        let light = plain.at(dark).max_element();
        assert!(light < 1e-3 * brightest, "{dark}: {light} of {brightest}");
    }

    // Fog's glow alone, white from a white lamp.
    let fog = Bounce {
        walls: 0.0,
        ..Bounce::default()
    };
    let glow = run(Some(fog), 2).at(beside);
    println!("ahead {brightest}, beside the fog {glow}");
    assert!(glow.min_element() > 1e-3 * brightest, "{glow}");
    assert!((glow.x / glow.y - 1.0).abs() < 1e-3, "{glow}");

    // And the red wall's.
    let lit = run(Some(Bounce::default()), 20).at(behind);
    println!("behind the lamp {lit}");
    assert!(lit.x > 1e-2 * brightest && lit.x > 2.0 * lit.y, "{lit}");
}

/// The direction texture's channels are where light comes from: `.x` from
/// `+x`, `.y` from `+y` (down the grid), `.z` from `−x`, `.w` from `−y`.
#[test]
fn direction_says_where_light_comes_from() {
    let Some(gpu) = gpu() else { return };
    let size = UVec2::splat(SIZE);
    let settings = GridSettings {
        direction: LightDirection::Mean,
        ..GridSettings::default()
    };
    let engine = HrcEngine::new(&gpu.device, size, settings, Storage::F32);
    engine.set_edge(&gpu.queue, &EdgeRing::dark());
    let mut painter = Painter::new(&gpu.device, size);
    let output = output_texture(&gpu.device, size, Storage::F32);
    let view = output.create_view(&Default::default());
    // A lamp right of the middle in the world (+x), and one above it (world
    // +y, grid −y).
    for (lamp, want) in [(Vec2::new(20.0, 0.0), 0), (Vec2::new(0.0, 20.0), 3)] {
        let shapes = [Shape::disc(lamp, 2.0, LightMaterial::lamp(Vec3::ONE))
            .in_grid(&placement(), &mut Lobes::default())];
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        painter.paint(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &placement(),
            Background::EMPTY,
            &[],
            &shapes,
        );
        engine.encode(&mut encoder, &painter.inputs(), &view);
        gpu.queue.submit([encoder.finish()]);
        let wedges = gpu.read_directions(engine.direction_texture());
        let here = wedges[64 * SIZE as usize + 64];
        let all: Vec3 = here.iter().sum();
        println!("lamp at {lamp}: light {here:?}");
        assert!(here[want].x > 0.9 * all.x, "lamp at {lamp}: {here:?}");
    }
}

/// A wall reflects the light that falls on it, not what passes it by: with
/// a blue lamp facing a wall and a green one shining along it, the wall
/// bounces blue, as much as with the blue lamp alone.
#[test]
fn walls_reflect_only_what_hits_them() {
    let Some(gpu) = gpu() else { return };
    let lamp = |at: Vec2, colour: Vec3| {
        Shape::disc(at, 2.0, LightMaterial::lamp(4.0 * colour)).with_albedo(Vec3::ZERO)
    };
    let wall = Shape::line(
        Vec2::new(32.0, -4.0),
        Vec2::new(32.0, 4.0),
        4.0,
        LightMaterial::wall(),
    )
    .with_albedo(Vec3::ONE);
    let blue = lamp(Vec2::new(0.0, 0.0), Vec3::Z);
    let green = lamp(Vec2::new(27.0, 34.0), Vec3::Y);
    // The wall's left face, and one frame's bounce.
    let face = IVec2::new(64 + 30, 64);
    let alone = run(&gpu, &[wall, blue], Some(Bounce::default()), 2).emitted(face);
    let both = run(&gpu, &[wall, blue, green], Some(Bounce::default()), 2);
    let beside = both.at(face - IVec2::X);
    let lit = both.emitted(face);
    println!("light beside the wall {beside}; bounced {lit}, {alone} without green");
    assert!(beside.y > 0.25 * beside.z, "little green passes: {beside}");
    assert!(alone.z > 0.0);
    assert!(lit.y < 0.05 * lit.z, "bounced {lit}");
    assert!((lit.z / alone.z - 1.0).abs() < 0.02, "{lit}, not {alone}");
}

/// Once settled, bounce light holds still: rounding in what's carried from
/// frame to frame doesn't make it flicker.
#[test]
fn settled_bounce_light_holds_still() {
    let Some(gpu) = gpu() else { return };
    let mut shapes = room(Vec3::new(0.9, 0.1, 0.1));
    // Dim blue in with the white: a channel small beside the others.
    shapes.push(Shape::disc(
        Vec2::new(20.0, 25.0),
        2.0,
        LightMaterial::lamp(Vec3::new(0.02, 0.05, 0.3)),
    ));
    let frames: Vec<Lit> = (60..64)
        .map(|n| run(&gpu, &shapes, Some(Bounce::default()), n))
        .collect();
    let mut worst = 0.0f32;
    for pair in frames.windows(2) {
        for y in 28..100 {
            for x in 28..100 {
                let (a, b) = (pair[0].at(IVec2::new(x, y)), pair[1].at(IVec2::new(x, y)));
                if a.min_element() > 1e-3 {
                    worst = worst.max(((b - a).abs() / a).max_element());
                }
            }
        }
    }
    println!(
        "settled light changes by at most {:.3}% a frame",
        worst * 100.0
    );
    assert!(worst < 2e-3, "{worst}");
}

/// Lighting a corner of the room, and the rest from one quadrant a frame in
/// turn, settles to the light that all of them every frame do: blurred in the
/// view and not out of it, so what bounces off the walls differs a little. The
/// corner alone lacks the other walls' bounce.
#[test]
fn turns_settle_to_the_whole_light() {
    let Some(gpu) = gpu() else { return };
    let shapes = room(Vec3::new(0.9, 0.1, 0.1));
    let bounce = Some(Bounce::default());
    let view = Some((IVec2::splat(32), IVec2::splat(64)));
    let still = Some(IVec2::ZERO);
    let whole = run(&gpu, &shapes, bounce, 60);
    let unblurred = GridSettings {
        blur: false,
        ..directional()
    };
    let raw = run_with_settings(&gpu, &shapes, bounce, 60, still, unblurred, |_| {});
    let turns = run_viewing(&gpu, &shapes, bounce, 160, still, |engine| {
        engine.set_view(&gpu.queue, view, Some(IVec2::ZERO));
    });
    let alone = run_viewing(&gpu, &shapes, bounce, 60, still, |engine| {
        engine.set_view(&gpu.queue, view, None);
    });
    let worst = |lit: &Lit, in_view: bool| {
        let mut worst = 0.0f32;
        let side = SIZE as i32;
        for cell in (0..side * side).map(|i| IVec2::new(i % side, i / side)) {
            let seen = cell.cmpge(IVec2::splat(32)).all() && cell.cmplt(IVec2::splat(64)).all();
            if seen == in_view {
                let want = if seen { &whole } else { &raw };
                let (a, b) = (want.at(cell), lit.at(cell));
                worst = worst.max((a - b).abs().max_element() / a.max_element().max(1e-3));
            }
        }
        worst
    };
    let (seen, rest) = (worst(&turns, true), worst(&turns, false));
    let alone = worst(&alone, true);
    println!("in turns, off by at most {seen:.2e} in view and {rest:.2e} out of it");
    println!("with only the view, {alone:.2e}");
    assert!(seen < 1e-2, "{seen}");
    assert!(rest < 1e-2, "{rest}");
    assert!(alone > 0.1, "{alone}");
}

/// Without a last frame (the grid jumped), nothing bounces.
#[test]
fn no_last_frame_no_bounce() {
    let Some(gpu) = gpu() else { return };
    let shapes = room(Vec3::ONE);
    let plain = run(&gpu, &shapes, None, 1);
    let lit = run_with(&gpu, &shapes, Some(Bounce::default()), 5, None);
    assert_eq!(plain.light, lit.light);
}
