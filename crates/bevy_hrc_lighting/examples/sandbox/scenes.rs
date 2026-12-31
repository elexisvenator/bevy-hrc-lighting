//! The pictures the sandbox starts from (`T` cycles them): what each canvas
//! cell is, the lamps, and labels saying what each part shows.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::FINE;
use crate::kinds::*;
use crate::lamps::{
    BLUE, COOL, CYAN, GREEN, LampSpec, Motion, PINK, Power, RED, SCREEN_BEAM, WARM,
};
use crate::options::{CELL_SIZES, START_CELL, START_CENTRE, START_ZOOM};
use crate::sky::Sky;
use crate::smoke::Cloud;
use crate::swatches::{Carried, Drive, Finish, HEADLIGHTS, Swatch, TORCH, Walk};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneChoice {
    /// Nine bays, one for each thing the lighting does today.
    Gallery,
    /// Two rooms and a corridor on a floor that fills the canvas.
    Demo,
    /// A U-shaped hull in open space, for light ranges.
    U,
    /// Nine bays for bounce light, fog and surfaces.
    Materials,
    /// A few rooms at their real size, with people and furniture, for the
    /// shadows of what doesn't reach the ceiling.
    Shadows,
    /// The same in the dark, with torches and headlights.
    Torches,
}

/// Where a scene is seen from at first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartView {
    pub centre: Vec2,
    /// World units per screen pixel.
    pub zoom: f32,
    /// The grid's cell size: an index into [`CELL_SIZES`].
    pub cell: usize,
}

/// A label over part of a scene: where its top left corner is in canvas
/// cells, its title and the keys that go with it.
pub struct Label {
    pub at: Vec2,
    pub title: &'static str,
    pub detail: &'static str,
}

/// Everything a scene places.
pub struct SceneContents {
    pub kinds: Vec<Kind>,
    pub lamps: Vec<LampSpec>,
    pub labels: Vec<Label>,
    /// Patches of surface with normal maps and the rest.
    pub swatches: Vec<Swatch>,
    pub clouds: Vec<Cloud>,
}

impl SceneChoice {
    pub fn build(self) -> SceneContents {
        match self {
            Self::Gallery => gallery(),
            Self::Materials => materials(),
            Self::Demo => demo(),
            Self::U => u_building(),
            Self::Shadows => shadows(),
            Self::Torches => torches(),
        }
    }

    pub fn view(self) -> StartView {
        match self {
            // The finest cells, four pixels each.
            Self::Shadows | Self::Torches => StartView {
                centre: Vec2::new(-60.0, 0.0),
                zoom: CELL_SIZES[0] / 4.0,
                cell: 0,
            },
            _ => StartView {
                centre: START_CENTRE,
                zoom: START_ZOOM,
                cell: START_CELL,
            },
        }
    }

    /// Whether open space surrounds it, rather than more floor.
    pub fn in_space(self) -> bool {
        self != Self::Demo
    }

    /// The light from outside it starts with.
    pub fn sky(self) -> Sky {
        match self {
            Self::Gallery | Self::Materials | Self::Shadows => Sky::Sun,
            Self::Demo | Self::Torches => Sky::Dark,
            Self::U => Sky::Planet,
        }
    }
}

/// Paints canvas cells.
struct Canvas(Vec<Kind>);

impl Canvas {
    fn new(kind: Kind) -> Self {
        Self(vec![kind; (FINE * FINE) as usize])
    }

    fn fill(&mut self, kind: Kind, inside: impl Fn(Vec2) -> bool) {
        for y in 0..FINE {
            for x in 0..FINE {
                if inside(Vec2::new(x as f32 + 0.5, y as f32 + 0.5)) {
                    self.0[(y * FINE + x) as usize] = kind;
                }
            }
        }
    }

    /// Cells from `min` (inclusive) to `max` (exclusive).
    fn rect(&mut self, min: IVec2, max: IVec2, kind: Kind) {
        let (min, max) = (min.as_vec2(), max.as_vec2());
        self.fill(kind, |p| p.cmpge(min).all() && p.cmplt(max).all());
    }

    fn disc(&mut self, centre: Vec2, radius: f32, kind: Kind) {
        self.fill(kind, |p| p.distance(centre) <= radius);
    }

    fn ring(&mut self, centre: Vec2, inner: f32, outer: f32, kind: Kind) {
        self.fill(kind, |p| (inner..=outer).contains(&p.distance(centre)));
    }
}

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

/// The gallery's hull, in canvas cells, and its bays: 3 × 3, each 294
/// cells (36.75 m) inside, behind walls 6 cells (0.75 m) thick.
const HULL_MIN: i32 = 62;
const BAY: i32 = 300;
const HALF_WALL: i32 = 3;

