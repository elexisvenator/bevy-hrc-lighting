//! What can be changed while the sandbox runs.
//!
//! Every setting is one entry in [`SECTIONS`]: its name, what it does, its
//! keys and how to read and write it. The panel draws its controls from
//! that table and [`keys`] reads its keys from it, so the two can't
//! disagree. Both only change [`Settings`]; `main` passes what changed on
//! to the lighting.

use bevy::prelude::*;
use bevy_hrc_lighting::{LightView, Upscale};
use hrc_lighting::reference::hrc::Quadrant;

use crate::kinds::{self, Kind};
use crate::options::{CELL_SIZES, Options};
use crate::scenes::SceneChoice;
use crate::sky::Sky;
use crate::swatches::Shadows;

/// Everything that can be changed while it runs.
#[derive(Resource, Clone, PartialEq)]
pub struct Settings {
    pub scene: SceneChoice,
    /// Whether the scene's labels are shown.
    pub labels: bool,
    /// Whether the lamps move and flicker.
    pub animate: bool,
    /// Whether the mains are on.
    pub power: bool,
    /// What dragging with the left button does.
    pub drag: Drag,
    pub brush: Kind,
    /// In canvas cells.
    pub brush_radius: f32,
    /// Whether light bounces off walls.
    pub gi: bool,
    /// Whether smoke glows in the light crossing it, with `gi`.
    pub fog: bool,
    pub sky: Sky,
    /// Towards the sun, in radians anticlockwise from the right of the screen.
    pub sun_angle: f32,
    /// Whether sunlit floors light their rooms.
    pub sun_bounce: bool,
    /// How far light travels, in metres; `None` across the whole grid.
    pub range: Option<f32>,
    pub exposure: f32,
    /// Whether pixels are shaded by their surface maps.
    pub shading: bool,
    /// Whether light is shaded as coming from where its lamps are, rather
    /// than from its wedge's middle.
    pub lean: bool,
    /// What people and furniture cast, with `shading`.
    pub shadows: Shadows,
    /// Keep how far light spreads (`LightDirection::MeanAndSpread`).
    pub spread: bool,
    /// Torches, headlights and screens shine one way
    /// (`hrc::Settings::aimed`), all round otherwise.
    pub aimed: bool,
    /// Lamps that move have edges that fade (`Shape::steady`), so their light
    /// doesn't shimmer.
    pub steady: bool,
    /// The bounce light bay's clouds of coloured smoke.
    pub smoke: bool,
    /// Whether frames come as fast as they can, not at the display's rate.
    pub uncapped: bool,
    /// Index into `CELL_SIZES`.
    pub cell_size: usize,
    /// Whether the grids follow the camera. Only set at the start.
    pub follow: bool,
    /// Screen pixels a cell of those.
    pub pixels_per_cell: f32,
    /// Whether only what's in view is lit, not the whole grid.
    pub only_seen: bool,
    pub upscale: Upscale,
    pub blur: bool,
    pub near_field: bool,
    pub view: LightView,
    /// Light from one quarter of the directions only.
    pub quadrant: Option<Quadrant>,
}

/// What dragging with the left button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Paint,
    Pan,
}

impl From<&Options> for Settings {
    fn from(options: &Options) -> Self {
        Self {
            scene: options.scene,
            labels: options.labels,
            animate: options.animate,
            power: options.power,
            drag: Drag::Paint,
            brush: kinds::WALL,
            brush_radius: 3.0,
            gi: options.gi,
            fog: options.fog,
            sky: options.sky.unwrap_or(options.scene.sky()),
            sun_angle: options.sun_angle,
            sun_bounce: options.bounce,
            range: options.range,
            exposure: 1.0,
            shading: options.shading,
            lean: options.lean,
            shadows: options.shadows,
            spread: options.spread,
            aimed: options.aimed,
            steady: options.steady,
            smoke: options.smoke,
            uncapped: !options.vsync,
            cell_size: options.cell,
            follow: options.follow,
            pixels_per_cell: options.pixels_per_cell,
            only_seen: options.only_seen,
            upscale: options.upscale,
            blur: options.blur,
            near_field: options.near_field,
            view: options.view,
            quadrant: None,
        }
    }
}

