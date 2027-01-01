//! The Bevy plugin end to end, with no window: a white sprite under a lit
//! camera, rendered to an image and read back. Checks that the grid lines
//! up with the camera (row 0 at the top), that light is fluence / 2π, that
//! walls block it and that lamps glow. Also that a crossfade mixes two grids'
//! light, that grids follow a camera and that a light mask lights only its
//! pixels. Skipped when there is no GPU.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Hdr, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::error_handler::{RenderErrorHandler, RenderErrorPolicy};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::TextureFormat;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderGraph};
use bevy::render::texture::GpuImage;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::render::{RenderApp, RenderPlugin};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_hrc_lighting::{
    Aim, Background, GlowImage, GridLighting, LightCanvas, LightDirection, LightFollow,
    LightFollowGrids, LightGrid, LightMask, LightShape, LightShapes, LightSun, LightView,
    LightingPlugin, LightingSystems, Painting, RadianceCascades2d, Shading,
};
use hrc_lighting::gpu::{Headless, wgpu};
use hrc_lighting::shapes::Shape;
use hrc_lighting::{Bounce, EdgeRing, LightMaterial};

const SIZE: u32 = 64;

/// `side` cells each way of nothing.
fn empty(side: u32) -> Painting {
    Painting::new(UVec2::splat(side), LightMaterial::EMPTY, 0.0)
}

/// Renders `scene` lit from `edge`, one pixel per cell, centred in a
/// `SIZE` × `SIZE` view, and returns each pixel's linear red, row 0 at the
/// top. `None` without a GPU.
fn render(scene: Painting, edge: EdgeRing) -> Option<Vec<Vec<f32>>> {
    render_with(scene, edge, None, LightView::Lit, &[])
}

/// [`render`], with a glow image made from `glow` (any size), a view, and
/// shapes on entities placed by their transforms.
fn render_with(
    scene: Painting,
    edge: EdgeRing,
    glow: Option<&Painting>,
    view: LightView,
    shapes: &[(Shape, Transform)],
) -> Option<Vec<Vec<f32>>> {
    let (_gpu, mut app, target) = lit_app()?;
    let world = app.world_mut();
    let mut images = world.resource_mut::<Assets<Image>>();
    // The scene as a canvas over the grid, a texel a cell.
    let extent = scene.size().as_vec2();
    let canvas = LightCanvas::from_painting(&scene, extent, &mut images);
    let mut grid = LightGrid::new(scene.size(), 1.0);
    grid.lighting.edge = edge;
    grid.lighting.glow_image =
        glow.map(|g| GlowImage::from_painting(g, -extent / 2.0, extent / 2.0, &mut images));
    world.spawn(canvas);
    for &(shape, transform) in shapes {
        world.spawn((LightShape(shape), transform));
    }
    let grid = world.spawn(grid).id();
    spawn_camera(
        world,
        &target,
        RadianceCascades2d {
            view,
            ..RadianceCascades2d::new(grid)
        },
    );
    Some(capture(&mut app, &target))
}

/// An app with the plugin and no window, ready to step with `update`, and
/// a `SIZE` × `SIZE` image to render into. `None` without a GPU.
///
/// Hold the guard until the app is gone, so there's one app at a time: side
/// by side, these have hung in the GPU driver as one app's threads ended.
fn lit_app() -> Option<(MutexGuard<'static, ()>, App, Handle<Image>)> {
    lit_app_with(|_| {})
}

/// [`lit_app`], with what `add` adds before it starts: the render world can't be
/// reached once it has.
fn lit_app_with(
    add: impl FnOnce(&mut App),
) -> Option<(MutexGuard<'static, ()>, App, Handle<Image>)> {
    static GPU: Mutex<()> = Mutex::new(());
    let gpu = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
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
                // Pipelines ready on the frame that asks for them.
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>(),
        LightingPlugin,
    ))
    .insert_resource(ClearColor(Color::BLACK));
    add(&mut app);
    // `App::run` does these; stepping by hand with `update` doesn't. The
    // renderer starts in `finish`.
    app.finish();
    app.cleanup();
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    Some((gpu, app, target))
}

/// A white sprite filling the view, and a camera lit by `lit` rendering
/// into `target`.
fn spawn_camera(world: &mut World, target: &Handle<Image>, lit: impl Bundle) -> Entity {
    world.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(SIZE as f32)));
    world
        .spawn((
            Camera2d,
            RenderTarget::Image(target.clone().into()),
            // Keep values linear; the default tonemapper needs extra features.
            Tonemapping::None,
            lit,
        ))
        .id()
}

/// Steps `app` until a screenshot of `target` comes back, and returns each
/// pixel's linear red, row 0 at the top.
fn capture(app: &mut App, target: &Handle<Image>) -> Vec<Vec<f32>> {
    let captured: Arc<Mutex<Option<Image>>> = Arc::default();
    // By the clock, not by frames: the picture comes back in the GPU's own
    // time, however quick frames are. From when it's asked for: before that,
    // new shaders compile, for as long as that takes.
    let mut started = Instant::now();
    for frame in 0.. {
        app.update();
        if frame == 20 {
            started = Instant::now();
            let captured = captured.clone();
            app.world_mut()
                .spawn(Screenshot::image(target.clone()))
                .observe(move |shot: On<ScreenshotCaptured>| {
                    *captured.lock().unwrap() = Some(shot.image.clone());
                });
        }
        if captured.lock().unwrap().is_some()
            || (frame > 20 && started.elapsed() > Duration::from_secs(20))
        {
            break;
        }
    }
    let image = captured
        .lock()
        .unwrap()
        .take()
        .expect("no screenshot captured");
    (0..SIZE)
        .map(|y| {
            (0..SIZE)
                .map(|x| image.get_color_at(x, y).unwrap().to_linear().red)
                .collect()
        })
        .collect()
}