/// Bay `(i, j)`'s inside: its top left cell and its size.
fn bay(i: i32, j: i32) -> (IVec2, i32) {
    let min = v(
        HULL_MIN + BAY * i + HALF_WALL,
        HULL_MIN + BAY * j + HALF_WALL,
    );
    (min, BAY - 2 * HALF_WALL)
}

/// Nine closed bays in a hull in open space, each showing one thing the
/// lighting does today, with a label. Open space round the hull lets the
/// sun in through the windows on its left.
fn gallery() -> SceneContents {
    let mut c = Canvas::new(SPACE);
    let hull_max = HULL_MIN + 3 * BAY;
    c.rect(
        v(HULL_MIN - HALF_WALL, HULL_MIN - HALF_WALL),
        v(hull_max + HALF_WALL, hull_max + HALF_WALL),
        WALL,
    );
    for j in 0..3 {
        for i in 0..3 {
            let (min, size) = bay(i, j);
            c.rect(min, min + size, FLOOR);
        }
    }
    let mut lamps = Vec::new();
    let mut labels = Vec::new();
    let mut label = |i: i32, j: i32, title: &'static str, detail: &'static str| {
        let (min, _) = bay(i, j);
        labels.push(Label {
            at: (min + 6).as_vec2(),
            title,
            detail,
        });
    };
    // Relative to a bay's top left.
    let at = |i: i32, j: i32, x: f32, y: f32| {
        let (min, _) = bay(i, j);
        (min.x as f32 + x, min.y as f32 + y)
    };

    // Sunlight through windows in the hull: sharp beams from the sun pass,
    // and the floor they fall on lighting the room (bounce). One window is
    // tinted, which tints the planet's light but not the sun's.
    {
        let (min, size) = bay(0, 0);
        let wall_x = HULL_MIN - HALF_WALL;
        for (y0, y1, kind) in [(40, 90, GLASS), (130, 180, GLASS), (220, 270, BLUE_GLASS)] {
            c.rect(
                v(wall_x, min.y + y0),
                v(wall_x + 2 * HALF_WALL, min.y + y1),
                kind,
            );
        }
        // Pillars for the beams to cast shadows from.
        for (x, y) in [(120, 70), (180, 160), (110, 240)] {
            c.rect(min + v(x, y), min + v(x + 14, y + 14), WALL);
        }
        let _ = size;
        label(
            0,
            0,
            "Sunlight through windows",
            "O sky   J K turn the sun   H bounce",
        );
    }

    // Shadows: soft behind a pillar, sharp through slits and a pinhole in a
    // wall one cell thick, which lets nothing else through.
    {
        let (min, size) = bay(1, 0);
        lamps.push(LampSpec::new(at(1, 0, 70.0, 147.0), WARM, 16.0));
        c.rect(min + v(110, 125), min + v(126, 141), WALL);
        let x = min.x + 200;
        c.rect(v(x, min.y), v(x + 1, min.y + size), WALL);
        for (y0, y1) in [(56, 64), (145, 149), (218, 232)] {
            c.rect(v(x, min.y + y0), v(x + 1, min.y + y1), FLOOR);
        }
        label(
            1,
            0,
            "Shadows: soft, sharp, no leaks",
            "slits and a pinhole in a 1-cell wall",
        );
    }

    // Coloured light: three lamps round a pillar mix to white where they
    // all reach and cast coloured shadows where one is blocked.
    {
        let (min, _) = bay(2, 0);
        c.rect(min + v(135, 140), min + v(159, 164), WALL);
        lamps.push(LampSpec::new(at(2, 0, 147.0, 60.0), RED, 10.0));
        lamps.push(LampSpec::new(at(2, 0, 70.0, 210.0), GREEN, 10.0));
        lamps.push(LampSpec::new(at(2, 0, 224.0, 210.0), BLUE, 10.0));
        label(2, 0, "Coloured light", "each shadow lacks one colour");
    }

    // Tinted glass: a lamp behind a wall of red, green, blue and clear panes
    // throws coloured fans of light.
    {
        let (min, size) = bay(0, 1);
        let x = min.x + 80;
        c.rect(v(x, min.y), v(x + 4, min.y + size), WALL);
        for (y0, y1, kind) in [
            (50, 90, RED_GLASS),
            (110, 150, GREEN_GLASS),
            (170, 210, BLUE_GLASS),
            (230, 260, GLASS),
        ] {
            c.rect(v(x, min.y + y0), v(x + 4, min.y + y1), kind);
        }
        lamps.push(LampSpec::new(at(0, 1, 40.0, 155.0), WARM, 20.0));
        label(0, 1, "Tinted glass", "red, green, blue and clear panes");
    }

    // Smoke and haze: light crossing thicker and thicker smoke dims and
    // its shadows soften; open floor between shows how much got through.
    {
        let (min, _) = bay(1, 1);
        lamps.push(LampSpec::new(at(1, 1, 30.0, 150.0), COOL, 16.0));
        for (x, kind) in [(80, HAZE), (140, SMOKE), (200, DENSE_SMOKE)] {
            c.rect(min + v(x, 40), min + v(x + 30, 260), kind);
        }
        c.disc((min + v(250, 70)).as_vec2(), 28.0, SMOKE);
        label(1, 1, "Smoke and haze", "haze, smoke, dense smoke");
    }

    // Glowing gas: no lamps at all, only gas that glows and lights the room;
    // one pool is behind glass.
    {
        let (min, _) = bay(2, 1);
        c.disc((min + v(80, 110)).as_vec2(), 40.0, GLOW);
        let pool = (min + v(210, 110)).as_vec2();
        c.ring(pool, 42.0, 46.0, GLASS);
        c.disc(pool, 41.5, ORANGE_GLOW);
        c.rect(min + v(30, 230), min + v(264, 236), GLOW);
        label(2, 1, "Glowing gas", "no lamps: the gas lights the room");
    }

    // A moving light: shadows follow it at once, with no lag or smearing,
    // since nothing is kept from frame to frame.
    {
        let (min, _) = bay(0, 2);
        for j in 0..3 {
            for i in 0..3 {
                let p = min + v(87 + 60 * i, 87 + 60 * j);
                c.rect(p, p + 12, WALL);
            }
        }
        lamps.push(
            LampSpec::new(at(0, 2, 147.0, 147.0), CYAN, 16.0).moving(Motion::Circle {
                radius: 190.0,
                speed: 0.7,
            }),
        );
        label(
            0,
            2,
            "A moving light",
            "shadows follow at once   M stops it",
        );
    }

    // Flicker and power: a flickering tube and mains lamps; cutting the
    // power leaves red emergency lamps.
    {
        let (min, _) = bay(1, 2);
        c.rect(min + v(100, 150), min + v(200, 156), WALL);
        lamps.push(
            LampSpec::new(at(1, 2, 147.0, 50.0), COOL, 14.0)
                .strip(160.0, 10.0)
                .moving(Motion::Flicker)
                .on(Power::Mains),
        );
        for x in [60.0, 234.0] {
            lamps.push(LampSpec::new(at(1, 2, x, 220.0), WARM, 12.0).on(Power::Mains));
        }
        for x in [20.0, 274.0] {
            lamps.push(
                LampSpec::new(at(1, 2, x, 150.0), RED, 6.0)
                    .on(Power::Emergency)
                    .strip(0.0, 10.0),
            );
        }
        label(
            1,
            2,
            "Flicker and power",
            "a failing tube; P cuts the mains",
        );
    }

    // Light range: a corridor 34 m long lit from one end; with a range the
    // light stops, between the range and three times it.
    {
        let (min, size) = bay(2, 2);
        c.rect(min + v(0, 120), min + v(size, 124), WALL);
        c.rect(min + v(0, 170), min + v(size, 174), WALL);
        lamps.push(LampSpec::new(at(2, 2, 16.0, 147.0), WARM, 16.0));
        lamps.push(
            LampSpec::new(at(2, 2, 147.0, 60.0), PINK, 6.0).moving(Motion::Sweep { reach: 200.0 }),
        );
        label(2, 2, "Light range", "L 10/20/40 m");
    }

    SceneContents {
        kinds: c.0,
        lamps,
        labels,
        swatches: Vec::new(),
        clouds: Vec::new(),
    }
}