/// A setting in the panel.
pub struct Setting {
    pub name: &'static str,
    /// What it does, shown while the mouse is over it.
    pub about: &'static str,
    pub keys: Keys,
    pub control: Control,
    /// Whether it does anything with these settings, to leave it out.
    pub shown: fn(&Settings) -> bool,
}

/// The keys that change a setting.
#[derive(Clone, Copy)]
pub enum Keys {
    None,
    /// Flips a switch, or takes the next choice.
    Next(KeyCode, &'static str),
    /// The one before or less, and the one after or more.
    LessMore(KeyCode, KeyCode, &'static str),
}

impl Keys {
    /// As shown to people.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Next(_, name) | Self::LessMore(_, _, name) => Some(name),
        }
    }
}

/// How a setting is read and written, and so how it's drawn.
pub enum Control {
    Switch {
        get: fn(&Settings) -> bool,
        set: fn(&mut Settings, bool),
    },
    Choice {
        names: &'static [&'static str],
        get: fn(&Settings) -> usize,
        set: fn(&mut Settings, usize),
    },
    Slider {
        min: f32,
        max: f32,
        /// How much an arrow key changes it.
        step: f32,
        decimals: i32,
        /// Whether past the end is the beginning, as for an angle.
        wraps: bool,
        get: fn(&Settings) -> f32,
        set: fn(&mut Settings, f32),
    },
    /// The palette of what to paint.
    Palette,
}

/// A group of settings under a heading.
pub struct Section {
    pub name: &'static str,
    pub settings: &'static [Setting],
}

/// A setting by its place in [`SECTIONS`], for the panel to keep on its
/// widgets.
pub fn setting(section: usize, index: usize) -> &'static Setting {
    &SECTIONS[section].settings[index]
}

