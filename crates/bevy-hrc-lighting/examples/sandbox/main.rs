//! Paint lights, walls, glass and smoke and see them lit by holographic
//! radiance cascades, through the Bevy plugin.
//!
//! ```text
//! cargo run -p bevy-hrc-lighting --example sandbox
//! ```
//!
//! It starts on the gallery: nine bays, each showing one thing the lighting
//! does, with a label saying what and which keys go with it. `T` switches to
//! two rooms and a corridor, and to a U-shaped hull in open space. Paint
//! over any of them.
//!
//! - [`canvas`]: the painting and the images made from it.
//! - [`kinds`]: what a canvas cell can be.
//! - [`scenes`]: the pictures it starts from.
//! - [`lamps`]: lamps that move, flicker and follow the power.
//! - [`sky`]: light from outside the grid.
//!
//! A light range (`L`, `--range`) is in metres, at 16 world units a metre,
//! and turned into cells for the grid's cell size. Keys are listed on
//! screen; options are in [`options`].

mod canvas;
mod kinds;
mod lamps;
mod options;
mod scenes;
mod sky;
mod swatches;

use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::camera_controller::pan_camera::{MousePanSettings, PanCamera, PanCameraPlugin};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::picking::pointer::PointerButton;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Capturing, Screenshot, save_to_disk};
use bevy::sprite::{Anchor, Text2dShadow};
use bevy::window::{MonitorSelection, PresentMode, WindowMode};
use bevy_hrc_lighting::{
    GlowImage, LightFollow, LightGrid, LightLayer, LightLayerSurface, LightSurfaceCamera,
    LightView, LightingPlugin, RadianceCascades2d, Upscale,
};
use hrc_lighting::Bounce;
use hrc_lighting::reference::hrc::Quadrant;
use hrc_lighting::reference::hrc::rays::top_level;
use hrc_lighting::scene::SIDE_STEP;

use canvas::{Brush, Canvas, canvas_images, canvas_to_world, write_canvas};
use kinds::{KIND_COUNT, Kind};
use lamps::{Lamp, animate_lamps, spawn_lamps};
use options::{CELL_SIZES, Options};
use sky::{SUN_TURN, grid_sun};
use swatches::{SwatchSprite, light_surfaces, spawn_swatches};

/// The canvas's side in world units.
pub const WORLD: f32 = 2048.0;
/// The canvas's side in cells.
pub const FINE: u32 = 1024;
/// World units per metre, for light ranges: the cell sizes are ⅛, ¼, ½ and
/// 1 m, and the canvas is 128 m across.
pub const UNITS_PER_METRE: f32 = 16.0;
/// Light ranges `L` cycles through, in metres.
const RANGES: [Option<f32>; 4] = [None, Some(10.0), Some(20.0), Some(40.0)];
/// What only the overlay camera draws: the labels, over the lit image.
const OVERLAY_LAYER: usize = 1;

fn main() {
    let options = Options::parse();
    let mode = if options.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
    } else {
        WindowMode::Windowed
    };
    let present_mode = if options.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
    App::new()
        .insert_resource(options)
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "HRC lighting sandbox".into(),
                    resolution: (1920, 1080).into(),
                    present_mode,
                    mode,
                    ..default()
                }),
                ..default()
            }),
            LightingPlugin,
            PanCameraPlugin,
            FrameTimeDiagnosticsPlugin::default(),
            // GPU time per pass, printed with `--screenshot`.
            bevy::render::diagnostic::RenderDiagnosticsPlugin,
        ))
        .insert_resource(ClearColor(Color::BLACK))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                keys,
                autopilot,
                canvas::paint,
                rebuild,
                sync_scene,
                animate_lamps,
                swatches::drive,
                hud,
                capture,
            )
                .chain(),
        )
        .run();
}

/// The camera that's lit and painted through.
#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
struct Hud;