/// A small building: two rooms and a corridor, a pillar, a window, smoke
/// and a strip of glowing gas.
fn demo() -> SceneContents {
    let mut c = Canvas::new(FLOOR);
    // Hull.
    c.rect(v(192, 256), v(832, 260), WALL);
    c.rect(v(192, 764), v(832, 768), WALL);
    c.rect(v(192, 256), v(196, 768), WALL);
    c.rect(v(828, 256), v(832, 768), WALL);
    // A window in the right wall.
    c.rect(v(828, 560), v(832, 680), GLASS);
    // The wall between the rooms, with a door.
    c.rect(v(510, 256), v(514, 480), WALL);
    c.rect(v(510, 540), v(514, 768), WALL);
    // A thin wall in the left room, with a door: 1 cell thick.
    c.rect(v(196, 512), v(300, 513), WALL);
    c.rect(v(340, 512), v(510, 513), WALL);
    // A pillar by the warm lamp.
    c.rect(v(340, 400), v(356, 416), WALL);
    // Smoke and glowing gas in the right room.
    c.disc(Vec2::new(680.0, 640.0), 70.0, SMOKE);
    c.rect(v(560, 730), v(800, 732), GLOW);
    SceneContents {
        kinds: c.0,
        lamps: vec![
            LampSpec::new((300.0, 380.0), WARM, 16.0).moving(Motion::Flicker),
            LampSpec::new((400.0, 640.0), CYAN, 16.0).moving(Motion::Circle {
                radius: 120.0,
                speed: 0.8,
            }),
            LampSpec::new((680.0, 380.0), PINK, 16.0),
        ],
        labels: Vec::new(),
        swatches: Vec::new(),
        clouds: Vec::new(),
    }
}