/// Light from every side at radiance ½ lights an empty grid at ½ everywhere
/// (fluence π, over 2π), on a white sprite that fills the view.
#[test]
fn uniform_light_is_half_everywhere() {
    let Some(pixels) = render(empty(SIZE), EdgeRing::uniform(Vec3::splat(0.5))) else {
        return;
    };
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            assert!((v - 0.5).abs() < 0.03, "pixel ({x}, {y}) is {v}");
        }
    }
}

/// A lamp near the top left, behind a wall down the middle: the image is
/// brightest at the lamp (so the grid isn't flipped against the camera),
/// lit on the lamp's side and dark on the other.
#[test]
fn lamp_lights_its_side_of_a_wall() {
    let mut scene = empty(SIZE);
    scene.fill_circle(
        Vec2::new(12.0, 10.0),
        2.5,
        LightMaterial::lamp(Vec3::splat(4.0)),
        0.0,
    );
    scene.fill_rect(
        IVec2::new(32, 0),
        IVec2::new(34, SIZE as i32),
        LightMaterial::wall(),
        0.0,
    );
    let Some(pixels) = render(scene, EdgeRing::dark()) else {
        return;
    };
    let (mut best, mut at) = (0.0, (0, 0));
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if v > best {
                (best, at) = (v, (x, y));
            }
        }
    }
    assert!(
        at.0.abs_diff(12) <= 3 && at.1.abs_diff(10) <= 3,
        "brightest pixel at {at:?}, not by the lamp"
    );
    assert!(pixels[40][20] > 0.02, "lamp side: {}", pixels[40][20]);
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate().skip(36) {
            assert!(v < 1e-3, "behind the wall at ({x}, {y}): {v}");
        }
    }
}

/// A lamp painted on a grid twice as fine, averaged down to the grid as
/// the sandbox does. Shown from a glow image of the fine painting, it's as
/// round as it was painted, rim pixels partly lit. Shown from the grid's
/// own cells it's brighter and blocky, because a lamp cell glows almost
/// fully even when the lamp covers only a quarter of it.
#[test]
fn glow_image_keeps_lamps_round() {
    let mut fine = empty(SIZE * 2);
    let centre = Vec2::splat(SIZE as f32);
    let radius = 12.0;
    fine.fill_where(LightMaterial::lamp(Vec3::splat(0.5)), 0.0, |p| {
        p.distance(centre) <= radius
    });
    let mut coarse = empty(SIZE);
    for y in 0..SIZE as i32 {
        for x in 0..SIZE as i32 {
            let mut sum = LightMaterial::EMPTY;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (m, _) = fine.get(IVec2::new(2 * x + dx, 2 * y + dy));
                sum.emission += m.emission;
                sum.absorption += m.absorption;
            }
            coarse.set(
                IVec2::new(x, y),
                LightMaterial {
                    emission: sum.emission / 2.0,
                    absorption: sum.absorption / 2.0,
                },
                0.0,
            );
        }
    }
    let Some(round) = render_with(
        coarse.clone(),
        EdgeRing::dark(),
        Some(&fine),
        LightView::Emission,
        &[],
    ) else {
        return;
    };
    let blocky = render_with(coarse, EdgeRing::dark(), None, LightView::Emission, &[]).unwrap();
    let total = |pixels: &Vec<Vec<f32>>| pixels.iter().flatten().sum::<f32>();
    // Rim pixels the lamp only partly covers.
    let partial = |pixels: &Vec<Vec<f32>>| {
        pixels
            .iter()
            .flatten()
            .filter(|&&v| v > 0.05 && v < 0.4)
            .count()
    };
    let centre_value = round[SIZE as usize / 2][SIZE as usize / 2];
    assert!(
        (centre_value - 0.5).abs() < 0.03,
        "lamp centre: {centre_value}"
    );
    // Radiance ½ over π (r/2)² grid cells.
    let painted = 0.5 * std::f32::consts::PI * (radius / 2.0).powi(2);
    let (round_total, blocky_total) = (total(&round), total(&blocky));
    assert!(
        (round_total / painted - 1.0).abs() < 0.03,
        "glow from the image {round_total}, painted {painted}"
    );
    assert!(
        blocky_total > round_total * 1.05,
        "glow from cells {blocky_total}, from the image {round_total}"
    );
    assert!(
        partial(&round) >= 12,
        "{} partly lit rim pixels",
        partial(&round)
    );
    assert!(
        partial(&blocky) <= 2,
        "{} partly lit cells",
        partial(&blocky)
    );
}

/// An oblong grid, 64 × 32, across the middle of the square view: lit
/// inside and lined up with the camera (the lamp shows where it was
/// painted, 16 rows down), with the light outside the grid (none) above
/// and below it.
#[test]
fn oblong_grid_lines_up_with_the_camera() {
    let mut scene = Painting::new(UVec2::new(SIZE, SIZE / 2), LightMaterial::EMPTY, 0.0);
    scene.fill_circle(
        Vec2::new(12.0, 10.0),
        2.5,
        LightMaterial::lamp(Vec3::splat(4.0)),
        0.0,
    );
    scene.fill_rect(
        IVec2::new(32, 0),
        IVec2::new(34, SIZE as i32 / 2),
        LightMaterial::wall(),
        0.0,
    );
    let Some(pixels) = render(scene, EdgeRing::dark()) else {
        return;
    };
    let top = SIZE as usize / 4;
    let (mut best, mut at) = (0.0, (0, 0));
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if v > best {
                (best, at) = (v, (x, y));
            }
        }
    }
    assert!(
        at.0.abs_diff(12) <= 3 && at.1.abs_diff(top + 10) <= 3,
        "brightest pixel at {at:?}, not by the lamp"
    );
    assert!(
        pixels[top + 24][20] > 0.02,
        "lamp side: {}",
        pixels[top + 24][20]
    );
    for (y, row) in pixels.iter().enumerate() {
        let in_band = (top..top + SIZE as usize / 2).contains(&y);
        for (x, &v) in row.iter().enumerate() {
            if !in_band {
                assert!(v < 1e-3, "outside the grid at ({x}, {y}): {v}");
            } else if x >= 36 {
                assert!(v < 1e-3, "behind the wall at ({x}, {y}): {v}");
            }
        }
    }
}

