//! Test scenes shared by the examples and tests: the paper's occluder and
//! pinhole, a building room lit by a lamp and a sun through a window, a lamp
//! in smoke, and a stress scene with every feature at once.
//!
//! Each is laid out on a 128² grid and scaled to `size` (a power of two),
//! keeping walls and holes at least one or two cells wide.

#![allow(dead_code)] // Each user picks the scenes it needs.

use std::f32::consts::{PI, TAU};

use glam::{IVec2, UVec2, Vec2, Vec3};
use hrc_lighting::{EdgeRing, LightMaterial, Lobe, Scene, Tag};

pub struct Example {
    pub name: &'static str,
    pub scene: Scene,
    pub ring: EdgeRing,
    /// Exposure that shows the scene well.
    pub exposure: f32,
}

/// Every scene at `size`.
pub fn all(size: u32) -> Vec<Example> {
    vec![
        occluder(size),
        pinhole(size),
        room(size),
        smoke(size),
        stress(size),
    ]
}

/// The scene called `name` at `size`, if there is one.
pub fn by_name(name: &str, size: u32) -> Option<Example> {
    let make = match name {
        "occluder" => occluder,
        "pinhole" => pinhole,
        "room" => room,
        "smoke" => smoke,
        "stress" => stress,
        "torches" => torches,
        _ => return None,
    };
    Some(make(size))
}

/// The scene called `name` on an oblong grid of `size`: the square scene of
/// the longer side (rounded up to a power of two), cut down to `size` around
/// its centre.
pub fn oblong(name: &str, size: UVec2) -> Option<Example> {
    let side = size.max_element().next_power_of_two();
    let square = by_name(name, side)?;
    let offset = ((UVec2::splat(side) - size) / 2).as_ivec2();
    let mut scene = Scene::with_size(size);
    for y in 0..size.y as i32 {
        for x in 0..size.x as i32 {
            let (to, from) = (IVec2::new(x, y), IVec2::new(x, y) + offset);
            scene.set(to, square.scene.get(from));
            scene.set_open(to, square.scene.open(from));
            scene.set_tag(to, square.scene.tag(from));
        }
    }
    scene.set_lobes(square.scene.lobes().to_vec());
    Some(Example { scene, ..square })
}

const WARM: Vec3 = Vec3::new(1.0, 0.85, 0.6);

/// Converts the 128² layout to `size`.
struct Layout {
    scale: f32,
}

impl Layout {
    fn new(size: u32) -> Self {
        Self {
            scale: size as f32 / 128.0,
        }
    }

    fn at(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y) * self.scale
    }

    fn cell(&self, x: i32, y: i32) -> IVec2 {
        (IVec2::new(x, y).as_vec2() * self.scale).round().as_ivec2()
    }

    fn length(&self, l: f32) -> f32 {
        l * self.scale
    }
}

/// One lamp and one occluder (the paper's figure 8).
pub fn occluder(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    scene.fill_circle(
        l.at(36.0, 64.0),
        l.length(6.0),
        LightMaterial::lamp(WARM * 4.0),
    );
    scene.fill_rect(l.cell(64, 40), l.cell(72, 88), LightMaterial::wall());
    Example {
        name: "occluder",
        scene,
        ring: EdgeRing::dark(),
        exposure: 4.0,
    }
}

/// A lamp behind a wall with a two-cell hole.
pub fn pinhole(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    scene.fill_circle(
        l.at(28.0, 64.0),
        l.length(10.0),
        LightMaterial::lamp(Vec3::new(0.6, 0.9, 1.0) * 4.0),
    );
    let wall_x = l.cell(56, 0).x;
    let middle = size as i32 / 2;
    scene.fill_rect(
        IVec2::new(wall_x, 0),
        IVec2::new(wall_x + 4.max(l.cell(4, 0).x), size as i32),
        LightMaterial::wall(),
    );
    scene.fill_rect(
        IVec2::new(wall_x, middle - 1),
        IVec2::new(wall_x + 4, middle + 1),
        LightMaterial::EMPTY,
    );
    Example {
        name: "pinhole",
        scene,
        ring: EdgeRing::dark(),
        exposure: 8.0,
    }
}