/// A U-shaped hull in open space, 8 canvas cells a metre. The arms' inner
/// walls have windows facing each other across an 18 m gap, the left arm
/// has one facing the planet, and the base is an 88 m hall with a single
/// lamp at its left end, to show where the light stops.
fn u_building() -> SceneContents {
    let mut c = Canvas::new(SPACE);
    // Floors, then the hull round each piece: 0.5 m (4 cells) thick.
    let arm_left = (v(200, 160), v(440, 640));
    let arm_right = (v(584, 160), v(824, 640));
    let base = (v(200, 636), v(824, 800));
    for (min, max) in [arm_left, arm_right, base] {
        c.rect(min, max, WALL);
    }
    for (min, max) in [arm_left, arm_right, base] {
        c.rect(min + 4, max - 4, FLOOR);
    }
    // Open the arms into the base.
    c.rect(v(204, 630), v(436, 640), FLOOR);
    c.rect(v(588, 630), v(820, 640), FLOOR);
    // Windows: facing each other across the gap, and the left arm's to the
    // planet.
    c.rect(v(436, 300), v(440, 420), GLASS);
    c.rect(v(584, 300), v(588, 420), GLASS);
    c.rect(v(200, 240), v(204, 340), GLASS);
    // A wall across each arm, with a door, so the windows have rooms.
    c.rect(v(204, 480), v(290, 484), WALL);
    c.rect(v(350, 480), v(436, 484), WALL);
    c.rect(v(588, 480), v(674, 484), WALL);
    c.rect(v(734, 480), v(820, 484), WALL);
    SceneContents {
        kinds: c.0,
        lamps: vec![
            LampSpec::new((400.0, 360.0), WARM, 16.0).moving(Motion::Flicker),
            LampSpec::new((640.0, 360.0), CYAN, 16.0).moving(Motion::Circle {
                radius: 120.0,
                speed: 0.8,
            }),
            LampSpec::new((240.0, 718.0), PINK, 16.0),
        ],
        labels: vec![Label {
            at: Vec2::new(200.0, 120.0),
            title: "A hull in open space",
            detail: "planet light through windows   L range   O sky",
        }],
        swatches: Vec::new(),
        clouds: Vec::new(),
    }
}

/// The gallery's hull in open space with its nine bays floored, and
/// helpers for a bay's label and positions.
struct Bays {
    c: Canvas,
    lamps: Vec<LampSpec>,
    labels: Vec<Label>,
    swatches: Vec<Swatch>,
    clouds: Vec<Cloud>,
}

impl Bays {
    fn new() -> Self {
        let mut c = Canvas::new(SPACE);
        let hull_max = HULL_MIN + 3 * BAY;
        c.rect(
            v(HULL_MIN - HALF_WALL, HULL_MIN - HALF_WALL),
            v(hull_max + HALF_WALL, hull_max + HALF_WALL),
            WALL,
        );
        for j in 0..3 {
            for i in 0..3 {
                let (min, size) = bay(i, j);
                c.rect(min, min + size, FLOOR);
            }
        }
        Self {
            c,
            lamps: Vec::new(),
            labels: Vec::new(),
            swatches: Vec::new(),
            clouds: Vec::new(),
        }
    }

    /// A swatch of `finish` in bay `(i, j)`, from `min` to `max` relative to
    /// its top left, in canvas cells.
    fn swatch(&mut self, i: i32, j: i32, min: IVec2, max: IVec2, finish: Finish) {
        let (at, _) = bay(i, j);
        self.swatches.push(Swatch {
            min: at + min,
            size: max - min,
            finish,
            drive: None,
            walk: None,
            lights: &[],
        });
    }

