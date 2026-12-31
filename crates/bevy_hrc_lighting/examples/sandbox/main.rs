//! Paint lights, walls, glass and smoke and see them lit by holographic
//! radiance cascades, through the Bevy plugin.
//!
//! ```text
//! cargo run -p bevy_hrc_lighting --example sandbox
//! ```
//!
//! It starts on the gallery: nine bays, each showing one thing the lighting
//! does, with a label saying what and which keys go with it. The panel's
//! Scene menu switches to nine more, to rooms with people and furniture, to
//! two rooms and a corridor, and to a U-shaped hull in open space. Paint over any of them.
//!
//! - [`canvas`]: the painting and the images made from it.
//! - [`kinds`]: what a canvas cell can be.
//! - [`scenes`]: the pictures it starts from.
//! - [`lamps`]: lamps that move, flicker and follow the power.
//! - [`sky`]: light from outside the grid.
//! - [`smoke`]: clouds of coloured smoke.
//! - [`settings`]: everything that can be changed while it runs, and keys.
//! - [`panel`]: the panel of controls for them.
//! - [`fps`]: its graph of the frame rate.
//!
//! A light range (`L`, `--range`) is in metres, at 16 world units a metre,
//! and turned into cells for the grid's cell size. The panel says what each
//! setting does and its key while the mouse is over it; how it starts is in
//! [`options`].
//!
//! It also runs in browsers with WebGPU: `scripts/build-site.sh` builds the
//! project's web page around it.

mod canvas;
mod fps;
mod kinds;
mod lamps;
mod options;
mod panel;
mod scenes;
mod settings;
mod sky;
mod smoke;
mod swatches;

use std::time::Duration;

use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::camera_controller::pan_camera::{
    MousePanSettings, PanCamera, PanCameraPlugin, ZoomTarget,
};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::picking::pointer::PointerButton;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Capturing, Screenshot, save_to_disk};
use bevy::sprite::{Anchor, Text2dShadow};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{MonitorSelection, PresentMode, WindowMode};
use bevy::winit::WinitSettings;
use bevy_hrc_lighting::{
    GlowImage, LightDirection, LightFollow, LightGrid, LightLayer, LightLayerSurface,
    LightSurfaceCamera, LightingPlugin, RadianceCascades2d,
};
use hrc_lighting::Bounce;
use hrc_lighting::scene::SIDE_STEP;

use canvas::{Canvas, canvas_images, canvas_to_world, write_canvas};
use lamps::{Lamp, animate_lamps, spawn_lamps, steady_lamps};
use options::{CELL_SIZES, Options, START_ZOOM};
use panel::{PanelPlugin, PointerOnPanel};
use scenes::SceneChoice;
use settings::{Drag, Settings, cell_units};
use sky::{Sky, grid_sun};
use smoke::{Smoke, spawn_clouds};
use swatches::{SwatchSprite, light_surfaces, spawn_swatches};

/// The canvas's side in world units.
pub const WORLD: f32 = 2048.0;
/// The canvas's side in cells.
pub const FINE: u32 = 1024;
/// World units per metre, for light ranges: the cell sizes are ⅛, ¼, ½ and
/// 1 m, and the canvas is 128 m across.
pub const UNITS_PER_METRE: f32 = 16.0;
/// What only the overlay camera draws: the labels, over the lit image.
const OVERLAY_LAYER: usize = 1;

fn main() {
    let options = Options::parse();
    let mode = if options.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
    } else {
        WindowMode::Windowed
    };
    let present_mode = present_mode(!options.vsync);
    let time = options
        .step
        .map_or_else(TimeUpdateStrategy::default, |step| {
            TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(step))
        });
    App::new()
        .insert_resource(Settings::from(&options))
        .insert_resource(time)
        .insert_resource(options)
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "HRC lighting sandbox".into(),
                    resolution: (1920, 1080).into(),
                    present_mode,
                    mode,
                    // In a browser: the page's canvas, as big as its place.
                    canvas: Some("#sandbox".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            }),
            LightingPlugin,
            PanCameraPlugin,
            PanelPlugin,
            FrameTimeDiagnosticsPlugin::default(),
            // GPU time per pass, printed with `--screenshot`.
            bevy::render::diagnostic::RenderDiagnosticsPlugin,
        ))
        .insert_resource(ClearColor(Color::BLACK))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                settings::keys,
                (apply, cap_frames).run_if(resource_changed::<Settings>),
                mouse_view,
                autopilot,
                canvas::paint,
                write_painting,
                sync_scene,
                animate_lamps,
                steady_lamps,
                swatches::drive,
                smoke::churn,
                capture,
            )
                .chain(),
        )
        .run();
}

