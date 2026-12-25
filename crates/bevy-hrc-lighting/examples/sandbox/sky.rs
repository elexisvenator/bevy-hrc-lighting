//! Light from outside the grid: the edge ring and the sun pass.

use bevy::prelude::*;
use hrc_lighting::{EdgeRing, Sun};

use crate::UNITS_PER_METRE;
use crate::canvas::Canvas;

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

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Sun,
            Self::Sun => Self::Planet,
            Self::Planet => Self::SunAndPlanet,
            Self::SunAndPlanet => Self::SunInRing,
            Self::SunInRing => Self::Dark,
        }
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
/// fluence, turned into per cell for each cell size.
const BOUNCE_PER_METRE: f32 = 0.015;
/// How fast `J` and `K` turn the sun, in radians a second.
pub const SUN_TURN: f32 = 0.6;
/// Towards the sun at the start: the left of the screen, 20° above it
/// (angles turn clockwise on screen; see the plugin's docs).
pub const START_SUN_ANGLE: f32 = std::f32::consts::PI + 0.35;

/// The sun a grid of `cell_size` world units gets (1 for a follow's, whose
/// bounce is per world unit): none unless the sky has one.
pub fn grid_sun(canvas: &Canvas, cell_size: f32) -> Option<Sun> {
    canvas.sky.sun().then(|| Sun {
        angle: canvas.sun_angle,
        light: SUN_LIGHT * SUN_BRIGHTNESS,
        bounce: if canvas.bounce {
            BOUNCE_PER_METRE * cell_size / UNITS_PER_METRE
        } else {
            0.0
        },
    })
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