    /// A rover in bay `(i, j)`, driving round `at` in canvas cells.
    fn rover(&mut self, i: i32, j: i32, at: IVec2, radius: f32, speed: f32, heading: f32) {
        self.swatch(i, j, at - v(30, 19), at + v(30, 19), Finish::Rover);
        if let Some(swatch) = self.swatches.last_mut() {
            swatch.drive = Some(Drive {
                radius,
                speed,
                heading,
                centre: Vec2::ZERO,
            });
        }
    }

    fn label(&mut self, i: i32, j: i32, title: &'static str, detail: &'static str) {
        let (min, _) = bay(i, j);
        self.labels.push(Label {
            at: (min + 6).as_vec2(),
            title,
            detail,
        });
    }

    /// A point in bay `(i, j)`, relative to its top left, for a lamp.
    fn at(i: i32, j: i32, x: f32, y: f32) -> (f32, f32) {
        let (min, _) = bay(i, j);
        (min.x as f32 + x, min.y as f32 + y)
    }

    fn done(self) -> SceneContents {
        SceneContents {
            kinds: self.c.0,
            lamps: self.lamps,
            labels: self.labels,
            swatches: self.swatches,
            clouds: self.clouds,
        }
    }
}

/// Nine bays for the light and surface features past the gallery's: bounce
/// light, glowing fog, and how surfaces take the light.
fn materials() -> SceneContents {
    let mut b = Bays::new();

    // Glowing fog: sunbeams through the hull's windows cross a bay full of
    // haze, which shows them. A lamp in a cloud of smoke lights the cloud.
    {
        let (min, size) = bay(0, 0);
        let wall_x = HULL_MIN - HALF_WALL;
        for (y0, y1) in [(50, 80), (140, 160), (230, 250)] {
            b.c.rect(
                v(wall_x, min.y + y0),
                v(wall_x + 2 * HALF_WALL, min.y + y1),
                GLASS,
            );
        }
        b.c.rect(min, min + size, HAZE);
        b.c.rect(min + v(150, 120), min + v(166, 136), WALL);
        b.label(0, 0, "Glowing fog", "sunbeams in haze   G bounce   Y fog");
    }

    // Bounce light: a lamp between a red wall and a green one, in a white
    // room. The walls light the room in their colours.
    {
        let (min, size) = bay(1, 0);
        let inset = 40;
        let (lo, hi) = (min + inset, min + size - inset);
        b.c.rect(lo - 6, hi + 6, WHITE_WALL);
        b.c.rect(lo, hi, FLOOR);
        b.c.rect(v(lo.x - 6, lo.y), v(lo.x, hi.y), RED_WALL);
        b.c.rect(v(hi.x, lo.y), v(hi.x + 6, hi.y), GREEN_WALL);
        // A door, so the light spills out too.
        b.c.rect(
            v(min.x + size / 2 - 15, hi.y),
            v(min.x + size / 2 + 15, hi.y + 6),
            FLOOR,
        );
        b.c.rect(min + v(127, 150), min + v(167, 190), WHITE_WALL);
        // Low, so the light goes over it.
        b.swatch(1, 0, v(190, 85), v(220, 115), Finish::BlueBarrel);
        b.lamps
            .push(LampSpec::new(Bays::at(1, 0, 147.0, 90.0), WARM, 16.0));
        // Smoke lends the room its colour as walls do, with fog on.
        for (x, y, radius, colour, seed) in [
            (92.0, 172.0, 105.0, Vec3::new(0.62, 0.2, 0.95), 0.0),
            (208.0, 196.0, 85.0, Vec3::new(0.1, 0.75, 0.9), 40.0),
        ] {
            b.clouds.push(Cloud {
                at: Bays::at(1, 0, x, y).into(),
                radius,
                colour,
                seed,
            });
        }
        b.label(
            1,
            0,
            "Bounce light",
            "the walls lend the room their colour   G",
        );
    }

    // Lamps behind clouds of smoke: with fog on, each cloud glows with the
    // lamp's light and sends some of it on round the corner of a wall.
    {
        let (min, _) = bay(2, 0);
        b.c.rect(min + v(140, 30), min + v(152, 270), WALL);
        for (y, colour) in [(80, PINK), (210, CYAN)] {
            b.c.disc((min + v(95, y)).as_vec2(), 45.0, DENSE_SMOKE);
            b.lamps
                .push(LampSpec::new(Bays::at(2, 0, 60.0, y as f32), colour, 8.0));
        }
        b.label(
            2,
            0,
            "Glowing smoke",
            "smoke lit by its lamp lights the room   Y",
        );
    }

    // The surface bays: each a swatch with its maps under lamps that
    // circle, so the shading moves with the light. X turns shading off.
    let circling = |i, j, x, y, colour, brightness, radius, speed| {
        LampSpec::new(Bays::at(i, j, x, y), colour, brightness)
            .moving(Motion::Circle { radius, speed })
    };

    // Normal maps: hull plates with seams and rivets.
    b.swatch(0, 1, v(20, 40), v(274, 280), Finish::Plates);
    // A lit sprite driving over them: its normals and brushing turn too.
    b.rover(0, 1, v(147, 160), 100.0, 0.35, 0.0);
    b.lamps
        .push(circling(0, 1, 147.0, 160.0, WARM, 10.0, 90.0, 0.6));
    b.label(
        0,
        1,
        "Normal maps and lit sprites",
        "seams, rivets and a rover driving round   X",
    );

    // Shine: white domes, glossy at left to matte at right.
    b.swatch(1, 1, v(20, 40), v(274, 280), Finish::Gloss);
    b.lamps
        .push(circling(1, 1, 147.0, 160.0, COOL, 10.0, 100.0, 0.5));
    b.label(1, 1, "Roughness", "glossy to matte, left to right");

    // Brushed metal: polished, brushed along x and y, and spun, each a
    // dome and a disc.
    b.swatch(2, 1, v(20, 40), v(274, 280), Finish::Metal);
    b.lamps
        .push(circling(2, 1, 147.0, 160.0, WARM, 12.0, 110.0, 0.4));
    b.label(2, 1, "Metal", "polished, brushed across, down, spun");

    // Wet and dirty: tiles dry at the top, a puddle, then dirt.
    b.swatch(0, 2, v(20, 40), v(274, 280), Finish::Weathered);
    b.lamps
        .push(circling(0, 2, 147.0, 160.0, WARM, 10.0, 90.0, 0.5));
    b.label(0, 2, "Wet and dirty", "dry, puddle, dirt: top to bottom");

    // Emissive maps: a control desk whose screens glow, with a lamp swinging
    // past it that `P` cuts.
    b.swatch(1, 2, v(62, 95), v(232, 225), Finish::Console);
    b.lamps.push(
        LampSpec::new(Bays::at(1, 2, 147.0, 250.0), WARM, 10.0)
            .moving(Motion::Sweep { reach: 230.0 })
            .on(Power::Mains),
    );
    b.label(
        1,
        2,
        "Emissive maps",
        "screens still glow with the lamp off   P",
    );

    // Ambient occlusion: a storeroom's crates, barrels and pipe, and walls
    // round a corner, each darkening the floor beside it.
    {
        let (min, size) = bay(2, 2);
        b.c.rect(min + v(30, 262), min + v(36, size), WALL);
        b.c.rect(min + v(200, 262), min + v(206, size), WALL);
    }
    b.swatch(2, 2, v(37, 60), v(257, 250), Finish::Crates);
    b.lamps.push(
        LampSpec::new(Bays::at(2, 2, 160.0, 160.0), WARM, 10.0).moving(Motion::Circle {
            radius: 60.0,
            speed: 0.4,
        }),
    );
    b.label(
        2,
        2,
        "Ambient occlusion",
        "things shade what's close beside them",
    );

    b.done()
}