/// A scene's label: replaced with the scene.
#[derive(Component)]
struct SceneLabel;

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, options: Res<Options>) {
    let contents = options.scene.build();
    let sky = options.sky.unwrap_or(options.scene.sky());
    let cell_size = options.cell;
    let images = canvas_images(&contents.kinds, &mut images);
    // The canvas, a layer every grid draws from.
    // Its colours are what walls and floors reflect, for bounce light.
    commands.spawn((
        LightLayer {
            emission: images.emission.clone(),
            absorption: images.absorption.clone(),
            size: Vec2::splat(WORLD),
        },
        LightLayerSurface(images.albedo.clone()),
    ));
    let mut grid = LightGrid::new(grid_size(cell_size, options.oblong), CELL_SIZES[cell_size]);
    // Lamps and glowing gas drawn from the painting, not the coarser grid.
    grid.glow = Some(GlowImage {
        image: images.glow.clone(),
        min: Vec2::splat(-WORLD / 2.0),
        max: Vec2::splat(WORLD / 2.0),
    });
    grid.settings.blur = options.blur;
    grid.only_seen = options.only_seen;
    // Where light comes from, for bounce light and surface shading.
    grid.settings.directional = true;
    grid.settings.near_field = options.near_field;
    grid.settings.range = range_cells(options.range, CELL_SIZES[cell_size]);
    grid.edge = sky.ring();
    let canvas = Canvas {
        kinds: contents.kinds,
        images,
        cell_size,
        scene: options.scene,
        sky,
        sun_angle: options.sun_angle,
        bounce: options.bounce,
        gi: options.gi,
        only_seen: options.only_seen,
        fog: options.fog,
        shading: options.shading,
        lean: options.lean,
        dirt_cover: options.dirt_cover,
        grime: options.grime,
        range: options.range,
        oblong: options.oblong,
        animate: options.animate,
        power: options.power,
        dirty: None,
        // Lamps and labels come from `sync_scene`.
        new_scene: true,
    };
    grid.sun = grid_sun(&canvas, grid.cell_size);
    let (grid, follow) = if options.follow {
        // The grids' bounce is per world unit, and the range in them.
        grid.sun = grid_sun(&canvas, 1.0);
        let mut follow = LightFollow::new(grid);
        follow.pixels_per_cell = options.pixels_per_cell;
        follow.range = canvas.range.map(|m| m * UNITS_PER_METRE);
        (Entity::PLACEHOLDER, Some(follow))
    } else {
        (commands.spawn(grid).id(), None)
    };

    commands.spawn(Sprite {
        image: canvas.images.albedo.clone(),
        custom_size: Some(Vec2::splat(WORLD)),
        ..default()
    });

    let mut camera = commands.spawn((
        MainCamera,
        Camera2d,
        Hdr,
        // TonyMcMapface and AgX need the `tonemapping_luts` feature.
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        RadianceCascades2d {
            view: options.view,
            upscale: options.upscale,
            shading: options
                .shading
                .then(|| swatches::shading(options.lean, options.dirt_cover)),
            ..RadianceCascades2d::new(grid)
        },
        light_surfaces(),
        PanCamera {
            zoom_factor: options.zoom,
            min_zoom: 0.125,
            max_zoom: 4.0,
            // The left and right buttons paint.
            mouse_pan_settings: MousePanSettings {
                enabled: true,
                button: PointerButton::Middle,
            },
            key_zoom_in: None,
            key_zoom_out: None,
            key_rotate_ccw: None,
            key_rotate_cw: None,
            ..default()
        },
        Transform::from_translation(options.centre.extend(0.0))
            .with_scale(Vec3::splat(options.zoom)),
        children![overlay_camera(options.labels)],
    ));
    if let Some(follow) = follow {
        camera.insert(follow);
    }

    commands.spawn((
        Hud,
        if options.hud {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
        Text::default(),
        TextFont::from_font_size(15.0),
        TextColor(Color::srgb(0.9, 0.9, 0.9)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            left: px(8),
            top: px(8),
            padding: UiRect::all(px(8)),
            ..default()
        },
    ));

    commands.insert_resource(canvas);
    commands.insert_resource(Brush {
        kind: kinds::WALL,
        radius: 3.0,
    });
}

/// Draws the labels over the main camera's finished image, after its
/// lighting and tonemapping, so the light never darkens them. A child of the
/// main camera, so it pans and zooms with it.
fn overlay_camera(shown: bool) -> impl Bundle {
    (
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            is_active: shown,
            ..default()
        },
        // HDR like the main camera, so they share its image; it's tonemapped
        // already.
        Hdr,
        Tonemapping::None,
        RenderLayers::layer(OVERLAY_LAYER),
    )
}