fn present_mode(uncapped: bool) -> PresentMode {
    if uncapped {
        PresentMode::AutoNoVsync
    } else {
        PresentMode::AutoVsync
    }
}

/// Has frames wait for the display, or not.
fn cap_frames(
    settings: Res<Settings>,
    mut window: Single<&mut Window>,
    mut updates: ResMut<WinitSettings>,
) {
    let mode = present_mode(settings.uncapped);
    if window.present_mode == mode && !settings.is_added() {
        return;
    }
    window.present_mode = mode;
    // Otherwise it's held to 60 while another window has the focus.
    *updates = if settings.uncapped {
        WinitSettings::continuous()
    } else {
        WinitSettings::game()
    };
}

/// The camera that's lit and painted through.
#[derive(Component)]
pub struct MainCamera;

/// The camera that draws the labels and the panel.
#[derive(Component)]
struct OverlayCamera;

/// A scene's label: replaced with the scene.
#[derive(Component)]
struct SceneLabel;

/// Spawns everything. What the settings decide is set by [`apply`] in the
/// first update.
fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    options: Res<Options>,
    settings: Res<Settings>,
) {
    let contents = settings.scene.build();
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
    let mut grid = LightGrid::new(
        grid_size(settings.cell_size, options.oblong),
        cell_units(&settings),
    );
    // Lamps and glowing gas drawn from the painting, not the coarser grid.
    grid.glow = Some(GlowImage {
        image: images.glow.clone(),
        min: Vec2::splat(-WORLD / 2.0),
        max: Vec2::splat(WORLD / 2.0),
    });
    let (grid, follow) = if settings.follow {
        (Entity::PLACEHOLDER, Some(LightFollow::new(grid)))
    } else {
        (commands.spawn(grid).id(), None)
    };

    commands.spawn(Sprite {
        image: images.albedo.clone(),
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
        RadianceCascades2d::new(grid),
        light_surfaces(),
        PanCamera {
            zoom_factor: options.zoom,
            min_zoom: 0.125,
            max_zoom: 4.0,
            zoom_target: ZoomTarget::Cursor,
            key_zoom_in: None,
            key_zoom_out: None,
            key_rotate_ccw: None,
            key_rotate_cw: None,
            // Until `mouse_view` first runs: the default is the left button,
            // which paints.
            mouse_pan_settings: MousePanSettings {
                enabled: true,
                button: PointerButton::Middle,
            },
            ..default()
        },
        Transform::from_translation(options.centre.extend(0.0))
            .with_scale(Vec3::splat(options.zoom)),
        children![overlay_camera()],
    ));
    if let Some(follow) = follow {
        camera.insert(follow);
    }

    commands.insert_resource(Canvas {
        kinds: contents.kinds,
        images,
        scene: settings.scene,
        dirty: None,
        // Lamps and labels come from `sync_scene`.
        new_scene: true,
    });
}

