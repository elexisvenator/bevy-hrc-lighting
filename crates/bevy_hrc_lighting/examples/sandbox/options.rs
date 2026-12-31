//! Command-line options.

use bevy::prelude::*;
use bevy_hrc_lighting::{LightView, Upscale};

use crate::scenes::SceneChoice;
use crate::sky::{START_SUN_ANGLE, Sky};
use crate::swatches::Shadows;

/// Light grid cell sizes to pick from, in world units: grids of 1024² to
/// 128².
pub const CELL_SIZES: [f32; 4] = [2.0, 4.0, 8.0, 16.0];
/// Starts at 512² cells, about two screen pixels each at the start zoom.
pub const START_CELL: usize = 1;
/// World units per screen pixel at the start: the canvas fits a 1080p
/// window.
pub const START_ZOOM: f32 = 2.0;
/// The world point at the window's centre at the start.
pub const START_CENTRE: Vec2 = Vec2::new(-120.0, 0.0);

/// How the sandbox starts, from the command line, or in a browser from the
/// page's address (`?scene=materials&gi`):
///
/// ```text
/// --cell 0-3                  grid cell size (index into CELL_SIZES)
/// --view lit|light|emission|absorption|unlit
/// --upscale wall|bilinear|nearest
/// --zoom F                    world units per screen pixel
/// --centre X,Y                world point at the window's centre
/// --scene gallery|materials|shadows|torches|demo|u
///                             nine bays of features, nine of bounce light
///                             and surfaces, rooms with people and furniture,
///                             the same with torches and headlights, two
///                             rooms, or a U-shaped hull in space
/// --sky dark|sun|planet|sun+planet|sun-ring
///                             light from outside (each scene has its own);
///                             sun-ring is the sun in the edge ring, to compare
/// --sun                       the same as --sky sun
/// --sun-angle DEGREES         towards the sun, anticlockwise from screen right
///                             (200: left and a little up)
/// --no-bounce                 sunlit floors don't light their rooms
/// --gi                        bounce light off walls (`G`)
/// --light-all                 light the whole grid every frame, not only
///                             what's in view (`F`)
/// --no-fog                    smoke doesn't glow in light that crosses it
///                             (`Y`; only with bounce light)
/// --no-shading                light every pixel as flat matte floor, with
///                             no normal maps, shine or the rest (`X`)
/// --no-lean                   shade with light from four fixed directions,
///                             not from where its lamps are (`E`)
/// --no-spread                 don't keep how far light spreads (`/`), so
///                             all lamps' shadows are as soft
/// --no-aimed                  torches, headlights and screens shine all
///                             round (`;`)
/// --no-steady                 lamps that move have crisp edges, and their
///                             light shimmers (`'`)
/// --no-smoke                  no clouds of coloured smoke in the bounce light
///                             bay
/// --no-shadows                people and furniture cast none (`9`)
/// --shadow-length F           lamps' shadows' length over what casts them's
///                             height (1)
/// --sun-shadow-length F       the same for the sun's (2)
/// --shadow-softness F         how soft lamps' shadows are, 0 to 1 (0.2),
///                             with --no-spread
/// --grime                     dirty the control desk
/// --dirt-cover N              how much of a screen's glow dirt hides, 0 to 1
/// --range METRES              how far light travels (16 units a metre)
/// --no-blur, --no-near-field  turn the engine's blur or near field off
/// --still                     the lamps don't move or flicker (`M`)
/// --power-cut                 start with the mains off (`P`)
/// --follow                    light the view with grids that follow the camera
///                             (cell size from the zoom, `[ ]` set pixels a cell)
/// --pixels-per-cell N         follow the camera, with cells of about N screen
///                             pixels, a power of two (4)
/// --no-hud                    hide the text
/// --no-labels                 hide the scene's labels
/// --no-vsync                  don't wait for the display, to time frames (`\`)
/// --fullscreen                borderless fullscreen at the monitor's resolution
/// --oblong W:H                light only a band of the canvas shaped like a
///                             W:H screen (16:9, 3:2), on an oblong grid
/// --screenshot PATH           save one frame as PNG, print the frame time
///                             and exit
/// --frames N                  frames to run before the screenshot (30)
/// --shots N                   save N frames in a row, PATH numbered (1)
/// --step SECONDS              have each frame take this long whatever it
///                             takes, so pictures come out the same each time
/// --pan UNITS                 move the camera right this many world units a
///                             second (to watch for shimmer)
/// --sweep SECONDS             zoom in and out by up to 2x and back over this
///                             long (to watch crossfades)
/// ```
#[derive(Resource, Clone)]
pub struct Options {
    pub cell: usize,
    pub view: LightView,
    pub upscale: Upscale,
    pub zoom: f32,
    pub centre: Vec2,
    pub scene: SceneChoice,
    pub sky: Option<Sky>,
    pub sun_angle: f32,
    pub bounce: bool,
    pub gi: bool,
    /// Light only what's in view, not the whole grid.
    pub only_seen: bool,
    pub fog: bool,
    pub shading: bool,
    pub lean: bool,
    pub shadows: Shadows,
    pub spread: bool,
    pub aimed: bool,
    pub steady: bool,
    pub smoke: bool,
    pub grime: bool,
    pub dirt_cover: f32,
    pub range: Option<f32>,
    pub blur: bool,
    pub near_field: bool,
    pub hud: bool,
    pub labels: bool,
    pub vsync: bool,
    pub screenshot: Option<String>,
    pub frames: u32,
    /// Frames in a row to save.
    pub shots: u32,
    /// Seconds each frame counts as, if not how long it takes.
    pub step: Option<f32>,
    /// Borderless fullscreen at the monitor's own resolution.
    pub fullscreen: bool,
    /// Whether the lamps move and flicker.
    pub animate: bool,
    /// Whether the mains are on.
    pub power: bool,
    /// Grids that follow the camera, rather than one over the canvas.
    pub follow: bool,
    /// Screen pixels a cell of those.
    pub pixels_per_cell: f32,
    /// World units a second the camera moves right.
    pub pan: f32,
    /// Seconds the zoom takes to go in and out by up to 2x and back.
    pub sweep: Option<f32>,
    /// Light only a band of the canvas this high for its width, on an
    /// oblong grid, as for a screen of that shape.
    pub oblong: Option<f32>,
}

