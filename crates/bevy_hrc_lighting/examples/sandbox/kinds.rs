//! What a canvas cell can be: the material the light sees there, and the
//! colour the sprite shows.

use bevy::prelude::*;
use hrc_lighting::LightMaterial;

/// A canvas cell's kind: an index into [`KINDS`].
pub type Kind = u8;

pub const FLOOR: Kind = 0;
pub const WALL: Kind = 1;
pub const GLASS: Kind = 2;
pub const SMOKE: Kind = 3;
pub const WARM_LAMP: Kind = 4;
pub const CYAN_LAMP: Kind = 5;
pub const PINK_LAMP: Kind = 6;
pub const GLOW: Kind = 7;
/// Open space outside the hull: empty, drawn black (nothing in it to light),
/// and where a light range lets the sky in and the sun pass starts lines in
/// full sun.
pub const SPACE: Kind = 8;
pub const RED_GLASS: Kind = 9;
pub const GREEN_GLASS: Kind = 10;
pub const BLUE_GLASS: Kind = 11;
/// Thin smoke: most light gets through a cell.
pub const HAZE: Kind = 12;
pub const DENSE_SMOKE: Kind = 13;
pub const ORANGE_GLOW: Kind = 14;
/// Painted walls, for bounce light: they lend the room their colour.
pub const RED_WALL: Kind = 15;
pub const GREEN_WALL: Kind = 16;
pub const WHITE_WALL: Kind = 17;

/// What each kind is, by index.
pub struct KindInfo {
    pub name: &'static str,
    /// What painting it does, for the panel.
    pub about: &'static str,
    /// Per canvas cell (see [`per_unit`]).
    pub material: LightMaterial,
    /// sRGB, for floor kinds the tile colour.
    pub albedo: [u8; 3],
    /// Open space (see `Shape::open`).
    pub open: bool,
    /// The fraction of its absorption that scatters rather than absorbs:
    /// smoke glows with the light crossing it, with bounce light on.
    pub scatter: f32,
}

pub const KIND_COUNT: usize = 18;

pub fn info(kind: Kind) -> KindInfo {
    let (name, material, albedo, open) = match kind {
        WALL => ("wall", LightMaterial::wall(), [70, 72, 78], false),
        GLASS => (
            "glass",
            LightMaterial::medium(Vec3::new(0.8, 0.92, 1.0)),
            [150, 190, 215],
            false,
        ),
        SMOKE => (
            "smoke",
            LightMaterial::medium(Vec3::splat(0.99)),
            [175, 175, 180],
            false,
        ),
        WARM_LAMP => (
            "warm lamp",
            LightMaterial::lamp(Vec3::new(1.0, 0.8, 0.55) * 16.0),
            [255, 255, 255],
            false,
        ),
        CYAN_LAMP => (
            "cyan lamp",
            LightMaterial::lamp(Vec3::new(0.3, 0.8, 1.0) * 16.0),
            [255, 255, 255],
            false,
        ),
        PINK_LAMP => (
            "pink lamp",
            LightMaterial::lamp(Vec3::new(1.0, 0.3, 0.75) * 16.0),
            [255, 255, 255],
            false,
        ),
        GLOW => (
            "glowing gas",
            LightMaterial::glow(Vec3::new(0.02, 0.2, 0.06)),
            [90, 200, 120],
            false,
        ),
        SPACE => ("space", LightMaterial::EMPTY, [0, 0, 0], true),
        RED_GLASS => (
            "red glass",
            LightMaterial::medium(Vec3::new(0.95, 0.2, 0.15)),
            [200, 80, 70],
            false,
        ),
        GREEN_GLASS => (
            "green glass",
            LightMaterial::medium(Vec3::new(0.2, 0.9, 0.3)),
            [80, 190, 100],
            false,
        ),
        BLUE_GLASS => (
            "blue glass",
            LightMaterial::medium(Vec3::new(0.25, 0.45, 0.95)),
            [80, 120, 210],
            false,
        ),
        HAZE => (
            "haze",
            LightMaterial::medium(Vec3::splat(0.997)),
            [168, 168, 172],
            false,
        ),
        DENSE_SMOKE => (
            "dense smoke",
            LightMaterial::medium(Vec3::splat(0.95)),
            [120, 120, 126],
            false,
        ),
        ORANGE_GLOW => (
            "orange glow",
            LightMaterial::glow(Vec3::new(0.25, 0.09, 0.01)),
            [230, 150, 80],
            false,
        ),
        RED_WALL => ("red wall", LightMaterial::wall(), [200, 40, 34], false),
        GREEN_WALL => ("green wall", LightMaterial::wall(), [40, 180, 60], false),
        WHITE_WALL => ("white wall", LightMaterial::wall(), [235, 235, 230], false),
        _ => (
            "floor (eraser)",
            LightMaterial::EMPTY,
            [160, 158, 152],
            false,
        ),
    };
    let scatter = match kind {
        HAZE => 0.9,
        SMOKE => 0.8,
        DENSE_SMOKE => 0.6,
        _ => 0.0,
    };
    KindInfo {
        name,
        about: about(kind),
        material,
        albedo,
        open,
        scatter,
    }
}