/// A lamp and a wall as shapes on entities: each is drawn where its
/// entity's transform puts it (the world's `+y` up, the image's down), and
/// the wall, rotated a quarter turn from lying flat and scaled, blocks the
/// lamp's light.
#[test]
fn shapes_light_where_their_entities_put_them() {
    let lamp = Shape::disc(Vec2::ZERO, 2.5, LightMaterial::lamp(Vec3::splat(4.0)));
    // Lying along x, 8 units long; turned upright and scaled to 64.
    let wall = Shape::line(
        Vec2::new(-4.0, 0.0),
        Vec2::new(4.0, 0.0),
        0.25,
        LightMaterial::wall(),
    );
    let shapes = [
        // 12 cells from the left, 10 from the top of a 64-cell view.
        (lamp, Transform::from_xyz(-20.0, 22.0, 0.0)),
        (
            wall,
            Transform::from_xyz(1.0, 0.0, 0.0)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(8.0)),
        ),
    ];
    let Some(pixels) = render_with(empty(SIZE), EdgeRing::dark(), None, LightView::Lit, &shapes)
    else {
        return;
    };
    // The lamp saturates the 8-bit target: the middle of what it does.
    let (mut sum, mut count) = (Vec2::ZERO, 0.0);
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if v > 0.99 {
                sum += Vec2::new(x as f32, y as f32) + 0.5;
                count += 1.0;
            }
        }
    }
    let middle = sum / count;
    assert!(
        middle.distance(Vec2::new(12.0, 10.0)) < 0.5,
        "the lamp shows at {middle}"
    );
    assert!(pixels[40][20] > 0.02, "lamp side: {}", pixels[40][20]);
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate().skip(36) {
            assert!(v < 1e-3, "behind the wall at ({x}, {y}): {v}");
        }
    }
}

/// Cells 8 pixels wide, lit from every side, and a wall 6 wide that covers
/// only the right edge of a cell (x 7 to 13, the cell 0 to 8). The floor
/// between that cell's middle and the wall is lit right up to the wall, not
/// dark like the cell, whose own light is mostly the wall's.
#[test]
fn floor_is_lit_up_to_a_wall_thinner_than_a_cell() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    world.spawn(LightShape(Shape::line(
        Vec2::new(10.0, -40.0),
        Vec2::new(10.0, 40.0),
        3.0,
        LightMaterial::wall(),
    )));
    let mut grid = LightGrid::new(UVec2::splat(SIZE / 8), 8.0);
    grid.lighting.edge = EdgeRing::uniform(Vec3::splat(0.5));
    let grid = world.spawn(grid).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    let pixels = capture(&mut app, &target);
    // World x 4 to 7 is pixels 36 to 38, away from the grid's top and bottom.
    for row in &pixels[16..48] {
        let open = row[12];
        for (x, &v) in row.iter().enumerate().take(39).skip(36) {
            assert!(
                v > open * 0.3,
                "floor beside the wall at x {x}: {v}, open floor {open}"
            );
        }
    }
}

/// A lamp beside a wall, as shapes, for grids of any cell size.
fn lamp_and_wall(world: &mut World) {
    world.spawn((
        LightShape(Shape::disc(
            Vec2::ZERO,
            2.5,
            LightMaterial::lamp(Vec3::splat(4.0)),
        )),
        Transform::from_xyz(-14.0, 10.0, 0.0),
    ));
    world.spawn(LightShape(
        Shape::line(
            Vec2::new(4.0, -20.0),
            Vec2::new(4.0, 20.0),
            1.0,
            LightMaterial::wall(),
        )
        .at_least(1.0),
    ));
}

/// The view lit by a grid of cell size 1 crossfading to one of cell size 2,
/// `weight` of the way: `None` lights it with the first alone.
fn render_crossfade(weight: Option<f32>) -> Option<Vec<Vec<f32>>> {
    let (_gpu, mut app, target) = lit_app()?;
    let world = app.world_mut();
    lamp_and_wall(world);
    let fine = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    let coarse = world
        .spawn(LightGrid::new(UVec2::splat(SIZE / 2), 2.0))
        .id();
    spawn_camera(
        world,
        &target,
        RadianceCascades2d {
            crossfade: weight.map(|w| (coarse, w)),
            ..RadianceCascades2d::new(fine)
        },
    );
    Some(capture(&mut app, &target))
}

/// A crossfade shows each grid's light in proportion: all of one at either
/// end, half of each halfway.
#[test]
fn crossfades_mix_two_grids() {
    let Some(fine) = render_crossfade(None) else {
        return;
    };
    let start = render_crossfade(Some(0.0)).unwrap();
    let end = render_crossfade(Some(1.0)).unwrap();
    let half = render_crossfade(Some(0.5)).unwrap();
    assert_eq!(start, fine, "no weight is the first grid alone");
    let (mut differs, mut checked) = (0.0f32, 0);
    for y in 0..SIZE as usize {
        for x in 0..SIZE as usize {
            let (a, b, mixed) = (fine[y][x], end[y][x], half[y][x]);
            differs = differs.max((a - b).abs());
            // The 8-bit target clips the lamp, and each pass rounds.
            if a.max(b) < 0.9 {
                let expected = (a + b) / 2.0;
                assert!(
                    (mixed - expected).abs() < 0.01 + expected * 0.03,
                    "halfway at ({x}, {y}): {mixed}, not {expected} (from {a} and {b})"
                );
                checked += 1;
            }
        }
    }
    assert!(differs > 0.05, "the two grids should light it differently");
    assert!(checked > 3000, "only {checked} pixels compared");
}

