//! Lamps: shapes on entities rather than painted cells, so they can move,
//! flicker and go dark every frame at no cost the frame time shows (the
//! plugin sends every shape to the GPU each frame anyway).

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use bevy_hrc_lighting::LightShape;
use hrc_lighting::Material;
use hrc_lighting::shapes::{STEADY_FADE, Shape};
use hrc_lighting::{Aim, Lobe};

use crate::canvas::canvas_to_world;
use crate::kinds::per_unit;
use crate::settings::Settings;

/// Lamp radius in world units unless a scene says otherwise.
pub const LAMP_RADIUS: f32 = 16.0;

/// How the lights that shine one way spread, for `LightLobes`.
pub const LOBES: [Lobe; 3] = [
    // A torch.
    Lobe {
        half_angle: 0.4,
        softness: 0.6,
    },
    // A headlight.
    Lobe {
        half_angle: 0.42,
        softness: 0.7,
    },
    // A screen: brightest from straight ahead, and gone from the side.
    Lobe {
        half_angle: 1.5,
        softness: 1.0,
    },
];
pub const TORCH_LOBE: u8 = 0;
pub const HEADLIGHT_LOBE: u8 = 1;
pub const SCREEN_LOBE: u8 = 2;

/// A lamp a scene places.
#[derive(Clone, Copy, Debug)]
pub struct LampSpec {
    /// Where its centre is, in canvas cells.
    pub at: Vec2,
    /// Its radiance, RGB.
    pub radiance: Vec3,
    /// In world units.
    pub radius: f32,
    /// Half its length along x in world units: 0 for a round lamp, more for
    /// a strip light.
    pub half_length: f32,
    /// How far it's turned, radians anticlockwise.
    pub turn: f32,
    /// Which of the [`LOBES`] it shines as, across its length (up, before
    /// it's turned), if not all round.
    pub lobe: Option<u8>,
    pub motion: Motion,
    pub power: Power,
}

impl LampSpec {
    /// A round lamp shining with `colour × brightness`.
    pub fn new(at: (f32, f32), colour: Vec3, brightness: f32) -> Self {
        Self {
            at: Vec2::new(at.0, at.1),
            radiance: colour * brightness,
            radius: LAMP_RADIUS,
            half_length: 0.0,
            turn: 0.0,
            lobe: None,
            motion: Motion::Still,
            power: Power::Always,
        }
    }

    pub fn moving(self, motion: Motion) -> Self {
        Self { motion, ..self }
    }

    pub fn on(self, power: Power) -> Self {
        Self { power, ..self }
    }

    /// A strip light `length` world units long.
    pub fn strip(self, length: f32, width: f32) -> Self {
        Self {
            half_length: length / 2.0,
            radius: width / 2.0,
            ..self
        }
    }

    /// Shining one way: a strip's across it, `turn` radians anticlockwise
    /// from up.
    pub fn facing(self, lobe: u8, turn: f32) -> Self {
        Self {
            lobe: Some(lobe),
            turn,
            ..self
        }
    }

    fn shape(&self) -> Shape {
        let half = Vec2::new(self.half_length, 0.0);
        let material = per_unit(Material::lamp(self.radiance));
        Shape {
            aim: self.lobe.map(|lobe| Aim {
                lobe,
                angle: FRAC_PI_2,
            }),
            ..Shape::capsule(-half, half, self.radius, material)
        }
    }
}

pub const WARM: Vec3 = Vec3::new(1.0, 0.8, 0.55);
pub const COOL: Vec3 = Vec3::new(0.75, 0.85, 1.0);
pub const CYAN: Vec3 = Vec3::new(0.3, 0.8, 1.0);
pub const PINK: Vec3 = Vec3::new(1.0, 0.3, 0.75);
pub const RED: Vec3 = Vec3::new(1.0, 0.15, 0.1);
pub const GREEN: Vec3 = Vec3::new(0.15, 1.0, 0.25);
pub const BLUE: Vec3 = Vec3::new(0.2, 0.35, 1.0);

