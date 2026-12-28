//! Swatches: patches of surface drawn over the canvas with every surface
//! map the lighting shades by (normals and height, roughness, metalness,
//! brushing, wetness, dirt, emissive), made procedurally at a texel per
//! world unit, finer than the canvas.

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_hrc_lighting::{Aim, LightBeam, LightShape, LightSurfaces, LitSprite, Material, Shading};
use hrc_lighting::shapes::Shape;

use crate::canvas::canvas_to_world;
use crate::kinds::{CANVAS_CELL, per_unit};
use crate::lamps::{HEADLIGHT_LOBE, TORCH_LOBE};
use crate::settings::Settings;

pub const NORMALS_LAYER: usize = 2;
pub const MATERIAL_LAYER: usize = 3;
pub const WEATHER_LAYER: usize = 4;
pub const EMISSIVE_LAYER: usize = 5;

/// The layers the main camera's surface maps are drawn on.
pub fn light_surfaces() -> LightSurfaces {
    LightSurfaces {
        normals: Some(RenderLayers::layer(NORMALS_LAYER)),
        material: Some(RenderLayers::layer(MATERIAL_LAYER)),
        weather: Some(RenderLayers::layer(WEATHER_LAYER)),
        emissive: Some(RenderLayers::layer(EMISSIVE_LAYER)),
    }
}

/// How the sandbox shades: the defaults, with ambient occlusion strong
/// enough to see at a glance, light turned towards its lamps if `lean`, and
/// dirt hiding `dirt_cover` of a surface's glow.
pub fn shading(lean: bool, dirt_cover: f32, shadows: &Shadows) -> Shading {
    Shading {
        shadows: if shadows.on { SHADOW_STRENGTH } else { 0.0 },
        shadow_length: shadows.length,
        shadow_softness: shadows.softness,
        sun_shadow_length: shadows.sun_length,
        lean: if lean { 1.0 } else { 0.0 },
        dirt_cover,
        height: 24.0,
        occlusion: 1.0,
        occlusion_radius: 32.0,
        ..Shading::default()
    }
}

/// How much of a light its shadows take: not quite all, as a real room's
/// other surfaces would fill them in a little.
const SHADOW_STRENGTH: f32 = 0.85;

/// How low things cast shadows (see [`Shading::shadows`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    pub on: bool,
    pub length: f32,
    pub softness: f32,
    pub sun_length: f32,
}

impl Default for Shadows {
    fn default() -> Self {
        let Shading {
            shadow_length,
            shadow_softness,
            sun_shadow_length,
            ..
        } = Shading::default();
        Self {
            on: true,
            length: shadow_length,
            softness: shadow_softness,
            sun_length: sun_shadow_length,
        }
    }
}

/// What a swatch is made of.
#[derive(Clone, Copy, Debug)]
pub enum Finish {
    /// Painted hull plates: seams and rivets in the normal map.
    Plates,
    /// Rows of white domes, glossy on the left to matte on the right.
    Gloss,
    /// Metal domes and discs: polished, brushed along `x`, along `y`, and
    /// spun (brushed in circles).
    Metal,
    /// Floor tiles, dry at the top, then a puddle, then caked in dirt.
    Weathered,
    /// A control desk and chair seen from above, with no floor round them:
    /// its screens and some buttons glow, and the rest takes the light.
    Console,
    /// Crates, barrels and a pipe with no floor round them: ambient occlusion.
    Crates,
    /// A cargo rover seen from above, with no floor round it: drive it, and
    /// its shape and the brushing of its steel bed turn with it.
    Rover,
    /// Someone from above, facing `+x`, in one of a few colours. This and the
    /// rest stand on the floor at their real size, to cast shadows.
    Person(usize),
    /// A table with a chair on each side.
    Table,
    /// Crates of three heights, side by side.
    Stack,
    Barrel,
}

impl Finish {
    /// Texels a world unit, more for small things seen close.
    fn detail(self) -> u32 {
        match self {
            Self::Person(_) | Self::Table | Self::Stack | Self::Barrel => 4,
            _ => 1,
        }
    }
}

/// A swatch: `finish` over canvas cells `min` to `min + size`.
#[derive(Clone, Copy, Debug)]
pub struct Swatch {
    pub min: IVec2,
    pub size: IVec2,
    pub finish: Finish,
    /// Drives round where it's drawn.
    pub drive: Option<Drive>,
    /// Walks to and fro from where it's drawn.
    pub walk: Option<Walk>,
    /// Lights it carries, in its own frame.
    pub beams: &'static [Carried],
}

/// A torch or headlight something carries.
#[derive(Clone, Copy, Debug)]
pub struct Carried {
    /// In world units, in the frame of what carries it.
    pub at: Vec2,
    /// Which way it shines, radians anticlockwise from ahead.
    pub turn: f32,
    pub beam: LightBeam,
    /// Which of the lobes it is as a lamp in the cascade, if it can be one.
    pub lobe: Option<u8>,
}

pub const TORCH_BEAM: LightBeam = LightBeam {
    radiance: Vec3::new(38.0, 42.0, 50.0),
    radius: 2.0,
    half_angle: 0.4,
    softness: 0.6,
    reach: 420.0,
};

/// A torch in the right hand, and a glimmer that shows who holds it.
pub const TORCH: &[Carried] = &[
    Carried {
        at: Vec2::new(8.0, -4.0),
        turn: 0.0,
        beam: TORCH_BEAM,
        lobe: Some(TORCH_LOBE),
    },
    Carried {
        at: Vec2::new(12.0, -4.0),
        turn: 0.0,
        beam: LightBeam {
            radiance: Vec3::new(3.0, 3.3, 4.0),
            radius: 2.0,
            half_angle: PI,
            softness: 0.0,
            reach: 60.0,
        },
        lobe: None,
    },
];

pub const HEADLIGHT: LightBeam = LightBeam {
    radiance: Vec3::new(50.0, 45.0, 35.0),
    radius: 3.5,
    half_angle: 0.42,
    softness: 0.7,
    reach: 640.0,
};