/// A painted canvas turns and grows with its entity: a quarter turned, half as big
/// and at twice the scale, it's lit as it was, a quarter turned. It's drawn anew
/// when only its entity turns.
#[test]
fn layers_turn_with_their_entity() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let mut scene = empty(SIZE);
    scene.fill_circle(
        Vec2::new(12.0, 10.0),
        2.5,
        LightMaterial::lamp(Vec3::splat(4.0)),
        0.0,
    );
    scene.fill_rect(
        IVec2::new(32, 0),
        IVec2::new(33, 50),
        LightMaterial::wall(),
        0.0,
    );
    let half = Vec2::splat(SIZE as f32 / 2.0);
    let mut images = world.resource_mut::<Assets<Image>>();
    let canvas = LightCanvas::from_painting(&scene, half, &mut images);
    let twice = Transform::from_scale(Vec3::splat(2.0));
    let canvas = world.spawn((canvas, twice)).id();
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    let upright = capture(&mut app, &target);
    assert!(upright[10][20] > 0.05, "{}", upright[10][20]);
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    *app.world_mut().get_mut::<Transform>(canvas).unwrap() = twice.with_rotation(quarter);
    let turned = capture(&mut app, &target);
    let last = SIZE as usize - 1;
    for (y, row) in turned.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            // What was at the top is on the left.
            let expected = upright[x][last - y];
            assert!((v - expected).abs() < 0.01, "({x}, {y}): {v}, {expected}");
        }
    }
}

/// A following camera on a ship that has turned a quarter shows the world lit as
/// one on its own does, a quarter turned.
#[test]
fn a_camera_turned_by_its_parent_is_lit_the_same() {
    let picture = |on_ship: bool| {
        let (_gpu, mut app, target) = lit_app()?;
        let world = app.world_mut();
        lamp_and_wall(world);
        let follow = LightFollow {
            pixels_per_cell: 1.0,
            turns: true,
            ..default()
        };
        let camera = spawn_camera(world, &target, follow);
        if on_ship {
            // The ship's place, turn and size put the camera at the world's
            // origin, showing as much as on its own.
            let ship = Transform::from_xyz(30.0, 10.0, 0.0)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(2.0));
            let ship = world.spawn(ship).id();
            let mut camera = world.entity_mut(camera);
            camera.insert((ChildOf(ship), Transform::from_xyz(-5.0, 15.0, 0.0)));
            if let Projection::Orthographic(o) = &mut *camera.get_mut::<Projection>().unwrap() {
                o.scale = 0.5;
            }
        }
        Some(capture(&mut app, &target))
    };
    let Some(alone) = picture(false) else {
        return;
    };
    let on_ship = picture(true).unwrap();
    let mut brightest = 0.0f32;
    let last = SIZE as usize - 1;
    for (y, row) in on_ship.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            let expected = alone[last - x][y];
            assert!((v - expected).abs() < 0.01, "({x}, {y}): {v}, {expected}");
            brightest = brightest.max(v);
        }
    }
    assert!(brightest > 0.2, "brightest {brightest}");
}

/// A camera with `LightFollow` gets two grids sized for its view, centred
/// on it to the nearest step; zooming in halves the cell size, crossfading
/// over a few frames, and both grids keep their size.
#[test]
fn grids_follow_the_camera_and_crossfade_on_zoom() {
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    let world = app.world_mut();
    lamp_and_wall(world);
    let mut follow = LightFollow::default();
    (follow.margin, follow.step, follow.fade) = (4, 4, 0.2);
    let camera = spawn_camera(world, &target, follow);
    world
        .entity_mut(camera)
        .get_mut::<Transform>()
        .unwrap()
        .translation = Vec3::new(13.0, -7.0, 0.0);
    for _ in 0..3 {
        app.update();
    }
    let grids = |app: &mut App| {
        let world = app.world_mut();
        let grids = world.get::<LightFollowGrids>(camera).expect("no grids yet");
        let (shown, other) = (grids.shown(), grids.other());
        let lit = world.get::<RadianceCascades2d>(camera).unwrap().clone();
        assert_eq!(lit.grid, shown);
        let grid = |e: Entity| {
            let grid = world.get::<LightGrid>(e).unwrap();
            let at = world.get::<Transform>(e).unwrap().translation.truncate();
            (grid.size, grid.cell_size, at)
        };
        (grid(shown), grid(other), lit.crossfade)
    };
    // 64 pixels at 1 unit each, 4 pixels a cell: cells of 4. At least 4
    // pixels a cell over 2^0.6 needs 25 cells, plus 12: 64.
    let (shown, other, crossfade) = grids(&mut app);
    assert_eq!(shown, (UVec2::splat(64), 4.0, Vec2::new(16.0, 0.0)));
    assert_eq!(other, shown);
    assert_eq!(crossfade, None);

    // Zoom in: half a unit a pixel wants cells of 2.
    let world = app.world_mut();
    if let Projection::Orthographic(ortho) = &mut *world.get_mut::<Projection>(camera).unwrap() {
        ortho.scale = 0.5;
    }
    app.update();
    let (shown, old, crossfade) = grids(&mut app);
    assert_eq!(shown, (UVec2::splat(64), 2.0, Vec2::new(16.0, -8.0)));
    assert_eq!(old.1, 4.0);
    let (from, weight) = crossfade.expect("no crossfade");
    assert!((0.5..=1.0).contains(&weight), "weight {weight}");
    assert_eq!(
        from,
        app.world().get::<LightFollowGrids>(camera).unwrap().other()
    );
    let mut weights = vec![weight];
    for _ in 0..6 {
        app.update();
        weights.push(grids(&mut app).2.map_or(0.0, |(_, w)| w));
    }
    assert!(
        weights.windows(2).all(|w| w[1] < w[0] || w[1] == 0.0),
        "weights {weights:?}"
    );
    assert_eq!(*weights.last().unwrap(), 0.0, "weights {weights:?}");

    // Still lit: the lamp, now just off screen to the left, lights the
    // left of the view.
    let pixels = capture(&mut app, &target);
    let brightest = pixels.iter().flatten().fold(0.0f32, |a, &b| a.max(b));
    assert!(brightest > 0.2, "brightest {brightest}");
}