/// Rooms at their real size (8 canvas cells a metre) with people and
/// furniture that don't reach the ceiling: a corridor with lamps along both
/// walls, a room with the sun in its windows, one with three coloured lamps,
/// and two with one lamp each, a long one and a small one that moves.
fn shadows() -> SceneContents {
    let mut c = Canvas::new(SPACE);
    c.rect(v(322, 392), v(704, 632), WALL);
    for (min, max) in [
        (v(326, 396), v(520, 498)),
        (v(522, 396), v(700, 498)),
        // The corridor, 3 m wide.
        (v(326, 500), v(700, 524)),
        (v(326, 526), v(520, 628)),
        (v(522, 526), v(700, 628)),
    ] {
        c.rect(min, max, FLOOR);
    }
    // Doors to it.
    for x in [440, 640] {
        c.rect(v(x, 498), v(x + 9, 500), FLOOR);
        c.rect(v(x - 60, 524), v(x - 51, 526), FLOOR);
    }
    for y in [404, 444] {
        c.rect(v(322, y), v(326, y + 28), GLASS);
    }

    let mut lamps = Vec::new();
    for i in 0..6 {
        let x = 350.0 + 60.0 * i as f32;
        for y in [501.5, 522.5] {
            lamps.push(
                LampSpec::new((x, y), WARM, 7.0)
                    .strip(14.0, 6.0)
                    .on(Power::Mains),
            );
        }
    }
    let small = |x, y, colour, brightness| {
        let mut lamp = LampSpec::new((x, y), colour, brightness);
        lamp.radius = 6.0;
        lamp
    };
    lamps.push(small(512.0, 503.0, RED, 9.0).on(Power::Emergency));
    lamps.push(small(611.0, 401.0, RED, 14.0));
    lamps.push(small(529.0, 490.0, GREEN, 14.0));
    lamps.push(small(693.0, 490.0, BLUE, 16.0));
    lamps.push(LampSpec::new((423.0, 624.0), COOL, 5.0).strip(180.0, 6.0));
    lamps.push(small(611.0, 577.0, WARM, 14.0).moving(Motion::Circle {
        radius: 40.0,
        speed: 0.5,
    }));

    let mut swatches = Vec::new();
    let mut put = |x: i32, y: i32, finish: Finish, walk: Option<Walk>| {
        let half = match finish {
            Finish::Person(_) => v(4, 4),
            Finish::Table => v(8, 8),
            Finish::Stack => v(13, 5),
            _ => v(4, 4),
        };
        swatches.push(Swatch {
            min: v(x, y) - half,
            size: half * 2,
            finish,
            drive: None,
            walk,
            lights: &[],
        });
    };
    let walk = |by: (f32, f32), speed: f32, start: f32| {
        Some(Walk {
            by: Vec2::new(by.0, by.1),
            speed,
            start,
            from: Vec2::ZERO,
        })
    };
    // Down the corridor, at 1 to 1.5 m a second.
    put(334, 506, Finish::Person(0), walk((710.0, 0.0), 20.0, 0.1));
    put(334, 509, Finish::Person(1), walk((710.0, 0.0), 24.0, 0.42));
    put(334, 512, Finish::Person(2), walk((710.0, 0.0), 17.0, 0.68));
    put(334, 508, Finish::Person(3), walk((710.0, 0.0), 22.0, 1.15));
    put(570, 519, Finish::Stack, None);
    // In the sun.
    put(372, 440, Finish::Table, None);
    put(412, 474, Finish::Table, None);
    put(452, 452, Finish::Stack, None);
    put(350, 425, Finish::Person(1), None);
    put(394, 446, Finish::Person(3), None);
    put(470, 480, Finish::Barrel, None);
    put(480, 420, Finish::Person(0), walk((0.0, -110.0), 14.0, 0.3));
    // Among coloured lamps.
    put(611, 446, Finish::Table, None);
    put(580, 430, Finish::Person(2), None);
    put(645, 432, Finish::Barrel, None);
    put(600, 474, Finish::Stack, None);
    put(560, 460, Finish::Person(0), walk((220.0, 0.0), 14.0, 0.5));
    // By the long lamp.
    put(365, 580, Finish::Table, None);
    put(423, 570, Finish::Table, None);
    put(480, 580, Finish::Stack, None);
    put(394, 560, Finish::Person(2), None);
    put(450, 596, Finish::Person(1), None);
    // Round the small one.
    put(560, 560, Finish::Stack, None);
    put(650, 590, Finish::Table, None);
    put(600, 612, Finish::Barrel, None);
    put(607, 616, Finish::Barrel, None);
    put(660, 552, Finish::Person(3), None);
    put(580, 596, Finish::Person(0), None);

    let label = |x: f32, y: f32, title, detail| Label {
        at: Vec2::new(x, y),
        title,
        detail,
    };
    SceneContents {
        kinds: c.0,
        lamps,
        labels: vec![
            label(330.0, 378.0, "Sunlight", "crisp shadows   J K turn the sun"),
            label(530.0, 378.0, "Three lamps", "a shadow each   9 shadows"),
            label(
                330.0,
                636.0,
                "One long lamp",
                "soft shadows   / turns that off",
            ),
            label(
                530.0,
                636.0,
                "One small lamp",
                "M stops it   P cuts the corridor's",
            ),
        ],
        swatches,
        clouds: Vec::new(),
    }
}