/// How a lamp moves when the lamps are animated (`M`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    /// Brightness wanders, as a failing tube's does.
    Flicker,
    /// Circles its home, `radius` world units out, `speed` radians a second.
    Circle {
        radius: f32,
        speed: f32,
    },
    /// Swings along x by `reach` world units.
    Sweep {
        reach: f32,
    },
}

/// When a lamp is lit (`P` cuts the mains).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Always,
    /// Off while the power is out.
    Mains,
    /// On only while the power is out.
    Emergency,
}

#[derive(Component)]
pub struct Lamp {
    spec: LampSpec,
    /// Where it sits, in the world.
    home: Vec2,
}

/// A light that moves, itself or with what carries it.
#[derive(Component)]
pub struct Moves;

/// Keeps the light of those that move steady, if that's on.
pub fn steady_lamps(settings: Res<Settings>, mut lamps: Query<&mut LightShape, With<Moves>>) {
    for mut lamp in &mut lamps {
        let fade = if settings.steady { STEADY_FADE } else { 0.0 };
        if lamp.0.fade != fade {
            lamp.0.fade = fade;
        }
    }
}

/// Spawns `lamps`, a disc or bar mesh each, white so the light shows it in
/// its own colour.
pub fn spawn_lamps(
    commands: &mut Commands,
    lamps: &[LampSpec],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ColorMaterial>,
) {
    let white = materials.add(Color::WHITE);
    for spec in lamps {
        let home = canvas_to_world(spec.at);
        let mesh = if spec.half_length > 0.0 {
            meshes.add(Capsule2d::new(spec.radius, 2.0 * spec.half_length))
        } else {
            meshes.add(Circle::new(spec.radius))
        };
        // A capsule mesh stands upright; the shape lies along x.
        let turn = if spec.half_length > 0.0 {
            Quat::from_rotation_z(FRAC_PI_2)
        } else {
            Quat::IDENTITY
        };
        let mut lamp = commands.spawn((
            Lamp { spec: *spec, home },
            LightShape(spec.shape()),
            Transform::from_translation(home.extend(1.0))
                .with_rotation(Quat::from_rotation_z(spec.turn)),
            Visibility::Inherited,
            children![(
                Mesh2d(mesh),
                MeshMaterial2d(white.clone()),
                Transform::from_rotation(turn),
            )],
        ));
        if matches!(spec.motion, Motion::Circle { .. } | Motion::Sweep { .. }) {
            lamp.insert(Moves);
        }
    }
}

/// Moves lamps, makes them flicker and switches them with the power.
pub fn animate_lamps(
    time: Res<Time>,
    settings: Res<Settings>,
    mut lamps: Query<(&Lamp, &mut LightShape, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    for (lamp, mut shape, mut transform, mut visibility) in &mut lamps {
        let (at, brightness) = match (settings.animate, lamp.spec.motion) {
            (true, Motion::Flicker) => {
                // A few sines out of step: uneven, never quite repeating,
                // with the odd drop out.
                let wobble = (t * 13.0).sin() * 0.5 + (t * 31.0).sin() * 0.3 + (t * 7.3).sin();
                let drop = if (t * 2.3).sin() > 0.93 { 0.15 } else { 1.0 };
                (lamp.home, (0.65 + 0.2 * wobble).clamp(0.1, 1.0) * drop)
            }
            (true, Motion::Circle { radius, speed }) => {
                let a = t * speed;
                (lamp.home + radius * Vec2::new(a.cos(), a.sin()), 1.0)
            }
            (true, Motion::Sweep { reach }) => {
                (lamp.home + Vec2::new(reach * (t * 0.5).sin(), 0.0), 1.0)
            }
            _ => (lamp.home, 1.0),
        };
        let lit = match lamp.spec.power {
            Power::Always => true,
            Power::Mains => settings.power,
            Power::Emergency => !settings.power,
        };
        let wanted = if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
        transform.translation = at.extend(1.0);
        let full = lamp.spec.shape();
        shape.0.material = Material {
            emission: full.material.emission * brightness,
            absorption: full.material.absorption,
        };
    }
}