/// Swaps the lamps and labels when the scene is switched or reset.
fn sync_scene(
    mut commands: Commands,
    mut canvas: ResMut<Canvas>,
    old: Query<Entity, Or<(With<Lamp>, With<SceneLabel>, With<SwatchSprite>)>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    if !canvas.new_scene {
        return;
    }
    canvas.new_scene = false;
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let contents = canvas.scene.build();
    spawn_lamps(&mut commands, &contents.lamps, &mut meshes, &mut materials);
    spawn_swatches(&mut commands, &mut images, &contents.swatches, canvas.grime);
    for label in contents.labels {
        commands.spawn((
            SceneLabel,
            Text2d::new(format!("{}\n{}", label.title, label.detail)),
            TextFont::from_font_size(22.0),
            TextColor(Color::srgb(0.95, 0.95, 0.9)),
            Text2dShadow::default(),
            Anchor::TOP_LEFT,
            Transform::from_translation(canvas_to_world(label.at).extend(10.0)),
            RenderLayers::layer(OVERLAY_LAYER),
        ));
    }
}

/// With `--screenshot`: saves a frame once the light has settled, prints
/// the frame time, then exits.
fn capture(
    options: Res<Options>,
    diagnostics: Res<DiagnosticsStore>,
    mut frame: Local<u32>,
    mut worst: Local<f32>,
    time: Res<Time>,
    capturing: Query<(), With<Capturing>>,
    lit: Query<&RadianceCascades2d>,
    grids: Query<&LightGrid>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(path) = &options.screenshot else {
        return;
    };
    *frame += 1;
    // The first frames build engines and go fullscreen.
    if *frame > 60 {
        *worst = worst.max(time.delta_secs() * 1e3);
    }
    if *frame == options.frames {
        if let Some(ms) = diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
            .and_then(|d| d.average())
        {
            println!(
                "frame time {ms:.1} ms ({:.0} fps), worst {:.1} ms",
                1000.0 / ms,
                *worst
            );
        }
        for grid in lit.iter().filter_map(|camera| grids.get(camera.grid).ok()) {
            println!("grid {}x{} cells", grid.size.x, grid.size.y);
        }
        // GPU time of each pass that records it (the composite, bloom,
        // tonemapping).
        for diagnostic in diagnostics.iter() {
            let path = diagnostic.path().as_str();
            if path.ends_with("elapsed_gpu")
                && let Some(ms) = diagnostic.average()
            {
                println!("{path}: {ms:.3} ms");
            }
        }
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
    } else if *frame > options.frames + 2 && capturing.is_empty() {
        exit.write(AppExit::Success);
    }
}

/// The grid at `CELL_SIZES[cell_size]`: as wide as the canvas, and as high,
/// or with `oblong` (height over width) only as many rows as a screen that
/// shape needs, rounded up to a side a grid can have. Centred on the
/// canvas, so an oblong grid lights a band across its middle.
fn grid_size(cell_size: usize, oblong: Option<f32>) -> UVec2 {
    let n = (WORLD / CELL_SIZES[cell_size]) as u32;
    let rows = oblong.map_or(n, |h| {
        let want = (n as f32 * h).ceil() as u32;
        want.next_power_of_two()
            .min(want.next_multiple_of(SIDE_STEP))
            .clamp(4, n)
    });
    UVec2::new(n, rows)
}

/// A range in metres as grid cells of `cell_size` world units.
fn range_cells(metres: Option<f32>, cell_size: f32) -> Option<u32> {
    metres.map(|m| (m * UNITS_PER_METRE / cell_size).ceil().max(1.0) as u32)
}