/// Two rooms of a building joined by a doorway. The left room has a lamp; the
/// right one has a blue-tinted window facing a sun up and to the right.
pub fn room(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    let wall = LightMaterial::wall();
    // Outer hull, 3 cells thick at 128², around (16, 32) to (112, 96).
    scene.fill_rect(l.cell(16, 32), l.cell(112, 96), wall);
    scene.fill_rect(l.cell(19, 35), l.cell(109, 93), LightMaterial::EMPTY);
    // Dividing wall with a doorway.
    scene.fill_rect(l.cell(62, 35), l.cell(64, 93), wall);
    scene.fill_rect(l.cell(62, 70), l.cell(64, 80), LightMaterial::EMPTY);
    // Window in the right room's top wall.
    scene.fill_rect(
        l.cell(80, 32),
        l.cell(100, 35),
        LightMaterial::medium(Vec3::new(0.75, 0.85, 0.95)),
    );
    // A ceiling lamp and a crate casting a shadow.
    scene.fill_circle(
        l.at(36.0, 50.0),
        l.length(3.0).max(1.0),
        LightMaterial::lamp(WARM * 6.0),
    );
    scene.fill_rect(l.cell(42, 62), l.cell(50, 70), wall);
    Example {
        name: "room",
        scene,
        ring: sun_ring(),
        exposure: 4.0,
    }
}

/// A narrow bright sun up and to the right, plus faint starlight.
pub fn sun_ring() -> EdgeRing {
    let sun = -PI / 3.0;
    EdgeRing::from_fn(1024, |a| {
        let off = angle_between(a, sun);
        let disc = if off < 0.04 { 60.0 } else { 0.0 };
        Vec3::splat(0.01) + Vec3::new(1.0, 0.95, 0.85) * disc
    })
}

/// A lamp in a drifting cloud of smoke, and a glowing line that blocks
/// nothing (the blueprint's linework).
pub fn smoke(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            // Sample the 128² noise, and keep the density per unit of the
            // 128² layout, so coarser grids have denser cells.
            let p = (Vec2::new(x as f32, y as f32) + 0.5) / l.scale;
            let density = (fbm(p / 24.0) - 0.45).max(0.0) * 1.6 / l.scale;
            if density > 0.0 {
                scene.set(
                    IVec2::new(x, y),
                    LightMaterial::medium(Vec3::splat((-density).exp())),
                );
            }
        }
    }
    scene.fill_circle(
        l.at(64.0, 64.0),
        l.length(5.0),
        LightMaterial::lamp(WARM * 6.0),
    );
    let line_y = l.cell(0, 108).y;
    scene.fill_rect(
        IVec2::new(l.cell(16, 0).x, line_y),
        IVec2::new(l.cell(112, 0).x, line_y + 1),
        LightMaterial::glow(Vec3::new(0.2, 0.6, 1.0) * 1.5 / l.scale),
    );
    Example {
        name: "smoke",
        scene,
        ring: EdgeRing::dark(),
        exposure: 4.0,
    }
}