impl Options {
    pub fn parse() -> Self {
        let mut options = Self {
            cell: START_CELL,
            view: LightView::Lit,
            upscale: Upscale::WallAware,
            zoom: START_ZOOM,
            centre: START_CENTRE,
            scene: SceneChoice::Gallery,
            sky: None,
            sun_angle: START_SUN_ANGLE,
            bounce: true,
            gi: false,
            only_seen: true,
            fog: true,
            shading: true,
            lean: true,
            shadows: Shadows::default(),
            spread: true,
            aimed: true,
            steady: true,
            smoke: true,
            grime: false,
            dirt_cover: 1.0,
            range: None,
            blur: true,
            near_field: true,
            hud: true,
            labels: true,
            vsync: true,
            screenshot: None,
            frames: 30,
            shots: 1,
            step: None,
            fullscreen: false,
            oblong: None,
            animate: true,
            power: true,
            follow: false,
            pixels_per_cell: 4.0,
            pan: 0.0,
            sweep: None,
        };
        // The view is the scene's own, but for what's given.
        let (mut cell, mut zoom, mut centre) = (None, None, None);
        let mut args = arguments().into_iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().unwrap_or_else(|| panic!("{arg} needs a value"));
            match arg.as_str() {
                "--cell" => cell = Some(value().parse::<usize>().expect("--cell 0-3").min(3)),
                "--view" => {
                    options.view = match value().as_str() {
                        "light" => LightView::Light,
                        "emission" => LightView::Emission,
                        "absorption" => LightView::Absorption,
                        "unlit" => LightView::Unlit,
                        _ => LightView::Lit,
                    }
                }
                "--upscale" => {
                    options.upscale = match value().as_str() {
                        "bilinear" => Upscale::Bilinear,
                        "nearest" => Upscale::Nearest,
                        _ => Upscale::WallAware,
                    }
                }
                "--zoom" => zoom = Some(value().parse().expect("--zoom F")),
                "--fullscreen" => options.fullscreen = true,
                "--oblong" => {
                    let v = value();
                    let (w, h) = v.split_once(':').expect("--oblong W:H");
                    let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
                    options.oblong = Some(h / w);
                }
                "--centre" => {
                    let v = value();
                    let (x, y) = v.split_once(',').expect("--centre X,Y");
                    centre = Some(Vec2::new(x.parse().unwrap(), y.parse().unwrap()));
                }
                "--scene" => {
                    options.scene = match value().as_str() {
                        "u" => SceneChoice::U,
                        "demo" => SceneChoice::Demo,
                        "materials" => SceneChoice::Materials,
                        "shadows" => SceneChoice::Shadows,
                        "torches" => SceneChoice::Torches,
                        _ => SceneChoice::Gallery,
                    }
                }
                "--sky" => options.sky = Some(Sky::parse(&value())),
                "--sun" => options.sky = Some(Sky::Sun),
                "--sun-angle" => {
                    let degrees: f32 = value().parse().expect("--sun-angle DEGREES");
                    options.sun_angle = degrees.to_radians();
                }
                "--no-bounce" => options.bounce = false,
                "--gi" => options.gi = true,
                "--light-all" => options.only_seen = false,
                "--no-fog" => options.fog = false,
                "--no-shading" => options.shading = false,
                "--no-lean" => options.lean = false,
                "--no-spread" => options.spread = false,
                "--shots" => options.shots = value().parse().expect("--shots N"),
                "--step" => options.step = Some(value().parse().expect("--step SECONDS")),
                "--no-aimed" => options.aimed = false,
                "--no-steady" => options.steady = false,
                "--no-smoke" => options.smoke = false,
                "--no-shadows" => options.shadows.on = false,
                "--shadow-length" => {
                    options.shadows.length = value().parse().expect("--shadow-length F");
                }
                "--sun-shadow-length" => {
                    options.shadows.sun_length = value().parse().expect("--sun-shadow-length F");
                }
                "--shadow-softness" => {
                    options.shadows.softness = value().parse().expect("--shadow-softness F");
                }
                "--grime" => options.grime = true,
                "--dirt-cover" => {
                    options.dirt_cover = value().parse().expect("--dirt-cover 0 to 1");
                }
                "--range" => options.range = Some(value().parse().expect("--range METRES")),
                "--no-blur" => options.blur = false,
                "--no-near-field" => options.near_field = false,
                "--still" => options.animate = false,
                "--power-cut" => options.power = false,
                "--follow" => options.follow = true,
                "--pixels-per-cell" => {
                    options.follow = true;
                    options.pixels_per_cell = value().parse().expect("--pixels-per-cell N");
                }
                "--pan" => options.pan = value().parse().expect("--pan UNITS"),
                "--sweep" => options.sweep = Some(value().parse().expect("--sweep SECONDS")),
                "--no-hud" => options.hud = false,
                "--no-labels" => options.labels = false,
                "--no-vsync" => options.vsync = false,
                "--screenshot" => options.screenshot = Some(value()),
                "--frames" => options.frames = value().parse().expect("--frames N"),
                // Links pick up all sorts of things on their way.
                _ if cfg!(target_arch = "wasm32") => {}
                other => panic!("unknown option {other}"),
            }
        }
        let view = options.scene.view();
        options.cell = cell.unwrap_or(view.cell);
        options.zoom = zoom.unwrap_or(view.zoom);
        options.centre = centre.unwrap_or(view.centre);
        options
    }
}