/// The digit keys' brushes; `Tab` cycles through every kind.
const DIGITS: [(KeyCode, Kind); 9] = [
    (KeyCode::Digit0, kinds::FLOOR),
    (KeyCode::Digit1, kinds::WARM_LAMP),
    (KeyCode::Digit2, kinds::CYAN_LAMP),
    (KeyCode::Digit3, kinds::PINK_LAMP),
    (KeyCode::Digit4, kinds::WALL),
    (KeyCode::Digit5, kinds::GLASS),
    (KeyCode::Digit6, kinds::SMOKE),
    (KeyCode::Digit7, kinds::GLOW),
    (KeyCode::Digit8, kinds::SPACE),
];

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut brush: ResMut<Brush>,
    mut canvas: ResMut<Canvas>,
    mut grids: Query<&mut LightGrid>,
    mut follows: Query<&mut LightFollow>,
    mut cameras: Query<&mut RadianceCascades2d>,
    mut overlays: Query<&mut Camera, (Without<MainCamera>, Without<LightSurfaceCamera>)>,
) {
    for (key, kind) in DIGITS {
        if input.just_pressed(key) {
            brush.kind = kind;
        }
    }
    if input.just_pressed(KeyCode::Tab) {
        let step = if input.pressed(KeyCode::ShiftLeft) {
            KIND_COUNT as Kind - 1
        } else {
            1
        };
        brush.kind = (brush.kind + step) % KIND_COUNT as Kind;
    }
    if input.just_pressed(KeyCode::Comma) {
        brush.radius = (brush.radius / 1.5).max(0.5);
    }
    if input.just_pressed(KeyCode::Period) {
        brush.radius = (brush.radius * 1.5).min(96.0);
    }
    // The grid follows the cell size in `rebuild`: nothing to redraw.
    // Following grids change their pixels a cell instead.
    let finer = input.just_pressed(KeyCode::BracketLeft);
    let coarser = input.just_pressed(KeyCode::BracketRight);
    for mut follow in &mut follows {
        if finer {
            follow.pixels_per_cell = (follow.pixels_per_cell / 2.0).max(1.0);
        }
        if coarser {
            follow.pixels_per_cell = (follow.pixels_per_cell * 2.0).min(32.0);
        }
    }
    if follows.is_empty() && finer && canvas.cell_size > 0 {
        canvas.cell_size -= 1;
    }
    if follows.is_empty() && coarser && canvas.cell_size + 1 < CELL_SIZES.len() {
        canvas.cell_size += 1;
    }
    if input.just_pressed(KeyCode::KeyC) {
        canvas.kinds.fill(kinds::FLOOR);
        canvas.touch_all();
    }
    if input.just_pressed(KeyCode::KeyR) {
        let scene = canvas.scene;
        canvas.load(scene);
    }
    if input.just_pressed(KeyCode::KeyM) {
        canvas.animate = !canvas.animate;
    }
    if input.just_pressed(KeyCode::KeyP) {
        canvas.power = !canvas.power;
    }
    if input.just_pressed(KeyCode::KeyT) {
        let scene = canvas.scene.next();
        canvas.sky = scene.sky();
        canvas.load(scene);
    }
    if input.just_pressed(KeyCode::KeyO) {
        canvas.sky = canvas.sky.next();
    }
    if input.just_pressed(KeyCode::KeyL) {
        let at = RANGES.iter().position(|&r| r == canvas.range);
        canvas.range = RANGES[at.map_or(0, |i| (i + 1) % RANGES.len())];
    }
    // J turns the sun anticlockwise on screen, K clockwise.
    let turn = f32::from(u8::from(input.pressed(KeyCode::KeyK)))
        - f32::from(u8::from(input.pressed(KeyCode::KeyJ)));
    if turn != 0.0 {
        canvas.sun_angle = (canvas.sun_angle + turn * SUN_TURN * time.delta_secs())
            .rem_euclid(std::f32::consts::TAU);
    }
    if input.just_pressed(KeyCode::KeyH) {
        canvas.bounce = !canvas.bounce;
    }
    if input.just_pressed(KeyCode::KeyG) {
        canvas.gi = !canvas.gi;
    }
    if input.just_pressed(KeyCode::KeyF) {
        canvas.only_seen = !canvas.only_seen;
    }
    if input.just_pressed(KeyCode::KeyY) {
        canvas.fog = !canvas.fog;
    }
    if input.just_pressed(KeyCode::KeyX) {
        canvas.shading = !canvas.shading;
    }
    if input.just_pressed(KeyCode::KeyE) {
        canvas.lean = !canvas.lean;
    }
    let shading = canvas
        .shading
        .then(|| swatches::shading(canvas.lean, canvas.dirt_cover));
    for mut camera in &mut cameras {
        if camera.shading != shading {
            camera.shading = shading;
        }
    }
    if input.just_pressed(KeyCode::KeyI) {
        for mut overlay in &mut overlays {
            overlay.is_active = !overlay.is_active;
        }
    }

    // Following grids take theirs from the follow, every frame.
    for mut follow in &mut follows {
        follow.range = canvas.range.map(|m| m * UNITS_PER_METRE);
        set_grid(&mut follow.grid, &canvas, &input, 1.0, None);
    }
    if follows.is_empty() {
        let range = range_cells(canvas.range, CELL_SIZES[canvas.cell_size]);
        for mut grid in &mut grids {
            let cell_size = grid.cell_size;
            set_grid(&mut grid, &canvas, &input, cell_size, range);
        }
    }
    for mut camera in &mut cameras {
        if input.just_pressed(KeyCode::KeyV) {
            camera.view = match camera.view {
                LightView::Lit => LightView::Light,
                LightView::Light => LightView::Emission,
                LightView::Emission => LightView::Absorption,
                LightView::Absorption => LightView::Unlit,
                LightView::Unlit => LightView::Lit,
            };
        }
        if input.just_pressed(KeyCode::KeyU) {
            camera.upscale = match camera.upscale {
                Upscale::WallAware => Upscale::Bilinear,
                Upscale::Bilinear => Upscale::Nearest,
                Upscale::Nearest => Upscale::WallAware,
            };
        }
        if input.just_pressed(KeyCode::Minus) {
            camera.exposure /= 1.25;
        }
        if input.just_pressed(KeyCode::Equal) {
            camera.exposure *= 1.25;
        }
    }
}