/// Rooms in the dark: a bay with a rover driving round it, a store and a hazy
/// room each with someone looking about, and a corridor with people coming
/// both ways.
fn torches() -> SceneContents {
    let mut c = Canvas::new(SPACE);
    c.rect(v(322, 392), v(704, 632), WALL);
    for (min, max) in [
        (v(326, 396), v(560, 596)),
        (v(562, 396), v(700, 496)),
        (v(562, 498), v(700, 596)),
        (v(326, 598), v(700, 628)),
    ] {
        c.rect(min, max, FLOOR);
    }
    c.rect(v(562, 498), v(700, 596), HAZE);
    // Doors.
    c.rect(v(560, 440), v(562, 450), FLOOR);
    for x in [400, 620] {
        c.rect(v(x, 596), v(x + 10, 598), FLOOR);
    }
    // Pillars in the bay, and shelves in the store as high as the room.
    for (x, y) in [(350, 420), (532, 420), (350, 568), (532, 568)] {
        c.rect(v(x - 4, y - 4), v(x + 4, y + 4), WALL);
    }
    for x in [600, 625, 650] {
        c.rect(v(x, 400), v(x + 4, 436), WALL);
    }

    // One lamp still works, at the corridor's end.
    let mut lamps = vec![LampSpec::new((690.0, 626.0), WARM, 5.0).strip(14.0, 6.0)];
    // Screens on the desks along the bay's left wall, facing whoever is at
    // them, one of them turned.
    let desks = [(460, 0.0, CYAN), (500, 0.35, COOL), (540, 0.0, GREEN)];
    for (y, turn, colour) in desks {
        lamps.push(
            LampSpec::new((353.0, y as f32), colour, 5.0)
                .strip(12.0, 3.0)
                .facing(SCREEN_BEAM, FRAC_PI_2 + turn),
        );
    }

    let mut swatches = Vec::new();
    let mut put = |x: i32, y: i32, finish, walk, lights: &'static [Carried]| {
        let half = match finish {
            Finish::Table => v(8, 8),
            Finish::Stack => v(13, 5),
            Finish::Rover => v(30, 19),
            _ => v(4, 4),
        };
        swatches.push(Swatch {
            min: v(x, y) - half,
            size: half * 2,
            finish,
            drive: matches!(finish, Finish::Rover).then_some(Drive {
                radius: 100.0,
                speed: 0.35,
                heading: 0.35,
                centre: Vec2::ZERO,
            }),
            walk,
            lights,
        });
    };
    let walk = |by: (f32, f32), speed: f32, start: f32| {
        Some(Walk {
            by: Vec2::new(by.0, by.1),
            speed,
            start,
            from: Vec2::ZERO,
        })
    };
    put(441, 496, Finish::Rover, None, HEADLIGHTS);
    put(530, 470, Finish::Stack, None, &[]);
    put(540, 520, Finish::Barrel, None, &[]);
    put(530, 527, Finish::Barrel, None, &[]);
    put(500, 415, Finish::Table, None, &[]);
    put(440, 412, Finish::Stack, None, &[]);
    for (i, (y, ..)) in desks.into_iter().enumerate() {
        put(350, y, Finish::Table, None, &[]);
        if i != 2 {
            put(338, y, Finish::Person(i + 1), None, &[]);
        }
    }
    put(441, 580, Finish::Stack, None, &[]);
    put(526, 440, Finish::Person(2), None, &[]);
    // The store.
    put(
        576,
        470,
        Finish::Person(0),
        walk((190.0, 0.0), 10.0, 0.1),
        TORCH,
    );
    put(660, 476, Finish::Table, None, &[]);
    put(620, 462, Finish::Barrel, None, &[]);
    // The haze.
    put(
        576,
        560,
        Finish::Person(1),
        walk((180.0, 90.0), 10.0, 0.05),
        TORCH,
    );
    put(650, 530, Finish::Stack, None, &[]);
    put(640, 566, Finish::Barrel, None, &[]);
    // The corridor.
    put(
        340,
        608,
        Finish::Person(3),
        walk((660.0, 0.0), 20.0, 0.05),
        TORCH,
    );
    put(
        340,
        617,
        Finish::Person(2),
        walk((660.0, 0.0), 22.0, 1.35),
        TORCH,
    );
    put(430, 624, Finish::Stack, None, &[]);

    let label = |x: f32, y: f32, title, detail| Label {
        at: Vec2::new(x, y),
        title,
        detail,
    };
    SceneContents {
        kinds: c.0,
        lamps,
        labels: vec![
            label(
                330.0,
                378.0,
                "Headlights, screens",
                "M stops them   ; shines them all round",
            ),
            label(566.0, 378.0, "Torch", "9 shadows   G bounce light"),
            label(
                330.0,
                636.0,
                "Both ways",
                "one lamp still works, on the right",
            ),
            label(566.0, 636.0, "Haze, above", "Y fog, with bounce light"),
        ],
        swatches,
        clouds: Vec::new(),
    }
}