/// Renders a dark grid of open space with a hull (a closed square of
/// triangles) over its left half, the camera showing open space unlit, in
/// `view`.
fn render_hull(view: LightView) -> Option<Vec<Vec<f32>>> {
    let (_gpu, mut app, target) = lit_app()?;
    let world = app.world_mut();
    let mut grid = LightGrid::new(UVec2::splat(SIZE), 1.0);
    grid.lighting.background = Background::SPACE;
    let grid = world.spawn(grid).id();
    let h = SIZE as f32 / 2.0;
    let corners = [
        Vec2::new(-h, -h),
        Vec2::new(0.0, -h),
        Vec2::new(0.0, h),
        Vec2::new(-h, h),
    ];
    for points in [
        [corners[0], corners[1], corners[2]],
        [corners[0], corners[2], corners[3]],
    ] {
        world.spawn(LightShape(
            Shape::triangle(points, LightMaterial::EMPTY).with_open(-1.0),
        ));
    }
    spawn_camera(
        world,
        &target,
        RadianceCascades2d {
            view,
            unlit_space: true,
            ..RadianceCascades2d::new(grid)
        },
    );
    Some(capture(&mut app, &target))
}

/// With `unlit_space`, open space shows the sprite as drawn while the dark
/// hull shows black, with a soft edge only a cell or two wide.
#[test]
fn open_space_can_show_unlit() {
    let Some(pixels) = render_hull(LightView::Lit) else {
        return;
    };
    let half = SIZE as usize / 2;
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if x + 2 < half {
                assert!(v < 0.01, "hull pixel ({x}, {y}) is {v}");
            } else if x > half + 1 {
                assert!(v > 0.99, "space pixel ({x}, {y}) is {v}");
            }
        }
    }
}

/// `LightView::Unlit` leaves the camera's image as it is.
#[test]
fn unlit_view_shows_the_image_as_drawn() {
    let Some(pixels) = render_hull(LightView::Unlit) else {
        return;
    };
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            assert!(v > 0.99, "pixel ({x}, {y}) is {v}");
        }
    }
}

/// Uniform light at ½ on the white sprite, with a light mask covering the
/// left half and half a pixel more: the left is lit, the right shows as
/// drawn, and the pixel the mask's edge crosses is lit halfway, smoothed by
/// MSAA. Without the mask again, all of it is lit.
#[test]
fn light_mask_lights_only_its_pixels() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let mut grid = LightGrid::new(UVec2::splat(SIZE), 1.0);
    grid.lighting.edge = EdgeRing::uniform(Vec3::splat(0.5));
    let grid = world.spawn(grid).id();
    let h = SIZE as f32 / 2.0;
    let width = h + 0.5;
    world.spawn((
        Sprite::from_color(Color::WHITE, Vec2::new(width, SIZE as f32)),
        Transform::from_xyz(-h + width / 2.0, 0.0, 0.0),
        RenderLayers::layer(1),
    ));
    let camera = spawn_camera(
        world,
        &target,
        (
            RadianceCascades2d::new(grid),
            LightMask {
                layers: RenderLayers::layer(1),
            },
        ),
    );
    let pixels = capture(&mut app, &target);
    let half = SIZE as usize / 2;
    for (y, row) in pixels.iter().enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if x < half {
                assert!((v - 0.5).abs() < 0.03, "lit pixel ({x}, {y}) is {v}");
            } else if x > half {
                assert!(v > 0.99, "unlit pixel ({x}, {y}) is {v}");
            } else {
                assert!((0.6..0.9).contains(&v), "edge pixel ({x}, {y}) is {v}");
            }
        }
    }
    app.world_mut().entity_mut(camera).remove::<LightMask>();
    let pixels = capture(&mut app, &target);
    assert!(pixels.iter().flatten().all(|v| (v - 0.5).abs() < 0.03));
}

/// Lighting only what a camera shows looks the same as lighting everything,
/// with and without bounce light, as the camera pans within a step of its
/// grid and past it, and zooms.
#[test]
fn only_seen_looks_the_same() {
    let lamp = |at: Vec2, light: Vec3| Shape::disc(at, 2.5, LightMaterial::lamp(light));
    let wall = |a: Vec2, b: Vec2| {
        Shape::line(a, b, 3.0, LightMaterial::wall()).with_albedo(Vec3::new(0.9, 0.6, 0.6))
    };
    let shapes = [
        lamp(Vec2::new(-20.0, 11.0), Vec3::splat(2.0)),
        // Out of view, as are the walls its light bounces off.
        lamp(Vec2::new(62.0, -20.0), Vec3::splat(6.0)),
        wall(Vec2::new(75.0, -60.0), Vec2::new(75.0, 30.0)),
        wall(Vec2::new(-50.0, -45.0), Vec2::new(70.0, -45.0)),
        wall(Vec2::new(4.0, 5.0), Vec2::new(4.0, 60.0)),
    ];
    // The pictures at each stop, for one app.
    let pictures = |only_seen: bool, bounce: Option<Bounce>| {
        let (_gpu, mut app, target) = lit_app()?;
        let world = app.world_mut();
        for shape in shapes {
            world.spawn(LightShape(shape));
        }
        let mut follow = LightFollow::new(GridLighting {
            direction: LightDirection::Mean,
            only_seen,
            bounce,
            ..default()
        });
        (follow.pixels_per_cell, follow.fade) = (1.0, 0.0);
        // Ambient occlusion looks for walls past the view's edge.
        let lit = RadianceCascades2d {
            shading: Some(Shading {
                occlusion_radius: 40.0,
                ..Shading::default()
            }),
            ..RadianceCascades2d::new(Entity::PLACEHOLDER)
        };
        let camera = spawn_camera(world, &target, (follow, lit));
        // White wherever the camera goes.
        world.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(500.0)));
        let stops = [
            (0.0, 0.0, 1.0),
            (5.0, -7.0, 1.0),
            (21.0, 3.0, 1.0),
            (21.0, 3.0, 0.5),
        ];
        let pictures = stops.map(|(x, y, zoom)| {
            let mut camera = app.world_mut().entity_mut(camera);
            camera.get_mut::<Transform>().unwrap().translation = Vec3::new(x, y, 0.0);
            if let Projection::Orthographic(o) = &mut *camera.get_mut::<Projection>().unwrap() {
                o.scale = zoom;
            }
            capture(&mut app, &target)
        });
        Some(pictures)
    };
    let mut plain = None;
    for bounce in [None, Some(Bounce::default())] {
        let (Some(seen), Some(all)) = (pictures(true, bounce), pictures(false, bounce)) else {
            return;
        };
        for (stop, (a, b)) in seen.iter().zip(&all).enumerate() {
            let pairs = || a.iter().flatten().zip(b.iter().flatten());
            let worst = pairs().map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            println!("bounce {}, stop {stop}: off by {worst}", bounce.is_some());
            // Bounce light from out of view is still settling.
            let most = if bounce.is_some() { 0.01 } else { 0.0 };
            assert!(worst <= most, "bounce {bounce:?}, stop {stop}: {worst}");
            assert!(pairs().any(|(&a, _)| a > 0.1), "dark at stop {stop}");
        }
        if let Some(plain) = plain.replace(all.clone()) {
            assert!(plain != all, "no bounce light in view");
        }
    }
}