/// A rover's headlights.
pub const HEADLIGHTS: &[Carried] = &[
    Carried {
        at: Vec2::new(54.0, 14.0),
        turn: 0.06,
        beam: HEADLIGHT,
        lobe: Some(HEADLIGHT_LOBE),
    },
    Carried {
        at: Vec2::new(54.0, -14.0),
        turn: -0.06,
        beam: HEADLIGHT,
        lobe: Some(HEADLIGHT_LOBE),
    },
];

/// A light something carries one way or the other: as a beam of its own, or as
/// a lamp in the cascade ([`Settings::aimed`]).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Beam,
    Lamp,
}

/// Has carried lights shine the way the settings say, and only that way.
pub fn swap_beams(settings: Res<Settings>, mut lights: Query<(&Kept, &mut Visibility)>) {
    for (kept, mut visibility) in &mut lights {
        let wanted = if (*kept == Kept::Lamp) == settings.aimed {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
    }
}

/// Walking in a straight line and back.
#[derive(Component, Clone, Copy, Debug)]
pub struct Walk {
    /// How far, and which way, in world units.
    pub by: Vec2,
    /// World units a second.
    pub speed: f32,
    /// How far along it starts, 0 to 1, or to 2 on the way back.
    pub start: f32,
    /// Where it walks from, in the world.
    pub from: Vec2,
}

impl Walk {
    /// Where it is after `t` seconds, facing the way it's going.
    fn transform(&self, t: f32) -> Transform {
        let along = (self.start + t * self.speed / self.by.length()).rem_euclid(2.0);
        let back = along > 1.0;
        let at = self.from + self.by * if back { 2.0 - along } else { along };
        let facing = if back { -self.by } else { self.by };
        Transform::from_translation(at.extend(2.0))
            .with_rotation(Quat::from_rotation_z(facing.to_angle()))
    }
}

/// Driving anticlockwise in a circle.
#[derive(Component, Clone, Copy, Debug)]
pub struct Drive {
    /// World units.
    pub radius: f32,
    /// Radians a second.
    pub speed: f32,
    /// Which way it faces, radians anticlockwise from `+x`.
    pub heading: f32,
    /// The circle's middle, in the world.
    pub centre: Vec2,
}

/// One texel of every map.
#[derive(Clone, Copy)]
struct Texel {
    /// sRGB-ish display colour, 0 to 1 (written as sRGB).
    colour: Vec3,
    /// Unit normal, world frame (`y` up).
    normal: Vec3,
    /// 0 to 1.
    height: f32,
    rough: f32,
    metal: f32,
    /// 0 none, else the brushing's direction over π.
    brush: f32,
    wet: f32,
    dirt: f32,
    emissive: Vec3,
    /// How much of the texel the swatch covers, 0 to 1.
    cover: f32,
}

impl Default for Texel {
    fn default() -> Self {
        Self {
            cover: 1.0,
            colour: Vec3::splat(0.6),
            normal: Vec3::Z,
            height: 0.0,
            rough: 1.0,
            metal: 0.0,
            brush: 0.0,
            wet: 0.0,
            dirt: 0.0,
            emissive: Vec3::ZERO,
        }
    }
}

/// A swatch's sprites: one entity for each map.
#[derive(Component)]
pub struct SwatchSprite;

/// Spawns `swatches`' sprites: colour on the main layer, over the canvas,
/// and each map on its own. `grime` dirties the control desk.
pub fn spawn_swatches(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    swatches: &[Swatch],
    grime: bool,
) {
    for swatch in swatches {
        let world = swatch.size.as_vec2() * CANVAS_CELL;
        let size = world.as_uvec2() * swatch.finish.detail();
        let texels = texels(swatch.finish, size, grime);
        let centre = canvas_to_world(swatch.min.as_vec2() + swatch.size.as_vec2() / 2.0);
        let colour = rgba8(size, &texels, true, |t| t.colour.extend(t.cover));
        let mut sprite = Sprite::from_image(images.add(colour));
        let mut add = |image| Some(images.add(image));
        sprite.custom_size = Some(world);
        let mut entity = commands.spawn((
            SwatchSprite,
            sprite,
            // Its maps are in its own frame, `y` up, and turn with it.
            LitSprite {
                size: world,
                normals: add(rgba8(size, &texels, false, |t| {
                    (0.5 + 0.5 * t.normal.truncate())
                        .extend(t.height)
                        .extend(t.cover)
                })),
                material: add(rgba8(size, &texels, false, |t| {
                    Vec4::new(t.rough, t.metal, t.brush, t.cover)
                })),
                weather: add(rgba8(size, &texels, false, |t| {
                    Vec4::new(t.wet, t.dirt, 0.0, t.cover)
                })),
                emissive: add(emissive(size, &texels)),
                layers: light_surfaces(),
            },
            // Over the canvas's sprite; driving ones over the rest.
            Transform::from_translation(centre.extend(1.0)),
        ));
        if let Some(drive) = swatch.drive {
            let drive = Drive { centre, ..drive };
            entity.insert((drive, drive.transform()));
        }
        if let Some(walk) = swatch.walk {
            let walk = Walk {
                from: centre,
                ..walk
            };
            entity.insert((walk, walk.transform(0.0)));
        }
        entity.with_children(|carried| {
            for light in swatch.beams {
                let at = Transform::from_translation(light.at.extend(0.0))
                    .with_rotation(Quat::from_rotation_z(light.turn));
                let mut beam = carried.spawn((light.beam, at));
                if let Some(lobe) = light.lobe {
                    beam.insert(Kept::Beam);
                    let LightBeam {
                        radiance, radius, ..
                    } = light.beam;
                    let lamp = per_unit(Material::lamp(radiance));
                    let shape = Shape::disc(Vec2::ZERO, radius, lamp);
                    let aim = Aim { lobe, angle: 0.0 };
                    carried.spawn((Kept::Lamp, LightShape(shape.aimed(aim)), at));
                }
            }
        });
    }
}

impl Drive {
    /// Where it is, facing its heading, with the circle's middle on its left.
    fn transform(&self) -> Transform {
        let out = Vec2::from_angle(self.heading - PI / 2.0);
        let at = self.centre + self.radius * out;
        Transform::from_translation(at.extend(2.0))
            .with_rotation(Quat::from_rotation_z(self.heading))
    }
}

/// Drives and walks the swatches that do, unless things are still.
pub fn drive(
    time: Res<Time>,
    settings: Res<Settings>,
    mut driving: Query<(&mut Drive, &mut Transform)>,
    mut walking: Query<(&Walk, &mut Transform), Without<Drive>>,
) {
    if !settings.animate {
        return;
    }
    for (mut drive, mut transform) in &mut driving {
        drive.heading += drive.speed * time.delta_secs();
        *transform = drive.transform();
    }
    for (walk, mut transform) in &mut walking {
        *transform = walk.transform(time.elapsed_secs());
    }
}

fn image(size: UVec2, data: Vec<u8>, format: TextureFormat) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

fn rgba8(size: UVec2, texels: &[Texel], srgb: bool, value: impl Fn(&Texel) -> Vec4) -> Image {
    let data = texels
        .iter()
        .flat_map(|t| {
            value(t)
                .to_array()
                .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect();
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    image(size, data, format)
}

fn emissive(size: UVec2, texels: &[Texel]) -> Image {
    let data = texels
        .iter()
        .flat_map(|t| t.emissive.extend(t.cover).to_array())
        .flat_map(|v| half::f16::from_f32(v).to_le_bytes())
        .collect();
    image(size, data, TextureFormat::Rgba16Float)
}

/// Every texel of a swatch `size` texels across, row 0 at the top.
fn texels(finish: Finish, size: UVec2, grime: bool) -> Vec<Texel> {
    let make: fn(Vec2, Vec2) -> Texel = match finish {
        Finish::Plates => plates,
        Finish::Gloss => gloss,
        Finish::Metal => metal,
        Finish::Weathered => weathered,
        Finish::Console if grime => grimy_console,
        Finish::Console => console,
        Finish::Crates => crates,
        Finish::Rover => rover,
        Finish::Person(i) => [person::<0>, person::<1>, person::<2>, person::<3>][i % 4],
        Finish::Table => |p, size| standing(p, size, table),
        Finish::Stack => |p, size| standing(p, size, stack),
        Finish::Barrel => |p, size| standing(p, size, barrel),
    };
    // In world units.
    let detail = finish.detail() as f32;
    let s = size.as_vec2() / detail;
    (0..size.y)
        .flat_map(|y| (0..size.x).map(move |x| (x, y)))
        // `p` with `y` up, like the world, from the bottom left.
        .map(|(x, y)| {
            let from_top = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / detail;
            make(Vec2::new(from_top.x, s.y - from_top.y), s)
        })
        .collect()
}

/// A dome of radius `r` centred `d` away: its normal and height (0 to 1),
/// or `None` outside it.
fn dome(d: Vec2, r: f32) -> Option<(Vec3, f32)> {
    let q = d / r;
    let l = q.length_squared();
    (l < 1.0).then(|| {
        let z = (1.0 - l).sqrt();
        (Vec3::new(q.x, q.y, z), z)
    })
}

/// A bevel: the normal at `d` from a rectangle's centre, half size `half`,
/// sloping over `bevel` at its edges, and its height (0 to 1).
fn bevelled(d: Vec2, half: Vec2, bevel: f32) -> Option<(Vec3, f32)> {
    let inside = half - d.abs();
    if inside.min_element() < 0.0 {
        return None;
    }
    let (edge, axis) = if inside.x < inside.y {
        (inside.x, Vec2::new(d.x.signum(), 0.0))
    } else {
        (inside.y, Vec2::new(0.0, d.y.signum()))
    };
    if edge >= bevel {
        return Some((Vec3::Z, 1.0));
    }
    let n = (axis * 0.7).extend(0.7).normalize();
    Some((n, edge / bevel))
}

/// Value noise, 0 to 1, with features about `scale` apart.
fn noise(p: Vec2, scale: f32) -> f32 {
    let p = p / scale;
    let i = p.floor();
    let f = p - i;
    let f = f * f * (3.0 - 2.0 * f);
    let hash = |c: Vec2| {
        let h = (c.x * 127.1 + c.y * 311.7).sin() * 43758.547;
        h - h.floor()
    };
    let a = hash(i);
    let b = hash(i + Vec2::X);
    let c = hash(i + Vec2::Y);
    let d = hash(i + Vec2::ONE);
    a + (b - a) * f.x + (c - a) * f.y + (a - b - c + d) * f.x * f.y
}

fn plates(p: Vec2, _: Vec2) -> Texel {
    let panel = 96.0;
    let cell = (p / panel).floor();
    let local = p - cell * panel - panel / 2.0;
    // Alternate panels a shade apart.
    let shade = if (cell.x + cell.y) as i32 % 2 == 0 {
        0.0
    } else {
        0.04
    };
    let mut t = Texel {
        colour: Vec3::new(0.42, 0.47, 0.52) + shade,
        rough: 0.55,
        height: 0.2,
        ..default()
    };
    // Plates bevelled into a seam between them.
    if let Some((n, h)) = bevelled(local, Vec2::splat(panel / 2.0 - 2.0), 4.0) {
        t.normal = n;
        t.height = 0.2 * h;
    } else {
        t.height = 0.0;
        t.colour *= 0.5;
    }
    // Rivets along each plate's edges.
    let rivets = 16.0;
    for axis in [local, local.yx()] {
        let edge = panel / 2.0 - 9.0;
        if (axis.x.abs() - edge).abs() < 4.0 {
            let along = axis.y - (axis.y / rivets).round() * rivets;
            let d = Vec2::new(axis.x.abs() - edge, along);
            if let Some((n, h)) = dome(d, 3.5) {
                let n = if axis == local {
                    Vec3::new(n.x * axis.x.signum(), n.y, n.z)
                } else {
                    Vec3::new(n.y, n.x * axis.x.signum(), n.z)
                };
                t.normal = n;
                t.height = 0.2 + 0.15 * h;
                t.colour = Vec3::splat(0.6);
                t.rough = 0.35;
            }
        }
    }
    t
}

fn gloss(p: Vec2, size: Vec2) -> Texel {
    let spacing = 48.0;
    let rough = (p.x / size.x * 5.0).floor() / 4.0;
    let mut t = Texel {
        colour: Vec3::new(0.18, 0.2, 0.26),
        rough: rough.min(1.0),
        ..default()
    };
    let c = (p / spacing).floor() * spacing + spacing / 2.0;
    if let Some((n, h)) = dome(p - c, 18.0) {
        t.normal = n;
        t.height = 0.3 * h;
        // Dark, so highlights show against it, as on a snooker ball.
        t.colour = Vec3::new(0.08, 0.1, 0.3);
    }
    t
}

fn metal(p: Vec2, size: Vec2) -> Texel {
    let steel = Vec3::new(0.78, 0.78, 0.8);
    let mut t = Texel {
        colour: Vec3::splat(0.12),
        rough: 0.9,
        ..default()
    };
    // Four columns: polished, brushed along x, along y, spun.
    let column = (p.x / size.x * 4.0).floor().min(3.0);
    let width = size.x / 4.0;
    let local = p - Vec2::new((column + 0.5) * width, 0.0);
    let brush = |d: Vec2| match column as i32 {
        0 => 0.0,
        1 => 1.0,
        2 => 0.5,
        // Round the disc's centre.
        _ => {
            let a = d.y.atan2(d.x) + PI / 2.0;
            brushed(a)
        }
    };
    // A dome at the top, a flat disc below.
    let dome_at = Vec2::new(0.0, size.y * 0.72);
    let disc_at = Vec2::new(0.0, size.y * 0.28);
    let r = (width * 0.4).min(size.y * 0.2);
    if let Some((n, h)) = dome(local - dome_at, r) {
        t = Texel {
            colour: steel,
            normal: n,
            height: 0.4 * h,
            rough: 0.3,
            metal: 1.0,
            brush: brush(local - dome_at),
            ..t
        };
    } else if (local - disc_at).length() < r {
        t = Texel {
            colour: steel,
            height: 0.05,
            rough: 0.3,
            metal: 1.0,
            brush: brush(local - disc_at),
            ..t
        };
    }
    t
}

fn weathered(p: Vec2, size: Vec2) -> Texel {
    let tile = 32.0;
    let local = p - (p / tile).floor() * tile - tile / 2.0;
    let mut t = Texel {
        colour: Vec3::new(0.62, 0.6, 0.55),
        rough: 0.5,
        height: 0.1,
        ..default()
    };
    if let Some((n, h)) = bevelled(local, Vec2::splat(tile / 2.0 - 1.0), 2.5) {
        t.normal = n;
        t.height = 0.1 * h;
    } else {
        t.colour *= 0.6;
        t.height = 0.0;
    }
    // Top third dry; middle a puddle with a soft edge; bottom caked in dirt.
    let y = p.y / size.y;
    let wobble = (noise(p, 24.0) - 0.5) * 0.2;
    let puddle = smooth(0.62 + wobble, 0.58 + wobble, y) * smooth(0.3 + wobble, 0.36 + wobble, y);
    // Grout holds water longest.
    t.wet = (puddle + (1.0 - t.height * 10.0) * 0.3 * smooth(0.7, 0.62, y)).clamp(0.0, 1.0);
    let dirt = smooth(0.36, 0.2, y + wobble) * (0.5 + 0.5 * noise(p, 10.0));
    t.dirt = dirt.clamp(0.0, 1.0);
    t
}

/// 0 at `from`, 1 at `to`, smoothly.
fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far `d` is outside a rectangle of half size `half` with corners
/// rounded by `r`: negative inside.
fn rounded(d: Vec2, half: Vec2, r: f32) -> f32 {
    let q = d.abs() - half + r;
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - r
}

/// The parts of a control desk seen from above, `d` from its middle: how far
/// outside each `d` is.
struct Desk {
    /// The worktop, with a wing down each side of the chair.
    top: f32,
    /// The bank behind it, sloping down towards the chair.
    bank: f32,
    seat: f32,
    back: f32,
    /// The nearest of the three screens in the bank, and `d` from its middle.
    screen: (f32, Vec2, usize),
    /// The nearest key.
    key: f32,
    /// The nearest button on the left wing, and which.
    button: (f32, i32),
    /// From the middle of a mug on the right wing.
    mug: f32,
}

impl Desk {
    fn at(d: Vec2) -> Self {
        let wings = rounded(
            Vec2::new(d.x.abs() - 132.0, d.y + 35.0),
            Vec2::new(36.0, 60.0),
            8.0,
        );
        let i = (d.x / 108.0).round().clamp(-1.0, 1.0);
        let on_screen = d - Vec2::new(i * 108.0, 80.0);
        // Three rows of twelve keys.
        let keys = d - Vec2::new(0.0, -14.0);
        let key = keys - (keys / 11.0 - Vec2::X * 0.5).round() * 11.0 - Vec2::X * 5.5;
        let key = if keys.abs().cmplt(Vec2::new(66.0, 16.5)).all() {
            rounded(key, Vec2::splat(4.6), 1.5)
        } else {
            f32::MAX
        };
        let buttons = d - Vec2::new(-132.0, -30.0);
        let cell = (buttons / 20.0).round().clamp(Vec2::splat(-1.0), Vec2::ONE);
        Self {
            top: rounded(d - Vec2::new(0.0, 10.0), Vec2::new(168.0, 46.0), 8.0).min(wings),
            bank: rounded(d - Vec2::new(0.0, 80.0), Vec2::new(168.0, 46.0), 8.0),
            seat: rounded(d - Vec2::new(0.0, -82.0), Vec2::new(32.0, 28.0), 12.0),
            back: rounded(d - Vec2::new(0.0, -114.0), Vec2::new(34.0, 9.0), 8.0),
            screen: (
                rounded(on_screen, Vec2::new(46.0, 32.0), 5.0),
                on_screen,
                (i + 1.0) as usize,
            ),
            key,
            button: (
                (buttons - cell * 20.0).length() - 6.5,
                (cell.x + 3.0 * cell.y) as i32 + 4,
            ),
            mug: (d - Vec2::new(134.0, -56.0)).length(),
        }
    }

    /// How far outside all of it.
    fn outside(&self) -> f32 {
        self.top.min(self.bank).min(self.seat).min(self.back)
    }

    /// How high it stands at `d`, in world units.
    fn height(&self, d: Vec2) -> f32 {
        // Up to `top` over `bevel` in from an edge.
        let raise = |outside: f32, bevel: f32, top: f32| top * smooth(0.0, -bevel, outside);
        let mut h = raise(self.top, 6.0, 12.0);
        let slope = ((d.y - 34.0) / 92.0).clamp(0.0, 1.0);
        h = h.max(raise(self.bank, 6.0, 13.0 + 11.0 * slope));
        h = h.max(raise(self.seat, 14.0, 9.0));
        h = h.max(raise(self.back, 8.0, 18.0));
        // Screens are set in, their glass a little domed.
        let (outside, at, _) = self.screen;
        h -= raise(outside, 3.0, 3.0);
        if outside < -3.0 {
            h += 2.5 * (1.0 - (at / Vec2::new(46.0, 32.0)).length_squared()).max(0.0);
        }
        h += raise(self.key, 2.0, 2.0);
        h += 5.0
            * (1.0 - ((self.button.0 + 6.5) / 6.5).powi(2))
                .max(0.0)
                .sqrt();
        h + raise((self.mug - 13.0).abs() - 3.0, 2.5, 9.0)
    }
}

/// What screen `i` shows `d` from its middle, 0 to 1: a bar chart, a map of
/// decks, lines of text.
fn on_screen(i: usize, d: Vec2) -> f32 {
    let lit = match i {
        0 => {
            let bar = (d.x / 9.0).round();
            let top = -22.0 + 40.0 * noise(Vec2::new(bar * 7.0, 3.0), 5.0);
            bar.abs() <= 4.0 && (d.x - bar * 9.0).abs() < 3.0 && (-24.0..top).contains(&d.y)
        }
        1 => {
            let ring = (d.length() - 21.0).abs() < 1.2;
            let hull = rounded(d, Vec2::new(12.0, 8.0), 3.0).abs() < 1.2;
            let spokes = d.x.abs().min(d.y.abs()) < 1.0 && (12.0..20.0).contains(&d.length());
            ring || hull || spokes || (d - Vec2::new(31.0, 14.0)).length() < 3.0
        }
        _ => {
            let line = (d.y / 7.0).round();
            let end = -34.0 + 66.0 * noise(Vec2::new(line * 9.0, 40.0), 5.0);
            let gap = noise(Vec2::new(d.x, line * 50.0), 3.0) > 0.75;
            line.abs() <= 3.0
                && (d.y - line * 7.0).abs() < 1.6
                && (-36.0..end).contains(&d.x)
                && !gap
        }
    };
    if lit { 1.0 } else { 0.0 }
}

/// A control desk and its chair, with no floor round them: painted metal,
/// keys, a mug and three screens. All of it takes the room's light; only the
/// screens and some buttons glow.
fn console(p: Vec2, size: Vec2) -> Texel {
    let d = p - size / 2.0;
    let desk = Desk::at(d);
    let height = |d: Vec2| Desk::at(d).height(d);
    let slope = Vec2::new(
        height(d + Vec2::X) - height(d - Vec2::X),
        height(d + Vec2::Y) - height(d - Vec2::Y),
    ) / 2.0;
    let mut t = Texel {
        colour: Vec3::new(0.62, 0.67, 0.7),
        normal: (-slope).extend(1.0).normalize(),
        // Of `Shading::height`'s 24 units.
        height: desk.height(d) / 24.0,
        rough: 0.45,
        cover: (0.5 - desk.outside()).clamp(0.0, 1.0),
        ..default()
    };
    if desk.seat.min(desk.back) < 0.0 {
        t.colour = Vec3::new(0.62, 0.26, 0.2);
        t.rough = 0.9;
        return t;
    }
    // A darker mat on the worktop, and a stripe along the bank's foot.
    if desk.bank > 0.0 && desk.top < -10.0 {
        t.colour = Vec3::new(0.42, 0.46, 0.5);
        t.rough = 0.7;
    } else if desk.bank < 0.0 && d.y < 42.0 {
        t.colour = Vec3::new(0.85, 0.5, 0.2);
    }
    if desk.key < 0.0 {
        t.colour = Vec3::new(0.85, 0.84, 0.78);
        t.rough = 0.5;
    }
    if desk.mug < 16.0 {
        let coffee = desk.mug < 10.0;
        t.colour = if coffee {
            Vec3::new(0.25, 0.15, 0.09)
        } else {
            Vec3::new(0.92, 0.92, 0.9)
        };
        t.rough = if coffee { 0.1 } else { 0.25 };
    }
    let (outside, which) = desk.button;
    if outside < 0.0 {
        let colour = [
            Vec3::new(1.0, 0.2, 0.12),
            Vec3::new(0.25, 1.0, 0.35),
            Vec3::new(1.0, 0.7, 0.2),
        ][which as usize % 3];
        t.colour = colour * 0.6;
        t.rough = 0.3;
        if which % 2 == 0 {
            t.emissive = colour * 0.8;
        }
    }
    let (outside, at, i) = desk.screen;
    if outside < -3.0 {
        let colour = [
            Vec3::new(0.2, 1.0, 0.5),
            Vec3::new(0.3, 0.7, 1.0),
            Vec3::new(1.0, 0.6, 0.2),
        ][i];
        t.colour = Vec3::splat(0.15);
        t.rough = 0.2;
        t.emissive = colour * (0.05 + 1.2 * on_screen(i, at));
    } else if outside < 2.0 {
        // The frame round it.
        t.colour = Vec3::splat(0.3);
    }
    t
}

/// [`console`] after years of use, a little dirty at its left to caked at
/// its right.
fn grimy_console(p: Vec2, size: Vec2) -> Texel {
    let mut t = console(p, size);
    if t.cover > 0.0 {
        t.dirt = grime(p - size / 2.0);
    }
    t
}

/// How dirty the control desk is `d` from its middle, 0 to 1, in detail as
/// fine as its keys: dust in every corner, a grainy film, splashes, and on
/// the screens runs, a wiped streak and fingerprints.
fn grime(d: Vec2) -> f32 {
    let desk = Desk::at(d);
    // Keeps the noise's cells clear of 0, where they'd mirror.
    let p = d + 1000.0;
    let level = 0.15 + 0.7 * (d.x / 340.0 + 0.5);
    let grain = 0.55 + 0.6 * noise(p, 1.7) * (0.6 + 0.8 * noise(p, 4.0));

    // A film, thicker in clouds.
    let cloud = 0.5 * noise(p, 37.0) + 0.3 * noise(p, 13.0) + 0.2 * noise(p, 5.0);
    let mut film = smooth(0.7, 1.15, cloud + level);
    // Dust gathers wherever its surroundings stand higher.
    let here = desk.height(d);
    let around = (0..8)
        .map(|i| {
            let at = d + 3.5 * Vec2::from_angle(i as f32 * TAU / 8.0);
            Desk::at(at).height(at)
        })
        .sum::<f32>()
        / 8.0;
    let corner = smooth(0.1, 1.6, around - here) * (0.35 + 0.8 * level);

    let (outside, at, screen) = desk.screen;
    let on_glass = outside < -3.0;
    let mut marks: f32 = 0.0;
    if on_glass {
        // A sleeve's wipe across the glass, leaving fine streaks.
        let from = at - Vec2::new(-12.0, -52.0);
        let swept =
            smooth(6.5, 4.5, (from.length() - 58.0).abs()) * smooth(30.0, 22.0, (at.x + 4.0).abs());
        let streaks = noise(
            Vec2::new(from.length() * 1.3 + 500.0, from.to_angle() * 3.0 + 50.0),
            1.0,
        );
        film *= 1.0 - swept * (0.95 - 0.5 * streaks);
        // Runs from the top edge, a bead at the end of each.
        let run = (p.x / 6.0).floor();
        let (chance, length) = (hash(run, 1.0), 10.0 + 44.0 * hash(run, 2.0));
        let bend = 1.2 * (noise(Vec2::new(run * 31.0, p.y), 9.0) - 0.5);
        let across = (p.x - (run + 0.5) * 6.0 - bend).abs();
        let down = 29.0 - at.y;
        if chance < level * 0.75 && down < length {
            let end = smooth(5.0, 0.0, length - down);
            marks = marks.max(smooth(1.6 + end, 0.5 + end, across) * (0.45 + 0.45 * down / length));
        }
        // Fingerprints: ridges in an oval.
        for i in 0..4 {
            let k = (screen * 4 + i) as f32;
            let print = at - Vec2::new(70.0 * hash(k, 3.0) - 35.0, 40.0 * hash(k, 4.0) - 20.0);
            let print = Vec2::from_angle(hash(k, 5.0) - 0.5).rotate(print) / Vec2::new(4.2, 6.0);
            let ridges = 0.5 + 0.5 * (print.length() * 11.0).sin();
            marks = marks.max(smooth(1.0, 0.75, print.length()) * (0.15 + 0.5 * ridges));
        }
    }
    // Splashes: many specks, fewer drops.
    let splash = |cell: f32, seed: f32, largest: f32, chance: f32| {
        let i = (p / cell).floor();
        let k = i.x + 157.0 * i.y;
        let r = largest * (0.3 + 0.7 * hash(k, seed + 1.0).powi(2));
        let slack = cell / 2.0 - r;
        let jitter = Vec2::new(hash(k, seed + 2.0), hash(k, seed + 3.0)) * 2.0 - 1.0;
        let from = (p - (i + 0.5) * cell - jitter * slack).length();
        if hash(k, seed) < chance {
            smooth(r + 0.6, r - 0.6, from)
        } else {
            0.0
        }
    };
    marks = marks.max(0.75 * splash(5.0, 10.0, 1.3, 0.45 * level));
    marks = marks.max(0.9 * splash(17.0, 20.0, 4.0, 0.6 * level));

    // Each lies over the last.
    let clear = (1.0 - (film * grain).min(1.0)) * (1.0 - (corner * grain).min(1.0)) * (1.0 - marks);
    (1.0 - clear).clamp(0.0, 1.0)
}

/// A number from 0 to 1 for the `i`th of something, another for each `seed`.
fn hash(i: f32, seed: f32) -> f32 {
    let h = (i * 127.1 + seed * 311.7).sin() * 43758.547;
    h - h.floor()
}

/// A storeroom's crates, as `d` from the room's middle: centre, half size,
/// how far turned, and the heights of what each stands on and of its lid, in
/// world units. Two stand close together, and one is on another.
const CRATES: [(Vec2, Vec2, f32, f32, f32); 6] = [
    (
        Vec2::new(-150.0, 95.0),
        Vec2::new(52.0, 52.0),
        0.0,
        0.0,
        14.0,
    ),
    (
        Vec2::new(-160.0, 104.0),
        Vec2::new(27.0, 27.0),
        0.35,
        14.0,
        24.0,
    ),
    (
        Vec2::new(-22.0, 100.0),
        Vec2::new(40.0, 46.0),
        0.0,
        0.0,
        22.0,
    ),
    (Vec2::new(66.0, 96.0), Vec2::new(40.0, 42.0), 0.0, 0.0, 22.0),
    (
        Vec2::new(-20.0, -50.0),
        Vec2::new(46.0, 30.0),
        -0.4,
        0.0,
        16.0,
    ),
    (
        Vec2::new(178.0, 110.0),
        Vec2::new(26.0, 26.0),
        0.5,
        0.0,
        6.0,
    ),
];

/// Its barrels: centre and radius.
const BARRELS: [(Vec2, f32); 4] = [
    (Vec2::new(128.0, -40.0), 27.0),
    (Vec2::new(186.0, -52.0), 27.0),
    (Vec2::new(150.0, -95.0), 27.0),
    (Vec2::new(-172.0, -60.0), 27.0),
];

/// What stands at `d` in the storeroom: how far outside the nearest thing it
/// is, how high it is there in world units, and the texel but for its normal
/// and height.
fn stores(d: Vec2) -> (f32, f32, Texel) {
    let mut t = Texel::default();
    let (mut outside, mut height) = (f32::MAX, 0.0);
    // A pipe along the floor.
    let pipe = d.y + 158.0;
    let out = pipe.abs().max(d.x.abs() - 214.0 + 7.0) - 7.0;
    outside = outside.min(out);
    if out < 0.0 {
        let joint = ((d.x + 1000.0) % 86.0 - 43.0).abs() < 5.0;
        height = 5.0 + (49.0 - pipe * pipe).max(0.0).sqrt() + if joint { 1.5 } else { 0.0 };
        t.colour = if joint {
            Vec3::splat(0.45)
        } else {
            Vec3::new(0.68, 0.5, 0.3)
        };
        t.rough = 0.4;
        t.metal = 1.0;
    }
    for (i, (centre, half, turn, base, lid)) in CRATES.into_iter().enumerate() {
        let at = Vec2::from_angle(-turn).rotate(d - centre);
        let out = rounded(at, half, 2.0);
        outside = outside.min(out);
        if out >= 0.0 {
            continue;
        }
        height = base + (lid - base) * smooth(0.0, -3.0, out);
        // Boards, with a frame nailed over their ends.
        let grain = noise(Vec2::new(at.x * 0.12, at.y) + 300.0 + 90.0 * i as f32, 2.0);
        let mut shade = 0.85 + 0.2 * grain;
        let frame = out > -11.0;
        if frame {
            height -= 1.2 * smooth(-9.5, -11.0, out);
            let nail = (half - 7.0 - at.abs()).length() < 1.8;
            shade *= if nail { 0.35 } else { 1.12 };
        } else {
            let gap = ((at.y + 500.0) % 13.0 - 6.5).abs() < 0.9;
            height -= if gap { 2.2 } else { 1.2 };
            shade *= if gap { 0.45 } else { 1.0 };
        }
        t.colour = Vec3::new(0.72, 0.55, 0.36) * shade;
        t.rough = 0.85;
        t.metal = 0.0;
    }
    for (i, (centre, r)) in BARRELS.into_iter().enumerate() {
        let from = d.distance(centre);
        outside = outside.min(from - r);
        if from >= r {
            continue;
        }
        // A rolled rim, the lid sunk inside it, and a bung.
        let bung = d.distance(centre + Vec2::new(9.0, 10.0));
        height = 20.0 * smooth(r, r - 3.0, from) - 2.5 * smooth(r - 4.0, r - 6.0, from)
            + 2.0 * smooth(4.5, 3.0, bung);
        t.colour = if from > r - 5.0 || bung < 4.5 {
            Vec3::splat(0.55)
        } else {
            [Vec3::new(0.25, 0.42, 0.62), Vec3::new(0.7, 0.32, 0.2)][i % 2]
        };
        t.rough = 0.4;
        t.metal = 0.0;
    }
    (outside, height, t)
}

/// Crates, barrels and a pipe, with no floor round them: things of several
/// heights, shading the floor, each other and the gaps between them.
fn crates(p: Vec2, size: Vec2) -> Texel {
    let d = p - size / 2.0;
    let (outside, height, t) = stores(d);
    let high = |d: Vec2| stores(d).1;
    let slope = Vec2::new(
        high(d + Vec2::X) - high(d - Vec2::X),
        high(d + Vec2::Y) - high(d - Vec2::Y),
    ) / 2.0;
    Texel {
        normal: (-slope).extend(1.0).normalize(),
        // Of `Shading::height`'s 24 units.
        height: height / 24.0,
        cover: (0.5 - outside).clamp(0.0, 1.0),
        ..t
    }
}

/// A thing on the floor: how far outside it a point is, how high it stands
/// there in world units, and its colour.
type Part = (f32, f32, Vec3);

/// The highest of `parts` at a point, and how far it is outside them all.
fn highest(parts: impl IntoIterator<Item = Part>) -> Part {
    let mut all: Part = (f32::MAX, 0.0, Vec3::ZERO);
    for (outside, height, colour) in parts {
        all.0 = all.0.min(outside);
        if outside < 0.0 && height > all.1 {
            (all.1, all.2) = (height, colour);
        }
    }
    all
}

/// The texel at `p` of `thing`, given points from its middle, with no floor
/// round it.
fn standing(p: Vec2, size: Vec2, thing: fn(Vec2) -> Part) -> Texel {
    const STEP: f32 = 0.25;
    let d = p - size / 2.0;
    let (outside, height, colour) = thing(d);
    let high = |d: Vec2| thing(d).1;
    let slope = Vec2::new(
        high(d + Vec2::X * STEP) - high(d - Vec2::X * STEP),
        high(d + Vec2::Y * STEP) - high(d - Vec2::Y * STEP),
    ) / (2.0 * STEP);
    Texel {
        colour,
        // Gently: edges here are nearly upright.
        normal: (-slope * 0.3).extend(1.0).normalize(),
        // Of `Shading::height`'s 24 units.
        height: height / 24.0,
        rough: 0.8,
        cover: (0.5 - 4.0 * outside).clamp(0.0, 1.0),
        ..default()
    }
}

/// Up to `top` over a unit in from an edge.
fn block(outside: f32, top: f32, colour: Vec3) -> Part {
    (outside, top * smooth(0.3, -0.7, outside), colour)
}

/// Someone 1.5 m tall (24 units, the most the maps hold) and half a metre
/// across the shoulders, facing `+x`.
fn person<const LOOK: usize>(p: Vec2, size: Vec2) -> Texel {
    standing(p, size, |d| {
        let shirt = [
            Vec3::new(0.75, 0.3, 0.2),
            Vec3::new(0.2, 0.45, 0.75),
            Vec3::new(0.8, 0.7, 0.3),
            Vec3::new(0.35, 0.65, 0.4),
        ][LOOK];
        let hair = [0.12, 0.3, 0.55, 0.2][LOOK] * Vec3::new(1.0, 0.8, 0.6);
        let arm = rounded(
            Vec2::new(d.x - 1.0, d.y.abs() - 4.2),
            Vec2::new(2.4, 1.2),
            1.1,
        );
        highest([
            block(rounded(d, Vec2::new(2.2, 4.4), 2.1), 20.0, shirt),
            block(arm, 16.0, shirt * 0.85),
            block(d.length() - 2.1, 24.0, hair),
        ])
    })
}

/// A table 1.6 m by 0.8 m and 0.75 m high, with a chair on each side.
fn table(d: Vec2) -> Part {
    let wood = Vec3::new(0.62, 0.45, 0.3);
    let steel = Vec3::splat(0.45);
    let side = Vec2::new(d.x, d.y.abs());
    highest([
        block(rounded(d, Vec2::new(13.0, 6.5), 1.0), 12.0, wood),
        block(
            rounded(side - Vec2::new(0.0, 10.5), Vec2::splat(3.4), 1.0),
            7.0,
            steel,
        ),
        block(
            rounded(side - Vec2::new(0.0, 13.6), Vec2::new(3.4, 0.7), 0.5),
            14.0,
            steel * 0.8,
        ),
    ])
}

/// Three crates 0.9 m across: 0.4 m, 0.8 m and 1.4 m high.
fn stack(d: Vec2) -> Part {
    let wood = Vec3::new(0.72, 0.55, 0.36);
    let i = (d.x / 16.0).round().clamp(-1.0, 1.0);
    let at = d - Vec2::new(i * 16.0, 0.0);
    let out = rounded(at, Vec2::splat(7.2), 0.5);
    let shade = if out > -1.6 { 1.1 } else { 0.9 };
    block(out, [6.5, 13.0, 22.0][(i + 1.0) as usize], wood * shade)
}

/// A drum 0.6 m across and 0.9 m high.
fn barrel(d: Vec2) -> Part {
    let out = d.length() - 4.8;
    let shade = if out > -0.8 { 1.3 } else { 1.0 };
    block(out, 14.0, Vec3::new(0.25, 0.42, 0.62) * shade)
}

/// The parts of a rover seen from above, `d` from its middle with its front
/// towards `+x`: how far outside each `d` is.
struct Rover {
    /// The nearer of its two tracks.
    track: f32,
    body: f32,
    /// The cargo bed, sunk into the back of the body.
    bed: f32,
    cab: f32,
    windscreen: f32,
    /// The nearer of its headlights, and of its tail lights.
    headlight: f32,
    tail_light: f32,
    /// The beacon on the cab's roof.
    beacon: f32,
}

impl Rover {
    fn at(d: Vec2) -> Self {
        let side = Vec2::new(d.x, d.y.abs());
        Self {
            track: rounded(side - Vec2::new(-2.0, 28.0), Vec2::new(50.0, 8.0), 6.0),
            body: rounded(d, Vec2::new(56.0, 22.0), 8.0),
            bed: rounded(d + Vec2::new(22.0, 0.0), Vec2::new(27.0, 16.0), 2.0),
            cab: rounded(d - Vec2::new(28.0, 0.0), Vec2::new(17.0, 18.0), 7.0),
            windscreen: rounded(d - Vec2::new(39.0, 0.0), Vec2::new(4.0, 14.0), 2.0),
            headlight: side.distance(Vec2::new(51.0, 14.0)) - 3.5,
            tail_light: rounded(side + Vec2::new(53.0, -15.0), Vec2::new(1.5, 4.0), 1.0),
            beacon: d.distance(Vec2::new(22.0, 0.0)) - 4.0,
        }
    }

    fn outside(&self) -> f32 {
        self.track.min(self.body)
    }

    /// How high it stands at `d`, in world units.
    fn height(d: Vec2) -> f32 {
        let part = Self::at(d);
        let mut height: f32 = 0.0;
        if part.track < 0.0 {
            // Cleats across the track.
            let cleat = ((d.x + 500.0) % 8.0 - 4.0).abs();
            height = 8.0 * smooth(0.0, -4.0, part.track) - 2.0 * smooth(2.0, 3.0, cleat);
        }
        if part.body < 0.0 {
            height = height.max(4.0 + 9.0 * smooth(0.0, -6.0, part.body));
        }
        height -= 6.0 * smooth(0.0, -2.0, part.bed);
        height += 8.0 * smooth(0.0, -7.0, part.cab);
        height -= 1.5 * smooth(0.0, -1.0, part.windscreen);
        height + (16.0 - (part.beacon + 4.0).powi(2)).max(0.0).sqrt()
    }
}

/// A cargo rover, front towards `+x`: each side of it, and the grooves of
/// its steel bed, catch the light differently, so a map that didn't turn
/// with it would show.
fn rover(p: Vec2, size: Vec2) -> Texel {
    let d = p - size / 2.0;
    let part = Rover::at(d);
    let slope = Vec2::new(
        Rover::height(d + Vec2::X) - Rover::height(d - Vec2::X),
        Rover::height(d + Vec2::Y) - Rover::height(d - Vec2::Y),
    ) / 2.0;
    let mut t = Texel {
        colour: Vec3::splat(0.2),
        normal: (-slope).extend(1.0).normalize(),
        // Of `Shading::height`'s 24 units.
        height: Rover::height(d) / 24.0,
        rough: 0.95,
        cover: (0.5 - part.outside()).clamp(0.0, 1.0),
        ..default()
    };
    if part.body < 0.0 {
        // Yellow paint, with black stripes across the tail.
        let stripe = d.x < -50.0 && (d.x + d.y + 500.0) % 12.0 < 6.0;
        t.colour = if stripe {
            Vec3::splat(0.12)
        } else {
            Vec3::new(0.92, 0.66, 0.16)
        };
        t.rough = 0.45;
    }
    if part.bed < -1.0 {
        // Steel, brushed along the rover.
        t.colour = Vec3::new(0.75, 0.76, 0.78);
        t.rough = 0.35;
        t.metal = 1.0;
        t.brush = brushed(0.0);
    }
    if part.windscreen < 0.0 {
        t.colour = Vec3::new(0.1, 0.16, 0.2);
        t.rough = 0.1;
    }
    for (outside, colour, glow) in [
        (part.headlight, Vec3::splat(0.9), Vec3::new(2.2, 2.0, 1.6)),
        (
            part.tail_light,
            Vec3::new(0.6, 0.1, 0.1),
            Vec3::new(1.2, 0.05, 0.03),
        ),
        (
            part.beacon,
            Vec3::new(0.8, 0.45, 0.1),
            Vec3::new(1.0, 0.4, 0.05),
        ),
    ] {
        if outside < 0.0 {
            t.colour = colour;
            t.rough = 0.3;
            t.emissive = glow * smooth(0.0, -1.5, outside);
        }
    }
    t
}

/// Brushing along `angle` (radians from `+x`), as the material map holds
/// it: 0 to 1 for 0 to 180°, but 1 for along `x`, since 0 is no brushing.
fn brushed(angle: f32) -> f32 {
    let b = (angle / PI).rem_euclid(1.0);
    if b < 0.002 { 1.0 } else { b }
}
