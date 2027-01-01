//! Draws the sprites and surface maps that the samples load, into PNG files. A
//! game's would come from a paint program, or a tool that makes them from a
//! height map or a 3D model.

use std::f32::consts::{PI, TAU};
use std::path::Path;

use bevy::prelude::*;
use image::{ImageBuffer, Rgba, RgbaImage};

/// What a surface is like at a point.
#[derive(Clone, Copy)]
struct Texel {
    /// As it's drawn, sRGB.
    colour: Vec3,
    /// 0 outside the sprite.
    cover: f32,
    normal: Vec3,
    height: f32,
    rough: f32,
    metal: f32,
    /// 0 for none, or the way it's brushed, over half a turn.
    brushed: f32,
    wet: f32,
    dirt: f32,
    glow: Vec3,
}

impl Default for Texel {
    fn default() -> Self {
        Self {
            colour: Vec3::splat(0.7),
            cover: 1.0,
            normal: Vec3::Z,
            height: 0.0,
            rough: 1.0,
            metal: 0.0,
            brushed: 0.0,
            wet: 0.0,
            dirt: 0.0,
            glow: Vec3::ZERO,
        }
    }
}

/// Saves every sprite and its maps in `folder`.
pub fn save(folder: &str) {
    let folder = Path::new(folder);
    std::fs::create_dir_all(folder).expect("a folder to save in");
    sheet(folder, "crate", UVec2::splat(128), planks, &["normals"]);
    sheet(
        folder,
        "domes",
        UVec2::new(1024, 256),
        domes,
        &["normals", "material"],
    );
    sheet(
        folder,
        "tiles",
        UVec2::new(768, 384),
        tiles,
        &["normals", "material", "weather"],
    );
    sheet(
        folder,
        "console",
        UVec2::new(256, 128),
        console,
        &["normals", "emissive"],
    );
}

/// Saves a sprite, and those of its maps in `maps`.
fn sheet(folder: &Path, name: &str, size: UVec2, draw: fn(Vec2, Vec2) -> Texel, maps: &[&str]) {
    let save = |suffix: &str, value: fn(&Texel) -> Vec4| {
        let image: RgbaImage = ImageBuffer::from_fn(size.x, size.y, |x, y| {
            // From the middle, `y` up.
            let p = Vec2::new(x as f32, y as f32) + 0.5 - size.as_vec2() / 2.0;
            let value = value(&draw(Vec2::new(p.x, -p.y), size.as_vec2()));
            Rgba(
                value
                    .to_array()
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8),
            )
        });
        let path = folder.join(format!("{name}{suffix}.png"));
        image.save(path).expect("a picture to save");
    };
    save("", |t| t.colour.extend(t.cover));
    for map in maps {
        match *map {
            // ANCHOR: formats
            "normals" => save("_normals", |t| {
                Vec4::new(
                    0.5 + 0.5 * t.normal.x,
                    0.5 + 0.5 * t.normal.y,
                    t.height,
                    t.cover,
                )
            }),
            "material" => save("_material", |t| {
                Vec4::new(t.rough, t.metal, t.brushed, t.cover)
            }),
            "weather" => save("_weather", |t| Vec4::new(t.wet, t.dirt, 0.0, t.cover)),
            "emissive" => save("_emissive", |t| t.glow.extend(t.cover)),
            // ANCHOR_END: formats
            _ => unreachable!("there are four kinds"),
        }
    }
}

/// A dome's normal and height at `d` from its middle, or `None` past its edge.
fn dome(d: Vec2, radius: f32) -> Option<(Vec3, f32)> {
    let q = d / radius;
    let up = 1.0 - q.length_squared();
    (up > 0.0).then(|| (q.extend(up.sqrt()), up.sqrt()))
}

/// A slope over the last `bevel` of a rectangle's edges, and how far up it `d`
/// from its middle is.
fn bevelled(d: Vec2, half: Vec2, bevel: f32) -> (Vec3, f32) {
    let inside = half - d.abs();
    let (edge, way) = if inside.x < inside.y {
        (inside.x, Vec2::new(d.x.signum(), 0.0))
    } else {
        (inside.y, Vec2::new(0.0, d.y.signum()))
    };
    if edge >= bevel {
        return (Vec3::Z, 1.0);
    }
    ((way * 0.8).extend(0.6), (edge / bevel).max(0.0))
}

/// Smooth noise, 0 to 1, with lumps about `scale` across.
pub fn noise(p: Vec2, scale: f32) -> f32 {
    let p = p / scale;
    let cell = p.floor();
    let f = p - cell;
    let f = f * f * (3.0 - 2.0 * f);
    let at = |c: Vec2| ((c.x * 127.1 + c.y * 311.7).sin() * 43_758.547).rem_euclid(1.0);
    let low = at(cell).lerp(at(cell + Vec2::X), f.x);
    let high = at(cell + Vec2::Y).lerp(at(cell + Vec2::ONE), f.x);
    low.lerp(high, f.y)
}

