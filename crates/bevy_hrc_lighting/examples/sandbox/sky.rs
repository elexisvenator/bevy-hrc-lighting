//! Light from outside the grid: the edge ring and the sun pass.

use bevy::prelude::*;
use bevy_hrc_lighting::{EdgeRing, LightMaterial, LightShapes, LightSun, Shape};

use crate::settings::Settings;
use crate::{UNITS_PER_METRE, WORLD};

/// The light from outside the grid (`O` cycles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Dark,
    /// Direct sunlight from its own pass, which reaches cells through open
    /// space.
    Sun,
    /// A broad glow from one side, like a planet close below.
    Planet,
    /// Both.
    SunAndPlanet,
    /// The sun as a narrow lobe in the edge ring, read by the cascade: the
    /// old way, to compare.
    SunInRing,
}

impl Sky {
    pub fn ring(self) -> EdgeRing {
        match self {
            Self::Dark | Self::Sun => EdgeRing::dark(),
            Self::Planet | Self::SunAndPlanet => planet(),
            Self::SunInRing => sun_ring(),
        }
    }

    /// Whether the sun pass runs.
    pub fn sun(self) -> bool {
        matches!(self, Self::Sun | Self::SunAndPlanet)
    }

    pub fn parse(name: &str) -> Self {
        match name {
            "sun" => Self::Sun,
            "planet" => Self::Planet,
            "sun+planet" => Self::SunAndPlanet,
            "sun-ring" => Self::SunInRing,
            _ => Self::Dark,
        }
    }
}

/// The sun's fluence in full sun: a surface three times as bright as one
/// lit evenly by radiance 1, slightly warm.
const SUN_LIGHT: Vec3 = Vec3::new(1.0, 0.95, 0.85);
const SUN_BRIGHTNESS: f32 = 3.0 * std::f32::consts::TAU;
/// The floor's bounce: emission per metre crossed per unit of the sun's
/// fluence.
const BOUNCE_PER_METRE: f32 = 0.015;
/// Towards the sun at the start: the left of the screen, 20° above it.
pub const START_SUN_ANGLE: f32 = std::f32::consts::PI - 0.35;

/// The sun, unless the sky has none.
pub fn grid_sun(settings: &Settings) -> Option<LightSun> {
    settings.sky.sun().then(|| LightSun {
        towards: Dir2::from_angle(settings.sun_angle),
        light: SUN_LIGHT * SUN_BRIGHTNESS,
        bounce: if settings.sun_bounce {
            BOUNCE_PER_METRE / UNITS_PER_METRE
        } else {
            0.0
        },
    })
}

/// Open space round the canvas.
#[derive(Component)]
pub struct Surroundings;

/// Open space on every side of the canvas, for grids that reach past it: light
/// from outside comes in only where a grid's edge is open. On its own rather
/// than as the grids' background, which would open the rooms up too.
pub fn surroundings() -> impl Bundle {
    // Past the edge of any grid that follows the camera, zoomed right out.
    const DEPTH: f32 = 16.0 * WORLD;
    let away = (WORLD + DEPTH) / 2.0;
    let long = WORLD + 2.0 * DEPTH;
    let sides = [
        (Vec2::new(0.0, away), Vec2::new(long, DEPTH)),
        (Vec2::new(0.0, -away), Vec2::new(long, DEPTH)),
        (Vec2::new(away, 0.0), Vec2::new(DEPTH, WORLD)),
        (Vec2::new(-away, 0.0), Vec2::new(DEPTH, WORLD)),
    ];
    let open =
        sides.map(|(centre, size)| Shape::rect(centre, size, LightMaterial::EMPTY).with_open(1.0));
    (Surroundings, LightShapes(open.to_vec()))
}

/// A planet's glow from the left of the screen: dim blue-white over a broad
/// arc, brightest straight from the left.
fn planet() -> EdgeRing {
    EdgeRing::from_fn(256, |angle| {
        // Angle π points to −x, the left of the screen.
        let towards = (-angle.cos()).max(0.0);
        Vec3::new(0.35, 0.45, 0.6) * 1.5 * towards * towards
    })
}

/// The sun as a narrow lobe in the edge ring, where the sun pass starts.
/// The lobe's total matches the sun pass's light.
fn sun_ring() -> EdgeRing {
    let width = 0.08;
    EdgeRing::from_fn(256, |angle| {
        let d = (angle - START_SUN_ANGLE + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        if d.abs() < width / 2.0 {
            SUN_LIGHT * SUN_BRIGHTNESS / width
        } else {
            Vec3::ZERO
        }
    })
}