/// Sixteen rooms joined by doors, each with a torch and a screen that shine
/// one way and every third with a lamp that doesn't, for timing
/// `GridSettings::aimed`: most rays hold some light that's aimed.
pub fn torches(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    scene.set_lobes(vec![
        Lobe {
            half_angle: 0.4,
            softness: 0.6,
        },
        Lobe {
            half_angle: 1.5,
            softness: 1.0,
        },
    ]);
    for i in 0..5 {
        let at = (32 * i).min(127);
        scene.fill_rect(l.cell(at, 0), l.cell(at + 1, 128), LightMaterial::wall());
        scene.fill_rect(l.cell(0, at), l.cell(128, at + 1), LightMaterial::wall());
    }
    for i in 0..4 {
        for wall in [32, 64, 96] {
            let door = 32 * i + 12;
            scene.fill_rect(
                l.cell(wall, door),
                l.cell(wall + 1, door + 8),
                LightMaterial::EMPTY,
            );
            scene.fill_rect(
                l.cell(door, wall),
                l.cell(door + 8, wall + 1),
                LightMaterial::EMPTY,
            );
        }
    }
    let mut lamp = |x: f32, y: f32, radius: f32, light: Vec3, tag: Tag| {
        let (at, radius) = (l.at(x, y), l.length(radius).max(1.0));
        scene.fill_circle(at, radius, LightMaterial::lamp(light));
        let (min, max) = ((at - radius).floor(), (at + radius).ceil());
        for y in min.y as i32..max.y as i32 {
            for x in min.x as i32..max.x as i32 {
                let cell = IVec2::new(x, y);
                if (cell.as_vec2() + 0.5).distance(at) <= radius {
                    scene.set_tag(cell, tag);
                }
            }
        }
    };
    for room in 0..16 {
        let (x, y) = ((room % 4 * 32) as f32, (room / 4 * 32) as f32);
        let turn = room as f32 * 2.4;
        lamp(x + 16.0, y + 16.0, 0.5, WARM * 30.0, Tag::new(0, turn));
        let screen = Vec3::new(0.3, 0.8, 1.0) * 6.0;
        lamp(x + 6.0, y + 24.0, 1.0, screen, Tag::new(1, turn + 1.0));
        if room % 3 == 0 {
            lamp(x + 25.0, y + 7.0, 1.0, WARM * 4.0, Tag::NONE);
        }
    }
    Example {
        name: "torches",
        scene,
        ring: EdgeRing::dark(),
        exposure: 4.0,
    }
}

/// The direction towards the stress scene's sun: up and to the right,
/// through its coloured windows.
pub const STRESS_SUN: f32 = -0.7;