/// The lid of a wooden crate: a frame round four planks.
fn planks(p: Vec2, size: Vec2) -> Texel {
    let half = size / 2.0;
    let frame = 18.0;
    let grain = 0.06 * noise(p * Vec2::new(0.12, 1.0), 3.0);
    if (half - p.abs()).min_element() < frame {
        let (outer, up) = bevelled(p, half, 6.0);
        // The frame's inner edge drops to the planks.
        let inner = (half - p.abs()).min_element() > frame - 4.0;
        let normal = if inner {
            let (way, _) = bevelled(p, half, frame);
            Vec3::new(-way.x, -way.y, way.z)
        } else {
            outer
        };
        return Texel {
            colour: Vec3::new(0.66, 0.50, 0.33) - grain,
            normal,
            height: up,
            rough: 0.8,
            ..default()
        };
    }
    let plank = (half.y - frame) / 2.0;
    let middle = ((p.y / plank).floor() + 0.5) * plank;
    let (normal, up) = bevelled(
        Vec2::new(0.0, p.y - middle),
        Vec2::new(half.x, plank / 2.0),
        4.0,
    );
    Texel {
        colour: Vec3::new(0.58, 0.43, 0.28) - grain,
        normal,
        height: 0.45 + 0.3 * up,
        rough: 0.9,
        ..default()
    }
}

/// Four domes: matte paint, glossy paint, polished steel, and steel brushed in
/// circles.
fn domes(p: Vec2, size: Vec2) -> Texel {
    let wide = size.x / 4.0;
    let index = ((p.x + size.x / 2.0) / wide).floor();
    let d = Vec2::new(p.x + size.x / 2.0 - (index + 0.5) * wide, p.y);
    let Some((normal, up)) = dome(d, 0.46 * wide) else {
        return Texel {
            cover: 0.0,
            ..default()
        };
    };
    let round = (d.to_angle() + PI / 2.0).rem_euclid(PI) / PI;
    let (colour, rough, metal, brushed) = match index as u32 {
        0 => (Vec3::new(0.75, 0.30, 0.25), 1.0, 0.0, 0.0),
        1 => (Vec3::new(0.75, 0.30, 0.25), 0.2, 0.0, 0.0),
        2 => (Vec3::new(0.80, 0.81, 0.83), 0.25, 1.0, 0.0),
        _ => (Vec3::new(0.80, 0.81, 0.83), 0.45, 1.0, round.max(0.01)),
    };
    Texel {
        colour,
        normal,
        height: up,
        rough,
        metal,
        brushed,
        ..default()
    }
}

/// Floor tiles: dry on the left, a puddle in the middle and dirt on the right.
fn tiles(p: Vec2, size: Vec2) -> Texel {
    let tile = 64.0;
    let d = p - ((p / tile).floor() + 0.5) * tile;
    let (normal, up) = bevelled(d, Vec2::splat(tile / 2.0 - 1.0), 5.0);
    let edge = 50.0 * (noise(p, 46.0) - 0.5);
    let pool = (p * Vec2::new(1.0, 0.9)).length() + edge;
    let wet = ((130.0 - pool) / 24.0).clamp(0.0, 1.0);
    let caked = (p.x - size.x * 0.24 + edge) / 60.0;
    let dirt = caked.clamp(0.0, 1.0) * (0.55 + 0.45 * noise(p, 18.0));
    Texel {
        colour: Vec3::new(0.62, 0.66, 0.68) * (0.55 + 0.45 * up),
        normal,
        height: 0.1 * up,
        rough: 0.5,
        wet,
        dirt,
        ..default()
    }
}

/// A control desk from above: two screens and a row of lit buttons.
fn console(p: Vec2, size: Vec2) -> Texel {
    let (normal, up) = bevelled(p, size / 2.0, 8.0);
    let mut texel = Texel {
        colour: Vec3::new(0.34, 0.36, 0.40),
        normal,
        height: 0.8 * up,
        rough: 0.5,
        ..default()
    };
    for (x, tint) in [
        (-62.0, Vec3::new(0.2, 0.9, 1.0)),
        (62.0, Vec3::new(0.3, 1.0, 0.5)),
    ] {
        let d = p - Vec2::new(x, 16.0);
        if d.abs().cmple(Vec2::new(50.0, 30.0)).all() {
            let wave = 14.0 * (d.x / 50.0 * TAU + x).sin();
            let line = (1.0 - (d.y - wave).abs() / 3.0).max(0.0);
            let rule = f32::from(u8::from(d.y.rem_euclid(15.0) < 1.0));
            texel.colour = Vec3::splat(0.08);
            texel.normal = Vec3::Z;
            texel.glow = tint * (0.16 + 0.15 * rule + 0.7 * line);
        }
    }
    for i in 0..9 {
        let d = p - Vec2::new((i as f32 - 4.0) * 24.0, -38.0);
        if d.length() < 6.0 {
            texel.colour = Vec3::splat(0.2);
            texel.glow = if i % 3 == 0 {
                Vec3::new(1.0, 0.35, 0.15)
            } else {
                Vec3::new(0.95, 0.8, 0.4) * 0.5
            };
        }
    }
    texel
}