/// Applies the canvas's sun and light range to a grid of `cell_size` world
/// units (1 for a follow's, whose bounce is per world unit), and the keys
/// that change its settings.
fn set_grid(
    grid: &mut LightGrid,
    canvas: &Canvas,
    input: &ButtonInput<KeyCode>,
    cell_size: f32,
    range: Option<u32>,
) {
    let sun = grid_sun(canvas, cell_size);
    if grid.sun != sun {
        grid.sun = sun;
    }
    let bounce = canvas.gi.then_some(Bounce {
        scatter: if canvas.fog { 1.0 } else { 0.0 },
        ..Bounce::default()
    });
    if grid.bounce != bounce {
        grid.bounce = bounce;
    }
    if grid.only_seen != canvas.only_seen {
        grid.only_seen = canvas.only_seen;
    }
    if grid.settings.range != range {
        grid.settings.range = range;
    }
    if input.any_just_pressed([KeyCode::KeyO, KeyCode::KeyT]) {
        grid.edge = canvas.sky.ring();
    }
    if input.just_pressed(KeyCode::KeyB) {
        grid.settings.blur = !grid.settings.blur;
    }
    if input.just_pressed(KeyCode::KeyN) {
        grid.settings.near_field = !grid.settings.near_field;
    }
    if input.just_pressed(KeyCode::KeyQ) {
        grid.only_quadrant = match grid.only_quadrant {
            None => Some(Quadrant::ALL[0]),
            Some(q) if q.index() < 3 => Some(Quadrant::ALL[q.index() as usize + 1]),
            Some(_) => None,
        };
    }
}

/// Writes the changed part of the canvas into its images, and sizes the
/// grid for the cell size. Neither redraws the grid's inputs: the GPU does
/// that every frame from the layer.
fn rebuild(
    mut canvas: ResMut<Canvas>,
    mut images: ResMut<Assets<Image>>,
    mut grids: Query<&mut LightGrid>,
    follows: Query<(), With<LightFollow>>,
) {
    let size = grid_size(canvas.cell_size, canvas.oblong);
    let cell_size = CELL_SIZES[canvas.cell_size];
    // Following grids are sized by their follow.
    for mut grid in grids.iter_mut().filter(|_| follows.is_empty()) {
        if grid.size != size || grid.cell_size != cell_size {
            grid.size = size;
            grid.cell_size = cell_size;
        }
    }
    if let Some((min, max)) = canvas.dirty.take() {
        write_canvas(&canvas.kinds, &canvas.images, &mut images, min, max);
    }
}