/// A grid isn't lit again while nothing it's lit from changes, but it is as
/// soon as something does: a repainted canvas, a shape that moved, its edge
/// light, or bounce light turned on.
#[test]
fn still_grids_notice_changes() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let wall_at = |x: i32| {
        let mut scene = empty(SIZE);
        scene.fill_rect(
            IVec2::new(x, 0),
            IVec2::new(x + 2, SIZE as i32),
            LightMaterial::wall(),
            0.0,
        );
        scene
    };
    let mut images = world.resource_mut::<Assets<Image>>();
    let canvas = LightCanvas::from_painting(&wall_at(32), Vec2::splat(SIZE as f32), &mut images);
    world.spawn(canvas.clone());
    let lamp = Shape::disc(Vec2::ZERO, 2.5, LightMaterial::lamp(Vec3::splat(2.0)));
    let lamp = world
        .spawn((LightShape(lamp), Transform::from_xyz(-20.0, 0.0, 0.0)))
        .id();
    let mut grid = LightGrid::new(UVec2::splat(SIZE), 1.0);
    grid.lighting.edge = EdgeRing::dark();
    let grid = world.spawn(grid).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));

    // Each capture steps the app 20 frames or more: long since settled.
    let before = capture(&mut app, &target);
    assert!(before[32][24] > 0.05 && before[32][40] < 1e-3);
    // Repaint the wall further right.
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    canvas.write_painting(&wall_at(50), &mut images);
    let repainted = capture(&mut app, &target);
    assert!(repainted[32][40] > 0.02, "wall: {}", repainted[32][40]);
    // The lamp moves away, up.
    app.world_mut()
        .get_mut::<Transform>(lamp)
        .unwrap()
        .translation
        .y = 25.0;
    let moved = capture(&mut app, &target);
    assert!(moved[32][13] < 0.5 * repainted[32][13] && moved[7][12] > 0.9);
    let edge = EdgeRing::uniform(Vec3::splat(0.5));
    app.world_mut()
        .get_mut::<LightGrid>(grid)
        .unwrap()
        .lighting
        .edge = edge;
    let ringed = capture(&mut app, &target);
    assert!(ringed[60][60] > moved[60][60] + 0.1, "edge light");
    app.world_mut()
        .get_mut::<LightGrid>(grid)
        .unwrap()
        .lighting
        .bounce = Some(Bounce {
        wall_albedo: Vec3::ONE,
        ..Default::default()
    });
    let bounced = capture(&mut app, &target);
    assert!(
        bounced[32][47] > ringed[32][47] * 1.05,
        "bounce: {} from {}",
        bounced[32][47],
        ringed[32][47]
    );
}

/// A grid draws the lamps, walls and canvases that share a render layer with it.
#[test]
fn grids_draw_whats_on_their_layers() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let lamp = LightShape(Shape::disc(
        Vec2::ZERO,
        2.5,
        LightMaterial::lamp(Vec3::splat(2.0)),
    ));
    let at = |x: f32| Transform::from_xyz(x, 0.0, 0.0);
    // One either side of a wall, one of them round a lamp of its own.
    let (left, right) = (RenderLayers::layer(1), RenderLayers::from_layers(&[0, 2]));
    world.spawn((lamp, at(-16.0), left.clone()));
    world.spawn((lamp, at(16.0), right.clone()));
    let wall = Shape::rect(
        Vec2::ZERO,
        Vec2::new(4.0, SIZE as f32),
        LightMaterial::wall(),
    );
    world.spawn((LightShapes(vec![wall]), RenderLayers::from_layers(&[1, 2])));
    // A canvas's lamp in the top right corner.
    let mut scene = empty(8);
    scene.fill_circle(
        Vec2::splat(4.0),
        2.0,
        LightMaterial::lamp(Vec3::splat(2.0)),
        0.0,
    );
    let mut images = world.resource_mut::<Assets<Image>>();
    let canvas = LightCanvas::from_painting(&scene, Vec2::splat(8.0), &mut images);
    world.spawn((canvas, Transform::from_xyz(26.0, 26.0, 0.0), left.clone()));
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));

    // Beside each lamp, away from the wall, then in the corner.
    let mut shown = |on: Option<RenderLayers>| {
        let mut grid = app.world_mut().entity_mut(grid);
        match on {
            Some(on) => grid.insert(on),
            None => grid.remove::<RenderLayers>(),
        };
        let pixels = capture(&mut app, &target);
        [pixels[32][10], pixels[32][53], pixels[6][58]]
    };
    // On layer 0 by default: the right lamp, and no wall.
    let [a, b, c] = shown(None);
    assert!(a > 0.01 && b > 0.1 && c < 0.5, "{a}, {b}, {c}");
    let [a, b, c] = shown(Some(right));
    assert!(a < 1e-3 && b > 0.1 && c < 0.5, "{a}, {b}, {c}");
    let [a, b, c] = shown(Some(left));
    assert!(a > 0.1 && b > 1e-3 && c > 0.9, "{a}, {b}, {c}");
    let none = shown(Some(RenderLayers::layer(5)));
    assert_eq!(none, [0.0; 3]);
}