/// Every feature at once, for stress tests. An L-shaped building with a
/// chamfered corner sits in open space ([`Scene::set_open`]):
///
/// - **Main room, left:** a big saturated red lamp, a one-cell lamp at
///   radiance 20, a grid of one-cell pillars, and a one-cell-thick
///   dividing wall with a one-cell pinhole and a door.
/// - **Main room, right:** red, green and blue windows facing the sun; a
///   closed box that must stay dark and one with a lamp that must keep its
///   light in; smoke thickening from almost clear (faint haze) to dense,
///   with a green lamp inside.
/// - **Wing:** a door from the main room, a yellow lamp over a grating of
///   one-cell slits, a wall at a shallow slope (stair steps), a blue glass
///   wall at 45° in front of a white lamp, and a glowing line that blocks
///   nothing.
/// - **Outside:** a lamp clipped by the grid's corner, a lamp half inside
///   the hull wall, a faint glowing cloud, faint haze, and a glowing strip
///   along the grid's top row.
///
/// The edge ring has a narrow sun ([`STRESS_SUN`]), a dim sky and a
/// planet's orange glow from below: see [`stress_sky`].
pub fn stress(size: u32) -> Example {
    let l = Layout::new(size);
    let mut scene = Scene::new(size);
    // Layout units per cell, and the thinnest feature: one cell, or one
    // layout unit on finer grids.
    let unit = 1.0 / l.scale;
    let thin = unit.max(1.0);
    let w = (l.scale.round() as i32).max(1);
    let at = |p: Vec2| p / l.scale;

    let hull = |p: Vec2, inset: f32| {
        let main = inside_rect(p, 12.0, 12.0, 84.0, 76.0, inset);
        let wing = inside_rect(p, 84.0, 40.0, 116.0, 108.0, inset);
        let chamfer = (p.x - 12.0) + (76.0 - p.y) >= 20.0 + inset * std::f32::consts::SQRT_2;
        (main || wing) && chamfer
    };

    // Outside: faint haze below, a faint glowing cloud top right, a glowing
    // strip along row 0.
    scene.fill_where(
        LightMaterial::medium(Vec3::splat(0.999_f32.powf(unit))),
        |c| {
            let p = at(c);
            p.y >= 96.0 && p.x < 64.0
        },
    );
    scene.fill_where(
        LightMaterial::glow(Vec3::new(0.04, 0.02, 0.06) * unit),
        |c| at(c).distance(Vec2::new(112.0, 16.0)) < 14.0,
    );
    scene.fill_where(LightMaterial::glow(Vec3::new(1.0, 0.5, 0.1) * unit), |c| {
        let p = at(c);
        p.y < thin && (20.0..100.0).contains(&p.x)
    });

    // The hull: 3 units thick, open space outside it.
    scene.fill_where(LightMaterial::wall(), |c| {
        let p = at(c);
        hull(p, 0.0) && !hull(p, 3.0)
    });
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let cell = IVec2::new(x, y);
            scene.set_open(cell, !hull(at(cell.as_vec2() + 0.5), 0.0));
        }
    }
    // Door from the main room to the wing, through both walls.
    scene.fill_rect(l.cell(78, 60), l.cell(90, 68), LightMaterial::EMPTY);
    // Coloured windows in the top wall.
    for (x0, x1, through) in [
        (54, 62, Vec3::new(0.9, 0.2, 0.2)),
        (64, 72, Vec3::new(0.2, 0.9, 0.2)),
        (74, 80, Vec3::new(0.25, 0.4, 0.95)),
    ] {
        scene.fill_rect(
            l.cell(x0, 12),
            l.cell(x1, 15),
            LightMaterial::medium(through),
        );
    }

    // Main room, left: dividing wall with a pinhole and a door.
    let wall_x = l.cell(48, 0).x;
    scene.fill_rect(
        IVec2::new(wall_x, l.cell(0, 15).y),
        IVec2::new(wall_x + w, l.cell(0, 73).y),
        LightMaterial::wall(),
    );
    let pinhole = l.cell(0, 30).y;
    scene.fill_rect(
        IVec2::new(wall_x, pinhole),
        IVec2::new(wall_x + w, pinhole + w),
        LightMaterial::EMPTY,
    );
    scene.fill_rect(
        IVec2::new(wall_x, l.cell(0, 55).y),
        IVec2::new(wall_x + w, l.cell(0, 63).y),
        LightMaterial::EMPTY,
    );
    for i in 0..5 {
        for j in 0..4 {
            let c = l.cell(20 + 4 * i, 40 + 4 * j);
            scene.fill_rect(c, c + IVec2::splat(w), LightMaterial::wall());
        }
    }
    scene.fill_circle(
        l.at(26.0, 26.0),
        l.length(4.0),
        LightMaterial::lamp(Vec3::new(6.0, 0.3, 0.1)),
    );
    let tiny = l.cell(40, 60);
    scene.fill_rect(
        tiny,
        tiny + IVec2::ONE,
        LightMaterial::lamp(Vec3::splat(20.0)),
    );

    // Main room, right: a dark box and a lit box, then smoke.
    for (x0, lamp) in [(54, false), (68, true)] {
        let (min, max) = (l.cell(x0, 20), l.cell(x0 + 10, 30));
        scene.fill_rect(min, max, LightMaterial::wall());
        scene.fill_rect(min + w, max - w, LightMaterial::EMPTY);
        if lamp {
            scene.fill_circle(
                l.at(x0 as f32 + 5.0, 25.0),
                l.length(2.0).max(1.0),
                LightMaterial::lamp(Vec3::new(0.5, 3.0, 4.0)),
            );
        }
    }
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let p = at(IVec2::new(x, y).as_vec2() + 0.5);
            if inside_rect(p, 52.0, 40.0, 80.0, 72.0, 0.0) {
                let density = 0.001 + 0.35 * ((p.x - 52.0) / 28.0).powi(2);
                scene.set(
                    IVec2::new(x, y),
                    LightMaterial::medium(Vec3::splat((-density * unit).exp())),
                );
            }
        }
    }
    scene.fill_circle(
        l.at(66.0, 58.0),
        l.length(2.5).max(1.0),
        LightMaterial::lamp(Vec3::new(0.5, 5.0, 1.0)),
    );

    // Wing: a grating under a lamp, a shallow wall, glass at 45°, a glow.
    scene.fill_rect(
        l.cell(87, 72),
        l.cell(113, 72) + IVec2::new(0, w),
        LightMaterial::wall(),
    );
    for x in (88..112).step_by(3) {
        let c = l.cell(x, 72);
        scene.fill_rect(c, c + IVec2::splat(w), LightMaterial::EMPTY);
    }
    scene.fill_circle(
        l.at(100.0, 62.0),
        l.length(2.5).max(1.0),
        LightMaterial::lamp(Vec3::new(5.0, 4.0, 0.5)),
    );
    scene.fill_where(LightMaterial::wall(), |c| {
        near_segment(
            at(c),
            Vec2::new(88.0, 80.0),
            Vec2::new(112.0, 88.0),
            0.5 * thin,
        )
    });
    scene.fill_where(LightMaterial::medium(Vec3::new(0.3, 0.5, 0.95)), |c| {
        near_segment(
            at(c),
            Vec2::new(88.0, 92.0),
            Vec2::new(102.0, 106.0),
            0.75 * thin,
        )
    });
    scene.fill_circle(
        l.at(91.0, 102.0),
        l.length(2.0).max(1.0),
        LightMaterial::lamp(Vec3::splat(4.0)),
    );
    scene.fill_where(LightMaterial::glow(Vec3::new(0.0, 0.8, 0.8) * unit), |c| {
        near_segment(
            at(c),
            Vec2::new(90.0, 48.0),
            Vec2::new(110.0, 56.0),
            0.5 * thin,
        )
    });

    // Outside: a lamp clipped by the corner and one half in the hull wall.
    scene.fill_circle(
        l.at(2.0, 126.0),
        l.length(5.0),
        LightMaterial::lamp(Vec3::new(4.0, 0.5, 3.0)),
    );
    scene.fill_circle(
        l.at(12.0, 44.0),
        l.length(3.0),
        LightMaterial::lamp(WARM * 5.0),
    );

    Example {
        name: "stress",
        scene,
        ring: stress_sky(true),
        exposure: 1.0,
    }
}