fn hud(
    diagnostics: Res<DiagnosticsStore>,
    brush: Res<Brush>,
    canvas: Res<Canvas>,
    grids: Query<&LightGrid>,
    cameras: Query<(&RadianceCascades2d, Option<&LightFollow>)>,
    mut text: Query<&mut Text, With<Hud>>,
) {
    let (Ok((camera, follow)), Ok(mut text)) = (cameras.single(), text.single_mut()) else {
        return;
    };
    let Ok(grid) = grids.get(camera.grid) else {
        return;
    };
    let sizing = match follow {
        Some(follow) => format!(
            "following the camera at {} px a cell{}",
            follow.pixels_per_cell,
            camera
                .crossfade
                .map_or(String::new(), |(_, w)| format!(", crossfading {w:.2}"))
        ),
        None => "over the canvas".into(),
    };
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let on = |b: bool| if b { "on" } else { "off" };
    let quadrant = match grid.only_quadrant {
        Some(q) => format!("{} only", q.index()),
        None => "all".into(),
    };
    // The range rounds up to 2^stop cells; light ends between that and
    // three times it, depending on where a cell sits between the columns.
    let range = match canvas.range {
        Some(m) => {
            let stop = grid.settings.cut(grid.size.x).stop;
            let metres = |cells: u32| cells as f32 * grid.cell_size / UNITS_PER_METRE;
            format!(
                "{m} m (levels 0-{}, light ends {}-{} m)",
                stop - 1,
                metres(1 << stop),
                metres(3 << stop)
            )
        }
        None => format!("whole grid ({} levels)", top_level(grid.size.max_element())),
    };
    text.0 = format!(
        "{fps:.0} fps, {ms:.1} ms a frame    scene {scene:?}  T\n\
         grid {w}x{h} cells of {cell} units ({metres} m) {sizing}  [ ]\n\
         light range {range}  L\n\
         view {view:?}  V    upscale {upscale:?}  U    exposure {exposure:.2}  - =\n\
         quadrants {quadrant}  Q    blur {blur}  B    near field {near}  N    sky {sky:?}  O\n\
         sun at {sun:.0}°  J K    sun bounce {bounce}  H\n\
         bounce light {gi}  G    glowing smoke {fog}  Y    surface shading {shading}  X    lean {lean}  E\n\
         lamps move and flicker: {animate}  M    mains power {power}  P    lights {lights}  F\n\
         brush {brush} radius {radius:.1}  1-8, 0 eraser, Tab all kinds, , .\n\
         left paints, right erases, C clears, R resets, I labels\n\
         WASD or middle drag pans, wheel zooms",
        scene = canvas.scene,
        w = grid.size.x,
        h = grid.size.y,
        cell = grid.cell_size,
        metres = grid.cell_size / UNITS_PER_METRE,
        sky = canvas.sky,
        sun = canvas.sun_angle.to_degrees(),
        bounce = on(canvas.bounce),
        gi = on(canvas.gi),
        lights = if canvas.only_seen {
            "only what's in view"
        } else {
            "the whole grid"
        },
        fog = on(canvas.fog),
        shading = on(canvas.shading),
        lean = on(canvas.lean),
        animate = on(canvas.animate),
        power = on(canvas.power),
        view = camera.view,
        upscale = camera.upscale,
        exposure = camera.exposure,
        blur = on(grid.settings.blur),
        near = on(grid.settings.near_field),
        brush = kinds::info(brush.kind).name,
        radius = brush.radius,
    );
}

/// Pans and zooms the camera for `--pan` and `--sweep`.
fn autopilot(
    options: Res<Options>,
    time: Res<Time>,
    mut cameras: Query<(&mut Transform, &mut PanCamera)>,
) {
    let t = time.elapsed_secs();
    for (mut transform, mut pan) in &mut cameras {
        if options.pan != 0.0 {
            transform.translation.x = options.centre.x + options.pan * t;
        }
        if let Some(period) = options.sweep {
            let turn = t / period * std::f32::consts::TAU;
            pan.zoom_factor = options.zoom * turn.sin().exp2();
        }
    }
}