const SCENES: [SceneChoice; 6] = [
    SceneChoice::Gallery,
    SceneChoice::Materials,
    SceneChoice::Shadows,
    SceneChoice::Torches,
    SceneChoice::Demo,
    SceneChoice::U,
];
const SKIES: [Sky; 5] = [
    Sky::Dark,
    Sky::Sun,
    Sky::Planet,
    Sky::SunAndPlanet,
    Sky::SunInRing,
];
/// Light ranges to pick from, in metres.
const RANGES: [Option<f32>; 4] = [None, Some(10.0), Some(20.0), Some(40.0)];
const VIEWS: [LightView; 5] = [
    LightView::Lit,
    LightView::Light,
    LightView::Emission,
    LightView::Absorption,
    LightView::Unlit,
];
const UPSCALES: [Upscale; 3] = [Upscale::WallAware, Upscale::Bilinear, Upscale::Nearest];
const DRAGS: [Drag; 2] = [Drag::Paint, Drag::Pan];
/// Screen pixels a cell to pick from, for grids that follow the camera.
const PIXELS_PER_CELL: [f32; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

/// Where `value` is in `choices`; the first if it's none of them, as a
/// range from the command line can be.
fn place<T: PartialEq>(choices: &[T], value: &T) -> usize {
    choices.iter().position(|c| c == value).unwrap_or(0)
}

const ALWAYS: fn(&Settings) -> bool = |_| true;

pub const SECTIONS: &[Section] = &[
    Section {
        name: "Scene",
        settings: &[
            Setting {
                name: "Scene",
                about: "Feature gallery: nine rooms, each showing one thing the light \
                        does. Materials: bounce light, fog, normal maps, metal \
                        and more. People and furniture: rooms where they cast shadows. \
                        Torches and headlights: the same in the dark. \
                        Two rooms: a plain floor to paint on. Open space: a \
                        hull with windows. Changing scene clears what you've painted.",
                keys: Keys::Next(KeyCode::KeyT, "T"),
                control: Control::Choice {
                    names: &[
                        "Feature gallery",
                        "Materials",
                        "People and furniture",
                        "Torches and headlights",
                        "Two rooms",
                        "Open space",
                    ],
                    get: |s| place(&SCENES, &s.scene),
                    set: |s, i| {
                        let before = s.scene.view();
                        s.scene = SCENES[i];
                        s.sky = s.scene.sky();
                        if s.scene.view() != before {
                            s.cell_size = s.scene.view().cell;
                        }
                    },
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Moving lamps",
                about: "Lets lamps circle, swing and flicker, and the rover drive. \
                        Shadows follow at once: all the light is worked out again every \
                        frame.",
                keys: Keys::Next(KeyCode::KeyM, "M"),
                control: Control::Switch {
                    get: |s| s.animate,
                    set: |s, on| s.animate = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Mains power",
                about: "Turn it off to cut the power to some of the lamps. Red \
                        emergency lights take over.",
                keys: Keys::Next(KeyCode::KeyP, "P"),
                control: Control::Switch {
                    get: |s| s.power,
                    set: |s, on| s.power = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Labels",
                about: "Shows what each room is there to demonstrate.",
                keys: Keys::Next(KeyCode::KeyI, "I"),
                control: Control::Switch {
                    get: |s| s.labels,
                    set: |s, on| s.labels = on,
                },
                shown: ALWAYS,
            },
        ],
    },
    Section {
        name: "Paint",
        settings: &[
            Setting {
                name: "Left button",
                about: "What dragging with the left mouse button does. The right button \
                        always erases, the wheel zooms, and W A S D or the middle button \
                        move the view.",
                keys: Keys::None,
                control: Control::Choice {
                    names: &["Paints", "Moves the view"],
                    get: |s| place(&DRAGS, &s.drag),
                    set: |s, i| s.drag = DRAGS[i],
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Material",
                about: "What the brush paints. Hold the mouse over a colour to see what \
                        it is.",
                keys: Keys::None,
                control: Control::Palette,
                shown: ALWAYS,
            },
            Setting {
                name: "Brush size",
                about: "The brush's radius, in cells of the painting. Walls one cell \
                        thick still keep all the light out.",
                keys: Keys::LessMore(KeyCode::Comma, KeyCode::Period, ", ."),
                control: Control::Slider {
                    min: 0.5,
                    max: 48.0,
                    step: 1.0,
                    decimals: 1,
                    wraps: false,
                    get: |s| s.brush_radius,
                    set: |s, v| s.brush_radius = v,
                },
                shown: ALWAYS,
            },
        ],
    },
    Section {
        name: "Light",
        settings: &[
            Setting {
                name: "Bounce light",
                about: "Light bounces off walls and floors and picks up their colour, \
                        so a red wall tints the room beside it.",
                keys: Keys::Next(KeyCode::KeyG, "G"),
                control: Control::Switch {
                    get: |s| s.gi,
                    set: |s, on| s.gi = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Glowing smoke",
                about: "Smoke glows in the light that crosses it, so sunbeams show in \
                        haze. Needs bounce light.",
                keys: Keys::Next(KeyCode::KeyY, "Y"),
                control: Control::Switch {
                    get: |s| s.fog,
                    set: |s, on| s.fog = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Light outside",
                about: "What shines in from beyond the edge. Sun: direct sunlight with \
                        sharp shadows. Planet: a broad, dim glow from the left. Older \
                        sun: an earlier, softer way of doing the sun, to compare.",
                keys: Keys::Next(KeyCode::KeyO, "O"),
                control: Control::Choice {
                    names: &["None", "Sun", "Planet", "Sun and planet", "Older sun"],
                    get: |s| place(&SKIES, &s.sky),
                    set: |s, i| s.sky = SKIES[i],
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Sun direction",
                about: "Where the sun is, in degrees anticlockwise from the right of the \
                        screen. It needs a sun in Light outside.",
                keys: Keys::LessMore(KeyCode::KeyJ, KeyCode::KeyK, "J K"),
                control: Control::Slider {
                    min: 0.0,
                    max: 360.0,
                    step: 5.0,
                    decimals: 0,
                    wraps: true,
                    get: |s| s.sun_angle.to_degrees(),
                    set: |s, v| s.sun_angle = v.to_radians(),
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Sunlit floors glow",
                about: "Floors in the sun light the rest of their room, even with bounce \
                        light off.",
                keys: Keys::Next(KeyCode::KeyH, "H"),
                control: Control::Switch {
                    get: |s| s.sun_bounce,
                    set: |s, on| s.sun_bounce = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Aimed lights",
                about: "Torches, headlights and the desks' screens shine one way. It costs \
                        the same however many there are. Off, they shine all round.",
                keys: Keys::Next(KeyCode::Semicolon, ";"),
                control: Control::Switch {
                    get: |s| s.aimed,
                    set: |s, on| s.aimed = on,
                },
                shown: |s| s.scene == SceneChoice::Torches,
            },
            Setting {
                name: "Steady lamps",
                about: "Lamps that move fade at their edges, over a few cells, so their light \
                        doesn't shimmer. It costs next to nothing.",
                keys: Keys::Next(KeyCode::Quote, "'"),
                control: Control::Switch {
                    get: |s| s.steady,
                    set: |s, on| s.steady = on,
                },
                shown: |_| true,
            },
            Setting {
                name: "Coloured smoke",
                about: "Two clouds of smoke in the bounce light room, which light it in \
                        their colours. Needs bounce light and glowing smoke.",
                keys: Keys::None,
                control: Control::Switch {
                    get: |s| s.smoke,
                    set: |s, on| s.smoke = on,
                },
                shown: |s| s.scene == SceneChoice::Materials,
            },
            Setting {
                name: "Light range",
                about: "How far light travels before it's cut off. A shorter range costs \
                        less.",
                keys: Keys::Next(KeyCode::KeyL, "L"),
                control: Control::Choice {
                    names: &["No limit", "10 m", "20 m", "40 m"],
                    get: |s| place(&RANGES, &s.range),
                    set: |s, i| s.range = RANGES[i],
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Exposure",
                about: "How bright the picture is, as on a camera.",
                keys: Keys::LessMore(KeyCode::Minus, KeyCode::Equal, "- ="),
                control: Control::Slider {
                    min: 0.1,
                    max: 4.0,
                    step: 0.1,
                    decimals: 2,
                    wraps: false,
                    get: |s| s.exposure,
                    set: |s, v| s.exposure = v,
                },
                shown: ALWAYS,
            },
        ],
    },
    Section {
        name: "Surfaces",
        settings: &[
            Setting {
                name: "Surface detail",
                about: "Shades normal maps, roughness, metal, wet and dirt. Off, every \
                        surface is flat and matt. Best seen in the Materials \
                        scene.",
                keys: Keys::Next(KeyCode::KeyX, "X"),
                control: Control::Switch {
                    get: |s| s.shading,
                    set: |s, on| s.shading = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Exact directions",
                about: "Shades bumps from where their lamps are. Off, light only comes \
                        from four fixed directions. Needs surface detail.",
                keys: Keys::Next(KeyCode::KeyE, "E"),
                control: Control::Switch {
                    get: |s| s.lean,
                    set: |s, on| s.lean = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Low shadows",
                about: "Tables, crates and people cast short shadows on the floor and \
                        on anything lower, but not on walls. Taller things cast longer \
                        ones. Needs surface detail.",
                keys: Keys::Next(KeyCode::Digit9, "9"),
                control: Control::Switch {
                    get: |s| s.shadows.on,
                    set: |s, on| s.shadows.on = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Light spread",
                about: "Works out how wide lamps look from each spot, so low shadows are \
                        soft from long lamps and sharp from small ones. Off, they're all \
                        as soft, and the light is quicker to work out.",
                keys: Keys::Next(KeyCode::Slash, "/"),
                control: Control::Switch {
                    get: |s| s.spread,
                    set: |s, on| s.spread = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Shadow length",
                about: "How long lamps' low shadows are, for each unit of height of \
                        what casts them.",
                keys: Keys::None,
                control: Control::Slider {
                    min: 0.1,
                    max: 4.0,
                    step: 0.1,
                    decimals: 1,
                    wraps: false,
                    get: |s| s.shadows.length,
                    set: |s, v| s.shadows.length = v,
                },
                shown: |s| s.shadows.on,
            },
            Setting {
                name: "Shadow softness",
                about: "How soft lamps' low shadows get away from what casts them. The \
                        same for every lamp, however wide.",
                keys: Keys::None,
                control: Control::Slider {
                    min: 0.0,
                    max: 0.8,
                    step: 0.05,
                    decimals: 2,
                    wraps: false,
                    get: |s| s.shadows.softness,
                    set: |s, v| s.shadows.softness = v,
                },
                shown: |s| s.shadows.on && !s.spread,
            },
            Setting {
                name: "Sun shadow length",
                about: "The same as Shadow length, for the sun: longer for a lower sun.",
                keys: Keys::None,
                control: Control::Slider {
                    min: 0.0,
                    max: 8.0,
                    step: 0.25,
                    decimals: 1,
                    wraps: false,
                    get: |s| s.shadows.sun_length,
                    set: |s, v| s.shadows.sun_length = v,
                },
                shown: |s| s.shadows.on,
            },
        ],
    },
    Section {
        name: "Quality and speed",
        settings: &[
            Setting {
                name: "Uncapped frame rate",
                about: "Draws frames as fast as it can, rather than as often as the \
                        display shows them. The graph then shows what the settings cost, \
                        but the picture can tear and the GPU runs flat out.",
                keys: Keys::Next(KeyCode::Backslash, "\\"),
                control: Control::Switch {
                    get: |s| s.uncapped,
                    set: |s, on| s.uncapped = on,
                },
                // Browsers always wait for the display.
                shown: |_| !cfg!(target_arch = "wasm32"),
            },
            Setting {
                name: "Light detail",
                about: "How fine the light is worked out. Finer has sharper shadows and \
                        costs more: twice as fine is about four times the work.",
                keys: Keys::LessMore(KeyCode::BracketLeft, KeyCode::BracketRight, "[ ]"),
                control: Control::Choice {
                    names: &[
                        "Finest (1024)",
                        "Fine (512)",
                        "Coarse (256)",
                        "Coarsest (128)",
                    ],
                    get: |s| s.cell_size,
                    set: |s, i| s.cell_size = i,
                },
                shown: |s| !s.follow,
            },
            Setting {
                name: "Pixels per cell",
                about: "How many pixels of the screen each cell of light covers. Fewer \
                        has sharper shadows and costs more.",
                keys: Keys::LessMore(KeyCode::BracketLeft, KeyCode::BracketRight, "[ ]"),
                control: Control::Choice {
                    names: &["1", "2", "4", "8", "16", "32"],
                    get: |s| place(&PIXELS_PER_CELL, &s.pixels_per_cell),
                    set: |s, i| s.pixels_per_cell = PIXELS_PER_CELL[i],
                },
                shown: |s| s.follow,
            },
            Setting {
                name: "Skip what's hidden",
                about: "Only works out light for the part you can see. It looks the \
                        same, and is much faster when zoomed in.",
                keys: Keys::Next(KeyCode::KeyF, "F"),
                control: Control::Switch {
                    get: |s| s.only_seen,
                    set: |s, on| s.only_seen = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Light to pixels",
                about: "How the coarser light is stretched to the screen. Wall-aware \
                        keeps it from leaking through walls, smooth leaks, and blocky \
                        shows the cells.",
                keys: Keys::Next(KeyCode::KeyU, "U"),
                control: Control::Choice {
                    names: &["Wall-aware", "Smooth", "Blocky"],
                    get: |s| place(&UPSCALES, &s.upscale),
                    set: |s, i| s.upscale = UPSCALES[i],
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Smoothing",
                about: "A small blur that hides a faint checker pattern in the light.",
                keys: Keys::Next(KeyCode::KeyB, "B"),
                control: Control::Switch {
                    get: |s| s.blur,
                    set: |s, on| s.blur = on,
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Near field",
                about: "Adds the light each cell gives itself and the cell beside it, \
                        which the paper's method leaves out.",
                keys: Keys::Next(KeyCode::KeyN, "N"),
                control: Control::Switch {
                    get: |s| s.near_field,
                    set: |s, on| s.near_field = on,
                },
                shown: ALWAYS,
            },
        ],
    },
    Section {
        name: "Look inside",
        settings: &[
            Setting {
                name: "Show",
                about: "The finished picture, or one of the steps behind it: the light \
                        by itself, what glows, what blocks light, or the scene with no \
                        lighting.",
                keys: Keys::Next(KeyCode::KeyV, "V"),
                control: Control::Choice {
                    names: &[
                        "Finished picture",
                        "Light only",
                        "What glows",
                        "What blocks light",
                        "No lighting",
                    ],
                    get: |s| place(&VIEWS, &s.view),
                    set: |s, i| s.view = VIEWS[i],
                },
                shown: ALWAYS,
            },
            Setting {
                name: "Directions",
                about: "The light is worked out in four quarters and added up. This \
                        shows one of them alone.",
                keys: Keys::Next(KeyCode::KeyQ, "Q"),
                control: Control::Choice {
                    names: &["All", "First", "Second", "Third", "Fourth"],
                    get: |s| s.quadrant.map_or(0, |q| q.index() as usize + 1),
                    set: |s, i| s.quadrant = i.checked_sub(1).map(|i| Quadrant::ALL[i]),
                },
                shown: ALWAYS,
            },
        ],
    },
];

/// The number keys' brushes.
pub const BRUSH_KEYS: [(KeyCode, Kind, &str); 9] = [
    (KeyCode::Digit0, kinds::FLOOR, "0"),
    (KeyCode::Digit1, kinds::WARM_LAMP, "1"),
    (KeyCode::Digit2, kinds::CYAN_LAMP, "2"),
    (KeyCode::Digit3, kinds::PINK_LAMP, "3"),
    (KeyCode::Digit4, kinds::WALL, "4"),
    (KeyCode::Digit5, kinds::GLASS, "5"),
    (KeyCode::Digit6, kinds::SMOKE, "6"),
    (KeyCode::Digit7, kinds::GLOW, "7"),
    (KeyCode::Digit8, kinds::SPACE, "8"),
];

/// How long a held key takes to move a slider from end to end, in seconds.
const SLIDE_SECONDS: f32 = 10.0;

/// Changes the settings from the keyboard.
pub fn keys(input: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut settings: ResMut<Settings>) {
    let mut wanted = settings.clone();
    for (key, kind, _) in BRUSH_KEYS {
        if input.just_pressed(key) {
            wanted.brush = kind;
        }
    }
    for setting in SECTIONS.iter().flat_map(|s| s.settings) {
        if !(setting.shown)(&wanted) {
            continue;
        }
        match (setting.keys, &setting.control) {
            (Keys::Next(key, _), Control::Switch { get, set }) if input.just_pressed(key) => {
                let on = get(&wanted);
                set(&mut wanted, !on);
            }
            (Keys::Next(key, _), Control::Choice { names, get, set })
                if input.just_pressed(key) =>
            {
                let next = (get(&wanted) + 1) % names.len();
                set(&mut wanted, next);
            }
            (Keys::LessMore(less, more, _), Control::Choice { names, get, set }) => {
                let at = get(&wanted);
                if input.just_pressed(less) && at > 0 {
                    set(&mut wanted, at - 1);
                }
                if input.just_pressed(more) && at + 1 < names.len() {
                    set(&mut wanted, at + 1);
                }
            }
            (
                Keys::LessMore(less, more, _),
                &Control::Slider {
                    min,
                    max,
                    wraps,
                    get,
                    set,
                    ..
                },
            ) => {
                let turn = f32::from(u8::from(input.pressed(more)))
                    - f32::from(u8::from(input.pressed(less)));
                if turn != 0.0 {
                    let to = get(&wanted) + turn * (max - min) * time.delta_secs() / SLIDE_SECONDS;
                    let to = if wraps {
                        min + (to - min).rem_euclid(max - min)
                    } else {
                        to.clamp(min, max)
                    };
                    set(&mut wanted, to);
                }
            }
            _ => {}
        }
    }
    settings.set_if_neq(wanted);
}

/// The size of a cell of the light grid, in world units.
pub fn cell_units(settings: &Settings) -> f32 {
    CELL_SIZES[settings.cell_size]
}