/// Without `Hdr`, which a lit camera gets by itself, what isn't too bright looks
/// the same.
#[test]
fn cameras_can_do_without_hdr() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    lamp_and_wall(world);
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    let camera = spawn_camera(world, &target, RadianceCascades2d::new(grid));
    assert!(app.world().entity(camera).contains::<Hdr>());
    let with = capture(&mut app, &target);
    app.world_mut().entity_mut(camera).remove::<Hdr>();
    let without = capture(&mut app, &target);
    assert!(with[20][20] > 0.05);
    for (a, b) in with.iter().flatten().zip(without.iter().flatten()) {
        assert!((a - b).abs() < 0.01, "{a} with, {b} without");
    }
}

/// When the GPU is lost and Bevy is told to carry on with a new one, so does the
/// lighting. It lights a plain background, as Bevy 0.20 doesn't get its own
/// sprites and meshes going again.
#[test]
fn a_lost_gpu_is_replaced() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    static LOST: AtomicU32 = AtomicU32::new(0);
    app.insert_resource(RenderErrorHandler(|_, _, _| {
        LOST.fetch_add(1, Ordering::Relaxed);
        RenderErrorPolicy::Recover(default())
    }));
    app.insert_resource(ClearColor(Color::WHITE));
    let world = app.world_mut();
    lamp_and_wall(world);
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    let shading = Some(Shading::default());
    let lit = RadianceCascades2d {
        shading,
        ..RadianceCascades2d::new(grid)
    };
    world.spawn((
        Camera2d,
        RenderTarget::Image(target.clone().into()),
        Tonemapping::None,
        lit,
    ));
    let before = capture(&mut app, &target);
    assert!(before[20][20] > 0.05 && before[32][50] < 0.05);

    let device = app.world().resource::<RenderDevice>();
    device.wgpu_device().destroy();
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(LOST.load(Ordering::Relaxed), 1, "times lost");
    let after = capture(&mut app, &target);
    for (a, b) in before.iter().flatten().zip(after.iter().flatten()) {
        assert!((a - b).abs() < 0.01, "{a} before, {b} after");
    }
    assert_eq!(LOST.load(Ordering::Relaxed), 1, "times lost");
}

/// A room walled with square tiles on one entity, with its lamp, keeps all
/// its light in however it's turned; without a few of them, it doesn't. It moves
/// and hides as one.
#[test]
fn rooms_of_tiles_keep_their_light_in() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    // Tiles of 1.7 cells, 11 along each side.
    let tile = 1.7;
    let tiles = || {
        (0..11)
            .flat_map(|y| (0..11).map(move |x| IVec2::new(x - 5, y - 5)))
            .filter(|at| at.abs().max_element() == 5)
            .map(|at| {
                Shape::rect(
                    at.as_vec2() * tile,
                    Vec2::splat(tile),
                    LightMaterial::wall(),
                )
            })
    };
    let lamp = Shape::rect(
        Vec2::ZERO,
        Vec2::new(4.0, 3.0),
        LightMaterial::lamp(Vec3::splat(8.0)),
    );
    let room = world
        .spawn((LightShapes(tiles().collect()), LightShape(lamp)))
        .id();
    // The most light in it, and outside past its corners.
    let light = |app: &mut App, centre: Vec2| {
        let pixels = capture(app, &target);
        let mut most = [0.0_f32; 2];
        for (y, row) in pixels.iter().enumerate() {
            for (x, &light) in row.iter().enumerate() {
                let from = Vec2::new(x as f32 - 31.5, 31.5 - y as f32) - centre;
                let far = from.length();
                if far < 6.0 {
                    most[0] = most[0].max(light);
                } else if far > 5.5 * tile * std::f32::consts::SQRT_2 + 1.5 {
                    most[1] = most[1].max(light);
                }
            }
        }
        most
    };
    for turn in [0.0, 0.2, 0.5, std::f32::consts::FRAC_PI_4, 1.1] {
        let centre = Vec2::new(3.3, -2.6);
        *app.world_mut().get_mut::<Transform>(room).unwrap() =
            Transform::from_translation(centre.extend(0.0))
                .with_rotation(Quat::from_rotation_z(turn));
        let [inside, outside] = light(&mut app, centre);
        println!("turned {turn}: {inside} inside, {outside} outside");
        assert!(inside > 0.5, "turned {turn}: {inside} inside");
        assert!(outside < 1e-3, "turned {turn}: {outside} outside");
        // Less three in the middle of a side.
        let gap = tiles().take(4).chain(tiles().skip(7));
        *app.world_mut().get_mut::<LightShapes>(room).unwrap() = gap.collect();
        let [_, outside] = light(&mut app, centre);
        assert!(outside > 0.02, "turned {turn}: {outside} through the gap");
        *app.world_mut().get_mut::<LightShapes>(room).unwrap() = tiles().collect();
    }
    app.world_mut().entity_mut(room).insert(Visibility::Hidden);
    assert_eq!(light(&mut app, Vec2::ZERO), [0.0; 2]);
}