/// Draws the labels and the panel over the main camera's finished image,
/// after its lighting and tonemapping, so the light never darkens them. A
/// child of the main camera, so labels pan and zoom with it.
fn overlay_camera() -> impl Bundle {
    (
        OverlayCamera,
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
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
    options: Res<Options>,
    settings: Res<Settings>,
    mut canvas: ResMut<Canvas>,
    old: Query<
        Entity,
        Or<(
            With<Lamp>,
            With<SceneLabel>,
            With<SwatchSprite>,
            With<Smoke>,
        )>,
    >,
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
    spawn_swatches(
        &mut commands,
        &mut images,
        &contents.swatches,
        options.grime,
    );
    spawn_clouds(&mut commands, &mut images, &contents.clouds);
    for label in contents.labels {
        commands.spawn((
            SceneLabel,
            Text2d::new(format!("{}\n{}", label.title, label.detail)),
            TextFont::from_font_size(22.0),
            TextColor(Color::srgb(0.95, 0.95, 0.9)),
            Text2dShadow::default(),
            Anchor::TOP_LEFT,
            Transform::from_translation(canvas_to_world(label.at).extend(10.0))
                .with_scale(Vec3::splat(canvas.scene.view().zoom / START_ZOOM)),
            shown(settings.labels),
            RenderLayers::layer(OVERLAY_LAYER),
        ));
    }
}

fn shown(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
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
    }
    let last = options.frames + options.shots;
    if (options.frames..last).contains(&*frame) {
        let path = if options.shots > 1 {
            let (name, kind) = path.rsplit_once('.').unwrap_or((path, "png"));
            format!("{name}-{:02}.{kind}", *frame - options.frames)
        } else {
            path.clone()
        };
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    } else if *frame > last + 1 && capturing.is_empty() {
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

/// Passes the settings on to the grid, the cameras and the canvas.
fn apply(
    settings: Res<Settings>,
    options: Res<Options>,
    mut canvas: ResMut<Canvas>,
    mut grids: Query<&mut LightGrid>,
    mut follows: Query<&mut LightFollow>,
    mut lit: Query<&mut RadianceCascades2d>,
    mut overlays: Query<
        &mut Camera,
        (
            With<OverlayCamera>,
            Without<MainCamera>,
            Without<LightSurfaceCamera>,
        ),
    >,
    mut labels: Query<&mut Visibility, With<SceneLabel>>,
    mut sky: Local<Option<Sky>>,
    mut views: Query<(&mut Transform, &mut PanCamera), With<MainCamera>>,
) {
    if canvas.scene != settings.scene {
        // Scenes of the same size keep the view.
        let view = settings.scene.view();
        if view != canvas.scene.view() {
            for (mut transform, mut pan) in &mut views {
                transform.translation = view.centre.extend(transform.translation.z);
                pan.zoom_factor = view.zoom;
            }
        }
        canvas.load(settings.scene);
    }
    let new_sky = *sky != Some(settings.sky);
    *sky = Some(settings.sky);

    // Following grids take theirs from the follow, every frame.
    for mut follow in &mut follows {
        follow.pixels_per_cell = settings.pixels_per_cell;
        follow.range = settings.range.map(|m| m * UNITS_PER_METRE);
        set_grid(&mut follow.grid, &settings, 1.0, None, new_sky);
    }
    if follows.is_empty() {
        let size = grid_size(settings.cell_size, options.oblong);
        let cell_size = cell_units(&settings);
        // The range in metres as grid cells.
        let range = settings
            .range
            .map(|m| (m * UNITS_PER_METRE / cell_size).ceil().max(1.0) as u32);
        for mut grid in &mut grids {
            // The GPU redraws the grid's inputs from the layer every frame,
            // so a new size needs nothing else.
            if grid.size != size || grid.cell_size != cell_size {
                grid.size = size;
                grid.cell_size = cell_size;
            }
            set_grid(&mut grid, &settings, cell_size, range, new_sky);
        }
    }

    let shading = settings
        .shading
        .then(|| swatches::shading(&settings, options.dirt_cover));
    for mut lit in &mut lit {
        lit.view = settings.view;
        lit.upscale = settings.upscale;
        lit.exposure = settings.exposure;
        if lit.shading != shading {
            lit.shading = shading;
        }
    }
    for mut overlay in &mut overlays {
        overlay.is_active = settings.labels || options.hud;
    }
    for mut label in &mut labels {
        *label = shown(settings.labels);
    }
}

/// Applies the settings to a grid of `cell_size` world units (1 for a
/// follow's, whose bounce is per world unit).
fn set_grid(
    grid: &mut LightGrid,
    settings: &Settings,
    cell_size: f32,
    range: Option<u32>,
    new_sky: bool,
) {
    grid.sun = grid_sun(settings, cell_size);
    grid.bounce = settings.gi.then_some(Bounce {
        scatter: if settings.fog { 1.0 } else { 0.0 },
        ..Bounce::default()
    });
    grid.only_seen = settings.only_seen;
    grid.only_quadrant = settings.quadrant;
    grid.settings.range = range;
    grid.settings.blur = settings.blur;
    grid.settings.near_field = settings.near_field;
    // Where light comes from, for bounce light and surface shading.
    grid.settings.direction = if settings.spread {
        LightDirection::MeanAndSpread
    } else {
        LightDirection::Mean
    };
    // Only where there's light for it: rays take twice the memory.
    grid.settings.aimed = settings.aimed && settings.scene == SceneChoice::Torches;
    if new_sky {
        grid.edge = settings.sky.ring();
    }
}

/// Lets the mouse move and zoom the view, except from over the panel. The
/// middle button always moves it; the left one does if it doesn't paint.
fn mouse_view(
    settings: Res<Settings>,
    on_panel: Res<PointerOnPanel>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut cameras: Query<&mut PanCamera>,
) {
    let left = settings.drag == Drag::Pan && !mouse.pressed(MouseButton::Middle);
    for mut camera in &mut cameras {
        camera.zoom_speed = if on_panel.0 { 0.0 } else { 0.1 };
        camera.mouse_pan_settings = MousePanSettings {
            enabled: !on_panel.0,
            button: if left {
                PointerButton::Primary
            } else {
                PointerButton::Middle
            },
        };
    }
}

/// Writes the changed part of the canvas into its images.
fn write_painting(mut canvas: ResMut<Canvas>, mut images: ResMut<Assets<Image>>) {
    if let Some((min, max)) = canvas.dirty.take() {
        write_canvas(&canvas.kinds, &canvas.images, &mut images, min, max);
    }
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