/// The command line's arguments.
#[cfg(not(target_arch = "wasm32"))]
fn arguments() -> Vec<String> {
    std::env::args().skip(1).collect()
}

/// In a browser, the same options from the page's address:
/// `?scene=materials&gi` is `--scene materials --gi`. Pages come in all
/// sizes, so unless it says otherwise the whole scene is in view, beside the
/// panel.
#[cfg(target_arch = "wasm32")]
fn arguments() -> Vec<String> {
    /// A little more than the scenes' height, in units.
    const HEIGHT: f64 = 1900.0;
    /// How much of the left the panel covers, in pixels.
    const PANEL: f64 = 332.0;
    let Some(window) = web_sys::window() else {
        return Vec::new();
    };
    let height = window.inner_height().ok().and_then(|h| h.as_f64());
    let zoom = height
        .map_or(START_ZOOM.into(), |height| HEIGHT / height)
        .clamp(START_ZOOM.into(), 4.0);
    let centre = -PANEL / 2.0 * zoom;
    let search = window.location().search().unwrap_or_default();
    let given = search
        .trim_start_matches('?')
        .split('&')
        .filter(|option| !option.is_empty())
        .flat_map(|option| match option.split_once('=') {
            Some((name, value)) => vec![format!("--{name}"), value.to_string()],
            None => vec![format!("--{option}")],
        });
    // The last of an option counts.
    let fitted = [
        "--zoom".to_string(),
        zoom.to_string(),
        "--centre".to_string(),
        format!("{centre},0"),
    ];
    fitted.into_iter().chain(given).collect()
}