/// The sun, and light from outside the grid, come from the world directions
/// they're given: with a wall across the view, those from up the screen light
/// what's above it, and those from down it what's below.
#[test]
fn light_from_outside_comes_from_where_it_says() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let across = Vec2::new(SIZE as f32, 0.0);
    let wall = Shape::line(-across, across, 4.0, LightMaterial::wall());
    world.spawn(LightShape(wall));
    let mut grid = LightGrid::new(UVec2::splat(SIZE), 1.0);
    grid.lighting.background = Background::SPACE;
    let grid = world.spawn(grid).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    // Whether it's lit above the wall, and below it.
    let mut lit = |sun, edge| {
        let mut grid = app.world_mut().get_mut::<LightGrid>(grid).unwrap();
        (grid.lighting.sun, grid.lighting.edge) = (sun, edge);
        let pixels = capture(&mut app, &target);
        [10, 53].map(|y| pixels[y][32] > 0.1)
    };
    for (towards, wanted) in [(Dir2::Y, [true, false]), (Dir2::NEG_Y, [false, true])] {
        let sun = LightSun::new(towards, Vec3::splat(3.0));
        assert_eq!(lit(Some(sun), EdgeRing::dark()), wanted, "sun {towards}");
        let ring = EdgeRing::from_fn(64, |angle| {
            Vec3::splat(towards.dot(Vec2::from_angle(angle)).max(0.0).powi(8))
        });
        assert_eq!(lit(None, ring), wanted, "edge {towards}");
    }
}

/// A shape that shines one way turns with its entity, however it's aimed on
/// it, once the grid goes by that.
#[test]
fn aimed_shapes_turn_with_their_entities() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    let quarter = std::f32::consts::FRAC_PI_2;
    let lamp = Shape::disc(Vec2::ZERO, 2.0, LightMaterial::lamp(Vec3::splat(6.0))).aimed(Aim {
        angle: quarter,
        half_angle: 0.4,
        softness: 0.3,
    });
    let holder = world
        .spawn((Transform::default(), Visibility::default()))
        .id();
    let shines = world.spawn((LightShape(lamp), ChildOf(holder))).id();
    // Another beam, far off the grid.
    let far = Shape::disc(Vec2::X * 1e4, 2.0, lamp.material).aimed(Aim::default());
    world.spawn(LightShape(far));
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    // Which of right of the middle, up, left and down from it are lit.
    let around = |app: &mut App| {
        let pixels = capture(app, &target);
        [(52, 32), (32, 12), (12, 32), (32, 52)]
            .map(|(x, y): (usize, usize)| pixels[y][x])
            .map(|v| v > 0.05)
    };
    assert_eq!(around(&mut app), [true; 4]);
    let world = app.world_mut();
    world.get_mut::<LightGrid>(grid).unwrap().lighting.aimed = true;
    assert_eq!(around(&mut app), [false, true, false, false]);
    let turned = Transform::from_rotation(Quat::from_rotation_z(quarter));
    *app.world_mut().get_mut::<Transform>(holder).unwrap() = turned;
    assert_eq!(around(&mut app), [false, false, true, false]);
    // A mirror turns it round too.
    let mirrored = turned.with_scale(Vec3::new(1.0, -1.0, 1.0));
    *app.world_mut().get_mut::<Transform>(holder).unwrap() = mirrored;
    assert_eq!(around(&mut app), [true, false, false, false]);
    // Its beam widens, on a grid that's otherwise still.
    let mut lamp = app.world_mut().get_mut::<LightShape>(shines).unwrap();
    lamp.0.aim.as_mut().unwrap().half_angle = 2.0;
    assert_eq!(around(&mut app), [true, true, false, true]);
}

/// A grid with more cells than the GPU can make leaves the view unlit. Making
/// it would have Bevy quit.
#[test]
fn grids_too_big_for_the_gpu_are_left_out() {
    let Some((_gpu, mut app, target)) = lit_app() else {
        return;
    };
    let world = app.world_mut();
    // No GPU has textures this wide.
    let grid = world
        .spawn(LightGrid::new(UVec2::new(1 << 20, 4), 1.0))
        .id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    let pixels = capture(&mut app, &target);
    assert_eq!(app.should_exit(), None);
    assert!(pixels.iter().flatten().all(|&p| p > 0.99), "it's lit");
    // One that's a good size again lights it: dark, with no lamps.
    app.world_mut().get_mut::<LightGrid>(grid).unwrap().size = UVec2::splat(SIZE);
    let pixels = capture(&mut app, &target);
    assert!(pixels.iter().flatten().all(|&p| p < 0.01), "it's unlit");
}

/// The image that the two systems below draw.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct Smoke(Handle<Image>);

fn fill_smoke(ctx: &mut RenderContext, image: &GpuImage, glow: f64) {
    let colour = wgpu::Color {
        r: glow,
        g: glow,
        b: glow,
        a: 0.0,
    };
    ctx.command_encoder()
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &image.texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(colour),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..default()
        });
}

/// What a game draws on a canvas on the GPU before `LightingSystems::Light` is
/// what lights the frame, not what it draws after.
#[test]
fn canvases_can_be_drawn_just_before_the_lighting() {
    let glows = |glow: f64| {
        move |mut ctx: RenderContext,
              smoke: Option<Res<Smoke>>,
              images: Res<RenderAssets<GpuImage>>| {
            if let Some(image) = smoke.and_then(|smoke| images.get(&smoke.0)) {
                fill_smoke(&mut ctx, image, glow);
            }
        }
    };
    let add = |app: &mut App| {
        app.add_plugins(ExtractResourcePlugin::<Smoke>::default());
        app.sub_app_mut(RenderApp).add_systems(
            RenderGraph,
            (
                glows(0.01).before(LightingSystems::Light),
                glows(0.0).after(LightingSystems::Light),
            ),
        );
    };
    let Some((_gpu, mut app, target)) = lit_app_with(add) else {
        return;
    };
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let mut image = || {
        let format = TextureFormat::Rgba16Float;
        images.add(Image::new_target_texture(4, 4, format, None))
    };
    let (emission, absorption) = (image(), image());
    app.insert_resource(Smoke(emission.clone()));
    let world = app.world_mut();
    world.spawn(LightCanvas {
        emission,
        absorption,
        size: Vec2::splat(SIZE as f32),
    });
    let grid = world.spawn(LightGrid::new(UVec2::splat(SIZE), 1.0)).id();
    spawn_camera(world, &target, RadianceCascades2d::new(grid));
    let middle = capture(&mut app, &target)[32][32];
    assert!(middle > 0.1, "{middle}");
}