fn about(kind: Kind) -> &'static str {
    match kind {
        WALL => "Blocks all light. With bounce light on, it lights what's beside it.",
        GLASS => "Clear glass, very slightly blue.",
        SMOKE => "Dims the light that crosses it, and glows in it with bounce light on.",
        WARM_LAMP => "A bright lamp, the colour of an old light bulb.",
        CYAN_LAMP => "A bright cyan lamp.",
        PINK_LAMP => "A bright pink lamp.",
        GLOW => "Glows green by itself, and lets light through.",
        SPACE => "Open space outside the hull: sunlight and planet light come in through it.",
        RED_GLASS => "Lets mostly red light through.",
        GREEN_GLASS => "Lets mostly green light through.",
        BLUE_GLASS => "Lets mostly blue light through.",
        HAZE => "Very thin smoke, for sunbeams with bounce light on.",
        DENSE_SMOKE => "Thick, dark smoke.",
        ORANGE_GLOW => "Glows orange by itself, and lets light through.",
        RED_WALL => "A wall that tints the room red with bounce light on.",
        GREEN_WALL => "A wall that tints the room green with bounce light on.",
        WHITE_WALL => "The wall that bounces the most light.",
        _ => "Empty floor. The right mouse button always paints this.",
    }
}

impl KindInfo {
    /// Its colour in the panel's palette: lamps by the light they give, as
    /// they're all drawn white.
    pub fn swatch(&self) -> Color {
        let LightMaterial {
            emission,
            absorption,
        } = self.material;
        if absorption == Vec3::splat(LightMaterial::LAMP_ABSORPTION) {
            let [r, g, b] = (emission / emission.max_element()).to_array();
            return Color::linear_rgb(r, g, b);
        }
        let [r, g, b] = self.albedo;
        Color::srgb_u8(r, g, b)
    }
}

/// World units a canvas cell is across.
pub const CANVAS_CELL: f32 = super::WORLD / super::FINE as f32;

/// A material per canvas cell as per world unit.
pub fn per_unit(material: LightMaterial) -> LightMaterial {
    LightMaterial {
        emission: material.emission / CANVAS_CELL,
        absorption: material.absorption / CANVAS_CELL,
    }
}

/// The colour the sprite shows for a cell, sRGBA. Floors are tiled, so the
/// light's falloff shows.
pub fn albedo(kind: Kind, cell: IVec2) -> [u8; 4] {
    let [r, g, b] = info(kind).albedo;
    if kind == FLOOR && ((cell.x / 16) + (cell.y / 16)) % 2 != 0 {
        return [r - 20, g - 20, b - 18, 255];
    }
    [r, g, b, 255]
}