/// The stress scene's edge ring: a dim blue sky above, a planet's orange
/// glow below, faint light all round, and with `sun` a narrow bright sun at
/// [`STRESS_SUN`] (leave it out when the sun pass lights the scene).
pub fn stress_sky(sun: bool) -> EdgeRing {
    EdgeRing::from_fn(1024, |a| {
        let sky = Vec3::new(0.02, 0.04, 0.08) * (-a.sin()).max(0.0);
        let planet = Vec3::new(0.25, 0.12, 0.04) * a.sin().max(0.0);
        let disc = if sun && angle_between(a, STRESS_SUN) < 0.04 {
            Vec3::new(1.0, 0.95, 0.85) * 60.0
        } else {
            Vec3::ZERO
        };
        Vec3::splat(0.005) + sky + planet + disc
    })
}

/// Whether `p` is inside the rectangle from `(x0, y0)` to `(x1, y1)` shrunk by
/// `inset` on every side.
fn inside_rect(p: Vec2, x0: f32, y0: f32, x1: f32, y1: f32, inset: f32) -> bool {
    p.x >= x0 + inset && p.x < x1 - inset && p.y >= y0 + inset && p.y < y1 - inset
}

/// Whether `p` is within `half_width` of the segment from `a` to `b`.
fn near_segment(p: Vec2, a: Vec2, b: Vec2, half_width: f32) -> bool {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    p.distance(a + ab * t) <= half_width
}

fn angle_between(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// Fractal value noise in about `[0, 1]`.
fn fbm(p: Vec2) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    let mut p = p;
    for octave in 0..4 {
        sum += amplitude * value_noise(p, octave);
        p *= 2.0;
        amplitude *= 0.5;
    }
    sum / 0.9375
}

fn value_noise(p: Vec2, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let corner = |dx: i32, dy: i32| hash(i.x as i32 + dx, i.y as i32 + dy, seed);
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * s.x;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * s.x;
    top + (bottom - top) * s.y
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 0x100_0000 as f32
}
