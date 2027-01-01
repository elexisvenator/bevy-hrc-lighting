//! Layer 0: what lights and blocks light, as shapes in the world, and how
//! they're drawn into a grid's cells.
//!
//! A game doesn't paint cells. It has walls, rooms, lamps and clouds of
//! smoke at positions in its own world units, and a grid that sits
//! somewhere among them at some cell size. Every frame the grid's emission
//! and absorption are drawn afresh from:
//!
//! - a **background**: what fills every cell first (empty space, open or
//!   not);
//! - **shapes** ([`Shape`]): capsules (walls, lamps, conduits; a disc is a
//!   capsule of no length), rectangles (square walls, tiles, screens) and
//!   triangles (rooms, hull fills, anything a polygon covers);
//! - **layers** ([`Layer`]): images stretched over a rectangle of the world
//!   (smoke and gas from a simulation, or a painted canvas).
//!
//! All three add up: emission and absorption both sum where things overlap,
//! so a lamp in smoke behind glass needs no rules for which wins.
//!
//! # Units
//!
//! Materials are per world unit: a shape's [`LightMaterial`] is radiance added
//! and extinction per unit of the world's length, not per cell, so the same
//! wall stays the same wall whatever the grid's cell size. Drawing
//! multiplies by the cell size.
//!
//! # Partial cover
//!
//! A cell that a shape half covers gets half its material, so light
//! changes smoothly as things move by less than a cell, and the total a
//! shape adds doesn't depend on where it falls against the cells:
//!
//! - **Capsules** use their distance field: a cell's cover is `½ − d`,
//!   clamped to 0–1, with `d` the distance from its centre to the edge in
//!   cells. Thinner than a cell, they're drawn a cell wide and their
//!   material thinned to match, so a hairline conduit or a lamp smaller
//!   than a cell still adds exactly its own light. A capsule can also be
//!   given a least width in cells ([`Shape::at_least`]): walls must stay
//!   opaque however far the camera zooms out.
//! - **Rectangles** are covered by how much of a cell's width lies between
//!   each pair of sides, one times the other. That's exact where they're
//!   square to the grid, so tiles side by side leave no gap and don't
//!   overlap. Thin ones are drawn a cell wide and thinned, as capsules are.
//! - **Triangles** count 4 × 4 points in each cell. Triangles that share an
//!   edge split its cells between them, so a polygon cut into triangles
//!   ([`Shape::polygon`]) covers each cell once.
//!
//! Lamps are the exception: a cell one half covers shows half its light and
//! blocks half of what crosses it, rather than holding half its material.
//! They're dense, so half their material still blocks and shines nearly as
//! much as all of it: a lamp would look up to a cell wider than it is,
//! brighter on coarse grids, and its light would waver as it moved. So where
//! a shape both glows and absorbs, its cover counts as an alpha
//! ([`GridShape::filling`]). Thin glows come to the same either way. Walls
//! keep the rule above: a thin diagonal one is made of half covered cells,
//! and has to stay opaque.
//!
//! That's not all that makes a moving lamp's light waver. Rays are two to
//! four cells apart, so a small lamp, or a crisp edge, falls between them now
//! and on one then. [`Shape::steady`] has a lamp fade over a few cells
//! instead, with as much light as before. What fades past a wall is left out
//! ([`Painting::draw_shapes`]).
//!
//! The GPU draws with the same formulas (`paint.wesl`), so [`Painting`]
//! here is its reference.
//!
//! # Open space
//!
//! A shape adds `open` × its cover to each cell's openness, and a cell is
//! open space where that comes to more than ½ (see
//! [`Scene::set_open`]). Space is usually the background (`open` 1), and
//! the hull's fills close it again with `open` −1.

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;
use glam::{Affine2, IVec2, UVec2, Vec2, Vec3, Vec4};

use crate::sun::{how_open, step_transmittance};
use crate::{Aim, LightMaterial, Lobes, Rgb, Scene, Tag};

/// Where a grid sits in the world: its top left corner and its cell size,
/// in world units. The world's `+y` is up and the grid's is down (row 0 at
/// the top), as in Bevy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The world position of the grid's top left corner.
    pub top_left: Vec2,
    /// World units per cell.
    pub cell_size: f32,
}

impl Placement {
    /// A grid of `size` cells of `cell_size`, centred on `centre`.
    pub fn centred(centre: Vec2, size: UVec2, cell_size: f32) -> Self {
        let half = size.as_vec2() * cell_size / 2.0;
        Self {
            top_left: Vec2::new(centre.x - half.x, centre.y + half.y),
            cell_size,
        }
    }

    /// A world position in grid cells (fractional), `+y` down.
    pub fn to_grid(&self, world: Vec2) -> Vec2 {
        Vec2::new(world.x - self.top_left.x, self.top_left.y - world.y) / self.cell_size
    }

    /// A position in grid cells as a world position.
    pub fn to_world(&self, grid: Vec2) -> Vec2 {
        Vec2::new(
            self.top_left.x + grid.x * self.cell_size,
            self.top_left.y - grid.y * self.cell_size,
        )
    }
}

/// The outline of a [`Shape`], in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Debug, Clone, PartialEq)
)]
#[non_exhaustive]
pub enum ShapeOutline {
    /// Every point within `radius` of the segment from `a` to `b`: a wall, a
    /// strip light, or a disc when `a` is `b`.
    Capsule {
        /// One end of the segment.
        a: Vec2,
        /// The other end.
        b: Vec2,
        /// Half its width, which the rounded ends reach past the segment.
        radius: f32,
    },
    /// A triangle, either way round.
    Triangle([Vec2; 3]),
    /// A rectangle at any angle, or one that's been squashed askew: three of
    /// its corners in order, either way round. The fourth is across from the
    /// second.
    Parallelogram([Vec2; 3]),
}

/// Something that lights or blocks light: an outline and what fills it.
///
/// ```
/// # use glam::{Vec2, Vec3};
/// # use hrc_lighting::LightMaterial;
/// # use hrc_lighting::shapes::Shape;
/// // A red wall, which stays solid however far the view zooms out.
/// let wall = Shape::line(Vec2::ZERO, Vec2::new(200.0, 0.0), 8.0, LightMaterial::wall())
///     .with_albedo(Vec3::new(0.8, 0.1, 0.1))
///     .at_least(1.0);
///
/// // A torch to carry about, whose light doesn't shimmer as it moves.
/// let flame = LightMaterial::lamp(Vec3::new(20.0, 12.0, 5.0));
/// let torch = Shape::disc(Vec2::new(60.0, 40.0), 4.0, flame).steady();
///
/// // Mist that fills a room of any outline, and glows where light crosses it.
/// let corners = [(0.0, 0.0), (90.0, 0.0), (90.0, 40.0), (0.0, 70.0)].map(Vec2::from);
/// let mist = LightMaterial::medium(Vec3::splat(0.99));
/// let room: Vec<Shape> = Shape::polygon(&corners, mist)
///     .into_iter()
///     .map(|part| part.with_scatter(0.01))
///     .collect();
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub struct Shape {
    /// Where it is and how big, in world units.
    pub outline: ShapeOutline,
    /// What fills it, per world unit: see [`shapes`](self#units).
    pub material: LightMaterial,
    /// Added to each covered cell's openness, times its cover: 1 marks open
    /// space, −1 closes it, 0 leaves it.
    pub open: f32,
    /// The least width a capsule or rectangle is drawn at, in cells (0 for
    /// none). It widens the shape itself, not only how it's drawn: a 10 cm
    /// wall drawn into 1 m cells with `at_least(1.0)` blocks a cell's width
    /// of light. Triangles ignore it.
    pub min_width: f32,
    /// How far past its edge a lamp's light fades, in cells (0 for a crisp
    /// edge): see [`Shape::steady`]. Only capsules that both glow and absorb
    /// fade.
    pub fade: f32,
    /// What colour a wall's faces reflect, linear RGB 0 to 1, for bounce
    /// light ([`Bounce`](crate::Bounce)). `None` leaves the colour to what
    /// else covers the cell, or [`Bounce::wall_albedo`](crate::Bounce) if
    /// nothing does. Overlapping shapes average theirs, weighted by cover.
    /// For a medium that scatters, the hue of the light it does: how much is
    /// up to `scatter`, so its brightest channel counts as 1.
    pub albedo: Option<Vec3>,
    /// How much of the light crossing it a medium scatters, per world unit
    /// like absorption (and at most it): smoke or fog that glows where light
    /// passes through ([`Bounce::scatter`](crate::Bounce)).
    pub scatter: f32,
    /// Has its light shine one way (see [`aim`](crate::aim)), in a grid whose
    /// settings have `aimed` on. Without, it shines all round. Where two such shapes overlap, the later one has
    /// the cell's light, and so has either over one that shines all round.
    pub aim: Option<Aim>,
}

impl Default for Shape {
    /// A disc of radius 1 made of nothing, to fill in from.
    fn default() -> Self {
        Self::disc(Vec2::ZERO, 1.0, LightMaterial::EMPTY)
    }
}

impl Shape {
    /// A disc of `radius` around `centre`.
    pub fn disc(centre: Vec2, radius: f32, material: LightMaterial) -> Self {
        Self::capsule(centre, centre, radius, material)
    }

    /// A line from `a` to `b`, `width` wide, with round ends.
    pub fn line(a: Vec2, b: Vec2, width: f32, material: LightMaterial) -> Self {
        Self::capsule(a, b, width / 2.0, material)
    }

    /// Every point within `radius` of the segment from `a` to `b`.
    pub fn capsule(a: Vec2, b: Vec2, radius: f32, material: LightMaterial) -> Self {
        Self::new(ShapeOutline::Capsule { a, b, radius }, material)
    }

    /// A rectangle of `size` around `centre`, with square corners.
    pub fn rect(centre: Vec2, size: Vec2, material: LightMaterial) -> Self {
        let half = size / 2.0;
        let corners = [
            centre - half,
            centre + Vec2::new(half.x, -half.y),
            centre + half,
        ];
        Self::new(ShapeOutline::Parallelogram(corners), material)
    }

    /// A triangle.
    pub fn triangle(points: [Vec2; 3], material: LightMaterial) -> Self {
        Self::new(ShapeOutline::Triangle(points), material)
    }

    /// What `points` go round, either way, cut into triangles: rooms, hulls
    /// and anything else with corners, dents and all. Its outline mustn't
    /// cross itself, or what it covers may come out wrong.
    ///
    /// Together the triangles cover each cell once. Those of a lamp are a
    /// little less solid along the cuts, which its light hardly shows (by 2%
    /// in it, and up to 9% right beside a corner); [`Shape::rect`] has none.
    ///
    /// [`at_least`](Self::at_least) does nothing for triangles, so a wall much
    /// thinner than a cell lets light through. Make thin walls of
    /// [`Shape::line`]s or [`Shape::rect`]s.
    pub fn polygon(points: &[Vec2], material: LightMaterial) -> Vec<Self> {
        triangles(points)
            .into_iter()
            .map(|points| Self::triangle(points, material))
            .collect()
    }

    /// `outline` filled with `material`.
    pub fn new(outline: ShapeOutline, material: LightMaterial) -> Self {
        Self {
            outline,
            material,
            open: 0.0,
            min_width: 0.0,
            fade: 0.0,
            albedo: None,
            scatter: 0.0,
            aim: None,
        }
    }

    /// The shape's surface reflecting `albedo` (linear RGB, 0 to 1) of the
    /// light that falls on it, for bounce light.
    #[must_use]
    pub fn with_albedo(self, albedo: impl Rgb) -> Self {
        Self {
            albedo: Some(albedo.rgb()),
            ..self
        }
    }

    /// The shape scattering `scatter` per world unit of the light crossing
    /// it (at most its absorption), for glowing fog. With an
    /// [albedo](Self::with_albedo), in that colour: coloured smoke.
    #[must_use]
    pub fn with_scatter(self, scatter: f32) -> Self {
        Self { scatter, ..self }
    }

    /// The shape's light shining one way.
    #[must_use]
    pub fn aimed(self, aim: Aim) -> Self {
        Self {
            aim: Some(aim),
            ..self
        }
    }

    /// The shape adding `open` to the openness of the cells it covers.
    #[must_use]
    pub fn with_open(self, open: f32) -> Self {
        Self { open, ..self }
    }

    /// The shape moved, turned and scaled by `by`, and the way it shines with
    /// it. A capsule's radius scales by the mean of x and y.
    #[must_use]
    pub fn transformed(&self, by: Affine2) -> Self {
        let point = |p: Vec2| by.transform_point2(p);
        let outline = match self.outline {
            ShapeOutline::Capsule { a, b, radius } => {
                let scale = by.matrix2.x_axis.length() + by.matrix2.y_axis.length();
                ShapeOutline::Capsule {
                    a: point(a),
                    b: point(b),
                    radius: radius * scale / 2.0,
                }
            }
            ShapeOutline::Triangle(points) => ShapeOutline::Triangle(points.map(point)),
            ShapeOutline::Parallelogram(points) => ShapeOutline::Parallelogram(points.map(point)),
        };
        let aim = self.aim.map(|aim| Aim {
            angle: by.transform_vector2(Vec2::from_angle(aim.angle)).to_angle(),
            ..aim
        });
        Self {
            outline,
            aim,
            ..*self
        }
    }

    /// The shape drawn at least `cells` wide, if it's a capsule or a rectangle:
    /// see [`min_width`](Self::min_width).
    #[must_use]
    pub fn at_least(self, cells: f32) -> Self {
        Self {
            min_width: cells,
            ..self
        }
    }

    /// The lamp with an edge that fades, so its light doesn't shimmer as it
    /// moves: for torches, headlights and whatever else is carried about. A
    /// torch two cells across wavers by 4% without it, and 0.2% with.
    ///
    /// It gives as much light as before, but from up to [`STEADY_FADE`] cells
    /// further out, and looks that much bigger and softer itself. Walls hide
    /// what would be behind them, so it's dimmer right beside one, by up to a
    /// quarter for a torch. So leave lamps that stay put as they are. Only
    /// discs and lines fade: it does nothing to the rest.
    #[must_use]
    pub fn steady(self) -> Self {
        Self {
            fade: STEADY_FADE,
            ..self
        }
    }

    /// The shape in the cells of a grid at `placement`: what the CPU and
    /// GPU both draw. How it spreads, if it's aimed, goes in the grid's
    /// `lobes`, for the engine ([`Scene::set_lobes`] on the CPU).
    #[expect(clippy::missing_panics_doc, reason = "every shape is wanted")]
    pub fn in_grid(&self, placement: &Placement, lobes: &mut Lobes) -> GridShape {
        self.fit(placement, lobes, |_| true).expect("wanted")
    }

    /// The same, or `None` if none of it is on a grid of `size` cells, which
    /// takes next to no time to tell.
    pub fn on_grid(
        &self,
        placement: &Placement,
        size: UVec2,
        lobes: &mut Lobes,
    ) -> Option<GridShape> {
        self.fit(placement, lobes, |shape| {
            let (min, max) = shape.cells();
            max.cmpge(IVec2::ZERO).all() && min.cmplt(size.as_ivec2()).all()
        })
    }

    /// The shape in a grid's cells, unless it isn't `wanted`, going by its
    /// outline.
    fn fit(
        &self,
        placement: &Placement,
        lobes: &mut Lobes,
        wanted: impl Fn(&GridShape) -> bool,
    ) -> Option<GridShape> {
        let cell_size = placement.cell_size;
        let full = LightMaterial {
            emission: self.material.emission * cell_size,
            absorption: self.material.absorption * cell_size,
        };
        if let ShapeOutline::Capsule { a, b, radius } = self.outline
            && self.fade > 0.0
            && is_lamp(&full)
        {
            let (a, b) = (placement.to_grid(a), placement.to_grid(b));
            let radius = (radius / cell_size).max(self.min_width / 2.0);
            let outer = (radius + self.fade).max(1.5 * self.fade);
            let mut shape = GridShape::bare(ShapeKind::Capsule, [a, b, b], outer);
            return wanted(&shape).then(|| {
                shape.tag = self.tag(lobes);
                self.fading(shape, radius, full, cell_size)
            });
        }
        // `width`: how wide a shape is over how wide it's drawn, on average
        // over every way of looking at it.
        let (bare, scale, width) = match self.outline {
            ShapeOutline::Capsule { a, b, radius } => {
                let (a, b) = (placement.to_grid(a), placement.to_grid(b));
                let length = a.distance(b);
                let radius = (radius / cell_size).max(self.min_width / 2.0);
                let drawn = radius.max(MIN_CAPSULE_RADIUS);
                let bare = GridShape::bare(ShapeKind::Capsule, [a, b, b], drawn);
                if !wanted(&bare) {
                    return None;
                }
                // The capsule's true area over the sum of its cells' cover,
                // so thin ones add only what they cover. Small ones sum it
                // (it depends on where they fall against the cells by up to
                // 15% for the smallest); bigger ones use the sum over the
                // plane, which it comes close to.
                let area = 2.0 * radius * length + std::f32::consts::PI * radius * radius;
                let covered = bare
                    .total_cover()
                    .unwrap_or_else(|| capsule_cover_integral(length, drawn));
                // A convex shape's mean width is its perimeter over π.
                let round = |radius: f32| length + std::f32::consts::PI * radius;
                let width = round(radius) / round(drawn);
                (bare, area / covered, width)
            }
            ShapeOutline::Triangle(points) => {
                let points = points.map(|p| placement.to_grid(p));
                let bare = GridShape::bare(ShapeKind::Triangle, points, 0.0);
                if !wanted(&bare) {
                    return None;
                }
                (bare, 1.0, 1.0)
            }
            ShapeOutline::Parallelogram(points) => {
                let sides = Sides::of(points.map(|p| placement.to_grid(p)));
                let sides = sides.at_least(self.min_width);
                // Thin ones are drawn a cell wide and thinned, as capsules.
                let drawn = sides.at_least(2.0 * MIN_CAPSULE_RADIUS);
                let bare = GridShape::bare(ShapeKind::Parallelogram, drawn.corners(), 0.0);
                if !wanted(&bare) {
                    return None;
                }
                let (scale, width) = if drawn == sides {
                    (1.0, 1.0)
                } else {
                    // Its cells' cover comes to its area, exactly if it's
                    // square to the grid.
                    let summed = (!drawn.square_to_grid()).then(|| bare.total_cover());
                    let covered = summed.flatten().unwrap_or(drawn.area());
                    let round = |sides: &Sides| sides.lengths.element_sum();
                    (sides.area() / covered, round(&sides) / round(&drawn))
                };
                (bare, scale, width)
            }
        };
        let per_cell = cell_size * scale;
        let LightMaterial {
            emission,
            absorption,
        } = if is_lamp(&full) {
            // Something dense is seen by its width, something thin by its
            // area.
            let dense = Vec3::ONE - (-full.absorption).exp();
            filling(&full, scale + (width - scale) * dense)
        } else {
            LightMaterial {
                emission: full.emission * scale,
                absorption: full.absorption * scale,
            }
        };
        Some(GridShape {
            emission,
            absorption,
            open: self.open * scale,
            // Weighted by cover, which thin capsules thin like the rest, and
            // by how opaque it is: it's walls that bounce light, so what
            // floor shares a wall's cell hardly counts.
            albedo: self.albedo.map_or(Vec4::ZERO, |a| {
                let weight = (1.0 - (-absorption.min_element()).exp()).max(LEAST_SURFACE);
                a.clamp(Vec3::ZERO, Vec3::ONE).extend(1.0) * scale * weight
            }),
            scatter: self.scatter * per_cell,
            tag: self.tag(lobes),
            ..bare
        })
    }

    /// The way it shines in the grid's frame, whose y is down.
    fn tag(&self, lobes: &mut Lobes) -> Tag {
        self.aim.map_or(Tag::NONE, |aim| {
            Tag::new(lobes.place(aim.lobe()), -aim.angle)
        })
    }

    /// A capsule lamp whose edge fades, `radius` cells wide either side and drawn
    /// as `shape`, of `full` per cell.
    ///
    /// Its light fades from `fade` cells inside its edge to as far outside, a
    /// tiny one's from its middle. And it's only as dense as it takes to look
    /// as wide as it is, on average over every way of looking at it, so it
    /// gives as much light and blocks as much: where something is opaque its
    /// edge is a crisp one, however it fades.
    fn fading(
        &self,
        mut shape: GridShape,
        radius: f32,
        full: LightMaterial,
        cell_size: f32,
    ) -> GridShape {
        let outer = shape.radius;
        shape.fade = (2.0 * self.fade).min(outer);
        shape.open = self.open;
        let length = shape.points[0].distance(shape.points[1]);
        let area = 2.0 * radius * length + std::f32::consts::PI * radius * radius;
        // As wide as it is where it's opaque: a convex shape's mean width is
        // its perimeter over π. Something thin is seen by its area.
        let solid = length * std::f32::consts::FRAC_2_PI + 2.0 * radius;
        let views = Views::of(length, outer, |d| faded(outer, shape.fade, d));
        let density = |full: f32| {
            let width = solid * -(-full * area / solid.max(1e-6)).exp_m1();
            views.density_as_wide_as(width)
        };
        let first = density(full.absorption.x);
        let densities = if full.absorption == Vec3::splat(full.absorption.x) {
            Vec3::splat(first)
        } else {
            Vec3::new(
                first,
                density(full.absorption.y),
                density(full.absorption.z),
            )
        };
        let share = densities / full.absorption;
        shape.emission = full.emission * share;
        shape.absorption = densities;
        shape.albedo = self.albedo.map_or(Vec4::ZERO, |a| {
            let weight = (1.0 - (-densities.min_element()).exp()).max(LEAST_SURFACE);
            a.clamp(Vec3::ZERO, Vec3::ONE).extend(1.0) * weight
        });
        shape.scatter = self.scatter * cell_size * share.min_element();
        shape
    }
}

/// What `points` go round, cut into triangles by taking corners off it that
/// have nothing else in them.
fn triangles(points: &[Vec2]) -> Vec<[Vec2; 3]> {
    let mut left = points.to_vec();
    left.dedup();
    while left.len() > 1 && left.first() == left.last() {
        left.pop();
    }
    let area: f32 = (0..left.len())
        .map(|i| (left[i] - left[0]).perp_dot(left[(i + 1) % left.len()] - left[0]))
        .sum();
    let mut cut = Vec::with_capacity(left.len().saturating_sub(2));
    while left.len() >= 3 {
        let n = left.len();
        let corner = |i: usize| [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
        // How far it sticks out: under 0 for a dent, 0 for no corner at all.
        let out = |i: usize| {
            let [a, b, c] = corner(i);
            (b - a).perp_dot(c - b) * area.signum()
        };
        let empty = |i: usize| {
            let [a, b, c] = corner(i);
            left.iter()
                .all(|&p| p == a || p == b || p == c || !touches_triangle(p, [a, b, c]))
        };
        // One that crosses itself can have none: then any that sticks out.
        let next = (0..n)
            .find(|&i| out(i) > 0.0 && empty(i))
            .or_else(|| (0..n).find(|&i| out(i) == 0.0))
            .or_else(|| (0..n).find(|&i| out(i) > 0.0))
            .unwrap_or(0);
        if out(next) > 0.0 {
            cut.push(corner(next));
        }
        left.remove(next);
    }
    cut
}

/// A parallelogram by its middle and the way and length of its sides.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sides {
    centre: Vec2,
    ways: [Vec2; 2],
    lengths: Vec2,
}

impl Sides {
    /// From three corners. One with no width gets some way to grow.
    fn of([a, b, c]: [Vec2; 3]) -> Self {
        let (u, v) = (b - a, c - b);
        let mut lengths = Vec2::new(u.length(), v.length());
        let mut ways = match (u.try_normalize(), v.try_normalize()) {
            (Some(u), Some(v)) => [u, v],
            (Some(u), None) => [u, u.perp()],
            (None, Some(v)) => [v.perp(), v],
            (None, None) => [Vec2::X, Vec2::Y],
        };
        if ways[0].perp_dot(ways[1]).abs() < 1e-3 {
            // Squashed flat: a line.
            ways[1] = ways[0].perp();
            lengths = Vec2::new(lengths.x.max(lengths.y), 0.0);
        }
        Self {
            centre: (a + c) / 2.0,
            ways,
            lengths,
        }
    }

    /// Its width along a side over the side's length.
    fn squareness(&self) -> f32 {
        self.ways[0].perp_dot(self.ways[1]).abs()
    }

    /// The same, `width` wide at least, both ways.
    fn at_least(&self, width: f32) -> Self {
        Self {
            lengths: self.lengths.max(Vec2::splat(width / self.squareness())),
            ..*self
        }
    }

    fn area(&self) -> f32 {
        self.lengths.x * self.lengths.y * self.squareness()
    }

    /// Three corners in order.
    fn corners(&self) -> [Vec2; 3] {
        let u = self.ways[0] * self.lengths.x / 2.0;
        let v = self.ways[1] * self.lengths.y / 2.0;
        [
            self.centre - u - v,
            self.centre + u - v,
            self.centre + u + v,
        ]
    }

    /// Whether its sides run along the grid's rows and columns, as near as
    /// turns by quarters come.
    fn square_to_grid(&self) -> bool {
        self.ways.iter().all(|way| way.abs().min_element() < 1e-5)
    }
}

/// How far past its edge a [steady](Shape::steady) lamp fades, in cells.
pub const STEADY_FADE: f32 = 2.0;

/// How much of a cell `d` cells from its middle a capsule of `radius` fills,
/// whose light fades over `fade` cells at its edge. Smoothly at both ends.
fn faded(radius: f32, fade: f32, d: f32) -> f32 {
    smooth(((radius - d) / fade).clamp(0.0, 1.0))
}

/// From 0 to 1, level at both ends.
fn smooth(u: f32) -> f32 {
    u * u * (3.0 - 2.0 * u)
}

/// How much of a fading capsule lines across it go through, looking at it
/// from all round.
struct Views {
    /// How deep, if it were 1 dense, and how much width each line stands for,
    /// over that of all of them.
    lines: [(f32, f32); Self::WAYS * Self::LINES],
    /// How many of those there are.
    count: usize,
}

impl Views {
    /// Ways of looking at it: enough for a strip light to give within 1% of
    /// its light.
    const WAYS: usize = 4;
    const LINES: usize = 12;
    const STEPS: usize = 16;

    /// A capsule `length` long, that fills `filled(d)` of what's `d` from its
    /// middle line, and nothing past `outer`.
    fn of(length: f32, outer: f32, filled: impl Fn(f32) -> f32) -> Self {
        let mut lines = [(0.0, 0.0); Self::WAYS * Self::LINES];
        let half = length / 2.0;
        // From along it to straight across. A disc looks the same from all.
        let ways = if length > 0.0 { Self::WAYS } else { 1 };
        for way in 0..ways {
            let quarter = (way as f32 + 0.5) / ways as f32;
            let along = Vec2::from_angle(quarter * std::f32::consts::FRAC_PI_2);
            let reach = half * along.y + outer;
            let far = half * along.x + outer;
            for line in 0..Self::LINES {
                // One half is as the other.
                let across = (line as f32 + 0.5) / Self::LINES as f32 * reach;
                let mut depth = 0.0;
                for step in 0..Self::STEPS {
                    let at = ((step as f32 + 0.5) / Self::STEPS as f32 * 2.0 - 1.0) * far;
                    let p = at * along + across * along.perp();
                    let d = Vec2::new((p.x.abs() - half).max(0.0), p.y).length();
                    depth += filled(d);
                }
                lines[way * Self::LINES + line] = (
                    depth * 2.0 * far / Self::STEPS as f32,
                    2.0 * reach / (Self::LINES * ways) as f32,
                );
            }
        }
        Self {
            lines,
            count: ways * Self::LINES,
        }
    }

    /// How dense it is if it looks `width` wide on average.
    fn density_as_wide_as(&self, width: f32) -> f32 {
        // Newton's method, from as if it were thin, which is never too dense.
        // Width grows ever slower with density, so no step goes too far.
        let lines = &self.lines[..self.count];
        let thin: f32 = lines.iter().map(|(depth, w)| depth * w).sum();
        let mut density = width / thin.max(1e-6);
        for _ in 0..8 {
            let (mut seen, mut slope) = (0.0, 0.0);
            for &(depth, w) in lines {
                let through = (-density * depth).exp();
                seen += w * (1.0 - through);
                slope += w * depth * through;
            }
            let more = (width - seen) / slope.max(1e-6);
            density += more;
            if more < 1e-4 * density {
                break;
            }
        }
        density
    }
}

/// What hides lamps that fade.
struct Walls {
    size: UVec2,
    /// How solid each cell is: 1 for a wall, 0 for what light gets through
    /// (from [`SOLID`](crate::sun::SOLID) up), such as smoke.
    solid: Vec<f32>,
}

impl Walls {
    fn at(&self, cell: IVec2) -> f32 {
        if crate::scene::inside(cell, self.size) {
            self.solid[(cell.y as u32 * self.size.x + cell.x as u32) as usize]
        } else {
            0.0
        }
    }

    /// How much of the capsule `shape` is seen from the cell centred on
    /// `centre`: nothing if there's a cell's width of wall between it and the
    /// nearest of the shape's middle line. Smoothly, or the steps in a leaning
    /// wall would have light blink as lamps go along it. The cell the middle
    /// is in doesn't count, as it's often only partly wall.
    fn seen(&self, shape: &GridShape, centre: Vec2) -> f32 {
        let start = nearest_on_segment(centre, shape.points[0], shape.points[1]);
        let along = centre - start;
        let far = along.length();
        let way = along.signum().as_ivec2();
        let mut cell = start.floor().as_ivec2();
        let crossed = (centre.floor().as_ivec2() - cell).abs();
        // How far along the line it next crosses into another column and row.
        let still = along.cmpeq(Vec2::ZERO);
        let each = Vec2::select(still, Vec2::ZERO, along.abs().recip());
        let edge = (cell + way.max(IVec2::ZERO)).as_vec2();
        let mut next = Vec2::select(still, Vec2::splat(1e9), (edge - start) / along);
        let (mut at, mut hidden) = (0.0_f32, 0.0);
        let steps = crossed.x + crossed.y;
        for step in 0..=steps {
            let end = if step == steps {
                1.0
            } else {
                next.min_element()
            };
            let through = (end - at).max(0.0) * far;
            if step > 0 {
                hidden += through * self.at(cell);
            }
            at = at.max(end);
            if next.x < next.y {
                cell.x += way.x;
                next.x += each.x;
            } else {
                cell.y += way.y;
                next.y += each.y;
            }
        }
        1.0 - smooth(hidden.min(1.0))
    }
}

/// Whether a material both glows and absorbs in every channel, so its cover
/// is an alpha (see [`shapes`](self#partial-cover)).
fn is_lamp(material: &LightMaterial) -> bool {
    material.emission.max_element() > 0.0 && material.absorption.min_element() > 0.0
}

/// What blocks and shows `cover` (0 to 1, by channel) of what `material`
/// does: `1 − exp(−σ′) = cover × (1 − exp(−σ))`, and the radiance it shows
/// when opaque, emission over absorption, unchanged.
fn filling(material: &LightMaterial, cover: Vec3) -> LightMaterial {
    let depth = Vec3::from_array(std::array::from_fn(|i| {
        let full = material.absorption[i];
        if full < THIN {
            return full * cover[i];
        }
        // Never quite none, whose logarithm is infinite.
        let clear = (-full).exp().max(1e-30);
        -(1.0 - cover[i] * (1.0 - clear)).max(clear).ln()
    }));
    LightMaterial {
        emission: material.emission * depth / material.absorption,
        absorption: depth,
    }
}

/// The optical depth under which cover is as good as linear, and the
/// logarithm loses more than it gives.
const THIN: f32 = 1e-3;
/// The weight of the albedo of what isn't opaque at all against a wall's:
/// it only counts in a cell where nothing opaque has one, such as walls
/// drawn with none over a layer that has. `layer.wesl` has the same.
const LEAST_SURFACE: f32 = 1.0 / 256.0;
/// Capsules are drawn at least this wide either side, in cells, so their
/// cover is smooth.
const MIN_CAPSULE_RADIUS: f32 = 0.5;
/// Capsules within this many cells (their bounds) have their cover summed.
const SUMMED_CELLS: f32 = 256.0;
/// Points per side counted in each cell for triangles.
const TRIANGLE_SAMPLES: u32 = 4;
/// A cell whose centre is this far inside a triangle has every point
/// inside, and this far outside none: the points are within ⅜√2 of it.
const SURE: f32 = 0.54;

/// The sum of `½ − d` (clamped) over the plane for a capsule `length` long
/// with `radius` ≥ ½: the average area of the capsule grown by every
/// amount from −½ to ½, `2rL + π(r² + 1/12)`.
fn capsule_cover_integral(length: f32, radius: f32) -> f32 {
    2.0 * radius * length + std::f32::consts::PI * (radius * radius + 1.0 / 12.0)
}

/// What kind of outline a [`GridShape`] has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    /// [`ShapeOutline::Capsule`].
    Capsule = 0,
    /// [`ShapeOutline::Triangle`].
    Triangle = 1,
    /// [`ShapeOutline::Parallelogram`].
    Parallelogram = 2,
}

/// A [`Shape`] in grid cells, ready to draw: points in cells, materials per
/// cell with the thinning of thin ones applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridShape {
    /// What its points mean.
    pub kind: ShapeKind,
    /// A capsule's ends are the first two; a triangle's corners all three, and
    /// three of a parallelogram's in order, at least a cell across.
    pub points: [Vec2; 3],
    /// A capsule's radius as drawn, in cells.
    pub radius: f32,
    /// How far in from there it fades, in cells, or 0 for a crisp edge
    /// ([`Shape::steady`]).
    pub fade: f32,
    /// What it emits per cell, for a cell it covers fully.
    pub emission: Vec3,
    /// What it absorbs per cell, for a cell it covers fully.
    pub absorption: Vec3,
    /// What it adds to the openness of a cell it covers fully ([`Shape::open`]).
    pub open: f32,
    /// Albedo times its weight, `.rgb`, and the weight, `.w`, for a cell it
    /// covers fully: the surface texture adds these up, so dividing by
    /// `.w` gives the cover-weighted mean.
    pub albedo: Vec4,
    /// Scattering per cell, for a cell it covers fully.
    pub scatter: f32,
    /// Which way its light shines, if it's aimed.
    pub tag: Tag,
}

impl GridShape {
    /// Its outline with nothing in it.
    fn bare(kind: ShapeKind, points: [Vec2; 3], radius: f32) -> Self {
        Self {
            kind,
            points,
            radius,
            fade: 0.0,
            emission: Vec3::ZERO,
            absorption: Vec3::ZERO,
            open: 0.0,
            albedo: Vec4::ZERO,
            scatter: 0.0,
            tag: Tag::NONE,
        }
    }

    /// How much of the cell centred on `centre` (in cells) the shape covers,
    /// 0 to 1. What walls hide of one that fades isn't left out.
    pub fn cover(&self, centre: Vec2) -> f32 {
        match self.kind {
            ShapeKind::Capsule => {
                let [a, b, _] = self.points;
                let d = distance_to_segment(centre, a, b);
                if self.fade > 0.0 {
                    return faded(self.radius, self.fade, d);
                }
                (0.5 - (d - self.radius)).clamp(0.0, 1.0)
            }
            ShapeKind::Triangle => {
                let Some(edges) = edges(centre, self.points) else {
                    return 0.0;
                };
                // Cells well inside or outside need no counting.
                let depth = edges
                    .iter()
                    .map(|e| e.at * e.way / e.along.length().max(1e-12))
                    .fold(f32::INFINITY, f32::min);
                if depth >= SURE {
                    return 1.0;
                }
                if depth <= -SURE {
                    return 0.0;
                }
                let n = TRIANGLE_SAMPLES;
                let mut inside = 0;
                for j in 0..n {
                    for i in 0..n {
                        let offset = (Vec2::new(i as f32, j as f32) + 0.5) / n as f32 - 0.5;
                        inside += u32::from(edges.iter().all(|e| e.within(offset)));
                    }
                }
                inside as f32 / (n * n) as f32
            }
            ShapeKind::Parallelogram => {
                let [a, b, c] = self.points;
                let (u, v) = (b - a, c - b);
                let area = u.perp_dot(v).abs();
                let from = centre - (a + c) / 2.0;
                // How much of a cell's width is between each pair of sides.
                let between = |side: Vec2| {
                    let length = side.length().max(1e-12);
                    let (half, off) = (area / 2.0, side.perp_dot(from).abs());
                    ((half - off) / length + 0.5).clamp(0.0, 1.0)
                };
                between(u) * between(v)
            }
        }
    }

    /// The material it adds to a cell it covers `cover` of.
    pub fn filling(&self, cover: f32) -> LightMaterial {
        let full = LightMaterial {
            emission: self.emission,
            absorption: self.absorption,
        };
        // One that fades isn't dense, and adds up as anything thin does.
        if self.fade == 0.0 && is_lamp(&full) {
            return filling(&full, Vec3::splat(cover));
        }
        LightMaterial {
            emission: full.emission * cover,
            absorption: full.absorption * cover,
        }
    }

    /// The sum of its cover over every cell, unclipped, unless that's more
    /// than [`SUMMED_CELLS`].
    fn total_cover(&self) -> Option<f32> {
        let (min, max) = self.cells();
        let across = (max - min + 1).as_vec2();
        if across.x * across.y > SUMMED_CELLS {
            return None;
        }
        let mut sum = 0.0;
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                sum += self.cover(IVec2::new(x, y).as_vec2() + 0.5);
            }
        }
        Some(sum)
    }

    /// The smallest and largest cell it can cover, before clipping to a
    /// grid.
    pub fn cells(&self) -> (IVec2, IVec2) {
        let [a, b, c] = self.points;
        let (min, max) = if self.kind == ShapeKind::Parallelogram {
            // Its sides half a cell further out.
            let sides = Sides::of(self.points);
            let more = 1.0 / sides.squareness();
            let [a, b, c] = Sides {
                lengths: sides.lengths + more,
                ..sides
            }
            .corners();
            let d = a + c - b;
            (a.min(b).min(c).min(d), a.max(b).max(c).max(d))
        } else {
            let reach = self.radius + 0.5;
            (a.min(b).min(c) - reach, a.max(b).max(c) + reach)
        };
        (min.floor().as_ivec2(), max.floor().as_ivec2())
    }
}

fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    p.distance(nearest_on_segment(p, a, b))
}

fn nearest_on_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let (pa, ba) = (p - a, b - a);
    let along = ba.length_squared();
    let h = if along > 0.0 {
        (pa.dot(ba) / along).clamp(0.0, 1.0)
    } else {
        0.0
    };
    a + ba * h
}

/// A side of a triangle as seen from a point.
struct Edge {
    /// How far the point is to its left, times its length.
    at: f32,
    along: Vec2,
    /// 1 if the inside is what's to its left, or on it, −1 if it's the rest.
    way: f32,
}

impl Edge {
    /// Whether what's `offset` from the point is on the inside.
    fn within(&self, offset: Vec2) -> bool {
        (self.at + self.along.perp_dot(offset) >= 0.0) == (self.way > 0.0)
    }
}

/// A triangle's sides as seen from `p`, either way round, or none if it's
/// flat. Two that share one have the same line for it, whichever way each goes
/// along it, so what's right on it is in just one of them.
fn edges(p: Vec2, [a, b, c]: [Vec2; 3]) -> Option<[Edge; 3]> {
    let turn = (b - a).perp_dot(c - a);
    let edge = |(from, to): (Vec2, Vec2)| {
        let swap = (from.x, from.y) > (to.x, to.y);
        let (start, end) = if swap { (to, from) } else { (from, to) };
        let along = end - start;
        Edge {
            at: along.perp_dot(p - start),
            along,
            way: if (turn > 0.0) != swap { 1.0 } else { -1.0 },
        }
    };
    (turn != 0.0).then(|| [(a, b), (b, c), (c, a)].map(edge))
}

/// Whether `p` is inside the triangle or on its edge, either way round.
fn touches_triangle(p: Vec2, [a, b, c]: [Vec2; 3]) -> bool {
    let edge = |from: Vec2, to: Vec2| (to - from).perp_dot(p - from);
    let (e0, e1, e2) = (edge(a, b), edge(b, c), edge(c, a));
    (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0)
}

/// An image of materials: emission, absorption and openness per cell.
///
/// It can be any size, and row 0 is at the top. It's a grid's drawn inputs (the CPU reference for the GPU's), or the
/// texels of a [`Layer`]. Openness is 1 in open space, which sunlight comes in
/// through, and 0 indoors.
#[derive(Clone, Debug, PartialEq)]
pub struct Painting {
    size: UVec2,
    emission: Vec<Vec3>,
    absorption: Vec<Vec3>,
    open: Vec<f32>,
    tags: Vec<Tag>,
}

impl Painting {
    /// `size` cells, each filled with `background` and `open`.
    pub fn new(size: UVec2, background: LightMaterial, open: f32) -> Self {
        let cells = (size.x * size.y) as usize;
        Self {
            size,
            emission: vec![background.emission; cells],
            absorption: vec![background.absorption; cells],
            open: vec![open; cells],
            tags: vec![Tag::NONE; cells],
        }
    }

    /// Cells across (`x`) and down (`y`).
    pub fn size(&self) -> UVec2 {
        self.size
    }

    fn index(&self, cell: IVec2) -> Option<usize> {
        crate::scene::inside(cell, self.size)
            .then(|| (cell.y as u32 * self.size.x + cell.x as u32) as usize)
    }

    /// The material and openness at `cell`, or nothing outside.
    pub fn get(&self, cell: IVec2) -> (LightMaterial, f32) {
        self.index(cell).map_or((LightMaterial::EMPTY, 0.0), |i| {
            (
                LightMaterial {
                    emission: self.emission[i],
                    absorption: self.absorption[i],
                },
                self.open[i],
            )
        })
    }

    /// Sets the material and openness at `cell`. Outside is ignored.
    pub fn set(&mut self, cell: IVec2, material: LightMaterial, open: f32) {
        if let Some(i) = self.index(cell) {
            self.emission[i] = material.emission;
            self.absorption[i] = material.absorption;
            self.open[i] = open;
        }
    }

    /// Fills the cells from `min` (inclusive) to `max` (exclusive), clipped to the
    /// painting: see [`set`](Self::set).
    pub fn fill_rect(&mut self, min: IVec2, max: IVec2, material: LightMaterial, open: f32) {
        let size = self.size.as_ivec2();
        let min = min.clamp(IVec2::ZERO, size);
        let max = max.clamp(IVec2::ZERO, size);
        for y in min.y..max.y {
            for x in min.x..max.x {
                self.set(IVec2::new(x, y), material, open);
            }
        }
    }

    /// Fills the cells whose centres are within `radius` of `centre`. Cell
    /// `(x, y)`'s is at `(x + 0.5, y + 0.5)`.
    pub fn fill_circle(&mut self, centre: Vec2, radius: f32, material: LightMaterial, open: f32) {
        self.fill_where(material, open, |p| {
            p.distance_squared(centre) <= radius * radius
        });
    }

    /// Fills the cells whose centres pass `inside`.
    pub fn fill_where(
        &mut self,
        material: LightMaterial,
        open: f32,
        inside: impl Fn(Vec2) -> bool,
    ) {
        for y in 0..self.size.y as i32 {
            for x in 0..self.size.x as i32 {
                let cell = IVec2::new(x, y);
                if inside(cell.as_vec2() + 0.5) {
                    self.set(cell, material, open);
                }
            }
        }
    }

    /// Adds `material` and `open` to `cell`.
    fn add(&mut self, cell: IVec2, material: LightMaterial, open: f32) {
        if let Some(i) = self.index(cell) {
            self.emission[i] += material.emission;
            self.absorption[i] += material.absorption;
            self.open[i] += open;
        }
    }

    /// Adds shapes: those with crisp edges, then the lamps that fade
    /// ([`Shape::steady`]), less what's behind a wall. Walls, layers' too, have
    /// to be there by then to hide any.
    pub fn draw_shapes(&mut self, shapes: &[GridShape]) {
        let (fading, crisp): (Vec<_>, Vec<_>) = shapes.iter().partition(|s| s.fade > 0.0);
        for shape in crisp {
            self.fill(shape, |centre| shape.cover(centre));
        }
        let walls = (!fading.is_empty()).then(|| self.walls());
        let cover = |shape: &GridShape, centre: Vec2| {
            let cover = shape.cover(centre);
            match &walls {
                Some(walls) if shape.fade > 0.0 && cover > 0.0 => cover * walls.seen(shape, centre),
                _ => cover,
            }
        };
        for shape in fading {
            self.fill(shape, |centre| cover(shape, centre));
        }
        // The last to cover any of a cell has its light, whichever they are.
        for shape in shapes.iter().filter(|s| s.tag.is_aimed()) {
            for cell in self.cells_of(shape) {
                if cover(shape, cell.as_vec2() + 0.5) > 0.0
                    && let Some(i) = self.index(cell)
                {
                    self.tags[i] = shape.tag;
                }
            }
        }
    }

    /// Adds a shape, as [`draw_shapes`](Self::draw_shapes) does.
    pub fn draw_shape(&mut self, shape: &GridShape) {
        self.draw_shapes(std::slice::from_ref(shape));
    }

    /// Adds what fills `shape` to the cells it has some `cover` of.
    fn fill(&mut self, shape: &GridShape, cover: impl Fn(Vec2) -> f32) {
        for cell in self.cells_of(shape) {
            let cover = cover(cell.as_vec2() + 0.5);
            if cover > 0.0 {
                self.add(cell, shape.filling(cover), shape.open * cover);
            }
        }
    }

    /// The cells here that `shape` can cover.
    fn cells_of(&self, shape: &GridShape) -> impl Iterator<Item = IVec2> + use<> {
        let (min, max) = shape.cells();
        let min = min.max(IVec2::ZERO);
        let max = max.min(self.size.as_ivec2() - 1);
        (min.y..=max.y).flat_map(move |y| (min.x..=max.x).map(move |x| IVec2::new(x, y)))
    }

    /// How solid each cell is now.
    fn walls(&self) -> Walls {
        let solid = |&absorption: &Vec3| 1.0 - how_open(step_transmittance(absorption, 1.0));
        Walls {
            size: self.size,
            solid: self.absorption.iter().map(solid).collect(),
        }
    }

    /// Adds a layer: each cell gets the mean of the layer's texels over the
    /// cell's square (the parts of it inside the layer), its material times
    /// the cell size.
    pub fn draw_layer(&mut self, layer: &Layer, placement: &Placement) {
        let Some(footprint) = layer.footprint(placement) else {
            return;
        };
        for y in 0..self.size.y as i32 {
            for x in 0..self.size.x as i32 {
                let cell = IVec2::new(x, y);
                let (mean, open) = footprint.mean(cell, |texel| layer.texels.get(texel));
                let material = LightMaterial {
                    emission: mean.emission * placement.cell_size,
                    absorption: mean.absorption * placement.cell_size,
                };
                self.add(cell, material, open);
            }
        }
    }

    /// The scene the engine lights: each cell's material, and open space
    /// where its openness is over ½.
    ///
    /// # Panics
    ///
    /// If it isn't a size that a [`Scene`] can be ([`Scene::with_size`]).
    pub fn scene(&self) -> Scene {
        let mut scene = Scene::with_size(self.size);
        for y in 0..self.size.y as i32 {
            for x in 0..self.size.x as i32 {
                let cell = IVec2::new(x, y);
                let (material, open) = self.get(cell);
                scene.set(cell, material);
                scene.set_open(cell, open > 0.5);
                if let Some(i) = self.index(cell) {
                    scene.set_tag(cell, self.tags[i]);
                }
            }
        }
        scene
    }

    /// Emission per cell, row-major.
    pub fn emission(&self) -> &[Vec3] {
        &self.emission
    }

    /// Absorption per cell, row-major.
    pub fn absorption(&self) -> &[Vec3] {
        &self.absorption
    }

    /// Which way each cell's light shines, row-major.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// Openness per cell, row-major.
    pub fn openness(&self) -> &[f32] {
        &self.open
    }
}

/// An image stretched over a rectangle of the world, at any angle: texels of
/// material per world unit, and openness, row 0 at the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The image.
    pub texels: Painting,
    /// Puts the unit square round the origin, `y` up, where the image is in the
    /// world: see [`over_rect`] for one that's upright.
    pub over: Affine2,
}

impl Layer {
    /// Where a grid's cells fall on the layer's texels. `None` if it has no
    /// area.
    pub fn footprint(&self, placement: &Placement) -> Option<Footprint> {
        footprint(self.texels.size(), self.over, placement)
    }
}

/// Stretches a layer over the upright world rectangle from `min` to `max`.
pub fn over_rect(min: Vec2, max: Vec2) -> Affine2 {
    Affine2::from_scale_angle_translation(max - min, 0.0, (min + max) / 2.0)
}

/// Where a grid's cells fall on a layer of `size` texels that `over` puts in
/// the world (see [`Layer::over`]). `None` if it has no area.
pub fn footprint(size: UVec2, over: Affine2, placement: &Placement) -> Option<Footprint> {
    let into_layer = over.inverse();
    if !into_layer.is_finite() {
        return None;
    }
    let size = size.as_vec2();
    // Texels count from the top left, rows down.
    let corner = into_layer.transform_point2(placement.top_left);
    let origin = Vec2::new(corner.x + 0.5, 0.5 - corner.y) * size;
    let step = |cell: Vec2| {
        let step = into_layer.transform_vector2(cell * placement.cell_size);
        Vec2::new(step.x, -step.y) * size
    };
    let (mut right, mut down) = (step(Vec2::X), step(Vec2::NEG_Y));
    // Rounding in half a turn, say, isn't a lean: without one, cells' means are
    // quicker to work out.
    const NO_LEAN: f32 = 1e-6;
    if right.y.abs() <= NO_LEAN * right.x.abs() && down.x.abs() <= NO_LEAN * down.y.abs() {
        (right.y, down.x) = (0.0, 0.0);
    }
    Some(Footprint {
        origin,
        right,
        down,
    })
}

/// A grid cell's square in a layer's texels. Cell `(x, y)` has a corner at
/// `origin + x * right + y * down`, and its sides are `right` and `down`: a
/// parallelogram, if the layer is turned or squashed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// The grid's top left corner, in texels from the layer's.
    pub origin: Vec2,
    /// From one cell to the next across, in texels.
    pub right: Vec2,
    /// From one cell to the next down, in texels.
    pub down: Vec2,
}

impl Footprint {
    /// The mean of `texel` over `cell`'s square, each texel weighted by how
    /// much of the square it covers; texels outside the layer count as
    /// nothing.
    pub fn mean(
        &self,
        cell: IVec2,
        texel: impl Fn(IVec2) -> (LightMaterial, f32),
    ) -> (LightMaterial, f32) {
        let at = cell.as_vec2();
        let a = self.origin + at.x * self.right + at.y * self.down;
        let corners = [a, a + self.right, a + self.right + self.down, a + self.down];
        let (lo, hi) = corners
            .iter()
            .fold((a, a), |(lo, hi), &c| (lo.min(c), hi.max(c)));
        let upright = self.right.y == 0.0 && self.down.x == 0.0;
        let area = self.right.perp_dot(self.down);
        let first = lo.floor().as_ivec2();
        let last = (hi.ceil().as_ivec2() - 1).max(first);
        let mut sum = LightMaterial::EMPTY;
        let mut open = 0.0;
        for ty in first.y..=last.y {
            for tx in first.x..=last.x {
                let at = Vec2::new(tx as f32, ty as f32);
                let covered = if upright {
                    let sides = (hi.min(at + 1.0) - lo.max(at)).max(Vec2::ZERO);
                    sides.x * sides.y
                } else {
                    shared_area(corners.map(|c| c - at)) * area.signum()
                };
                let (m, o) = texel(IVec2::new(tx, ty));
                sum.emission += m.emission * covered;
                sum.absorption += m.absorption * covered;
                open += o * covered;
            }
        }
        sum.emission /= area.abs();
        sum.absorption /= area.abs();
        (sum, open / area.abs())
    }
}

/// The area that a parallelogram shares with the unit square from the origin,
/// negative if its `corners` go round the other way: by Green's theorem, the sum
/// over its sides of ∫ x dy, with `x` and `y` held to the square.
fn shared_area(corners: [Vec2; 4]) -> f32 {
    // ∫ of x held to 0 to 1.
    let ramp = |x: f32| {
        let held = x.clamp(0.0, 1.0);
        0.5 * held * held + (x - 1.0).max(0.0)
    };
    let side = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let dy = b.y - a.y;
        // Level sides have none.
        let slope = if dy.abs() < 1e-6 {
            0.0
        } else {
            (b.x - a.x) / dy
        };
        let (from, to) = (a.y.clamp(0.0, 1.0), b.y.clamp(0.0, 1.0));
        let (x0, x1) = (a.x + (from - a.y) * slope, a.x + (to - a.y) * slope);
        let mean = if (x1 - x0).abs() < 1e-2 {
            (0.5 * (x0 + x1)).clamp(0.0, 1.0)
        } else {
            (ramp(x1) - ramp(x0)) / (x1 - x0)
        };
        (to - from) * mean
    };
    (0..4).map(side).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paintings are filled as scenes are, and with openness.
    #[test]
    fn paintings_fill_as_scenes_do() {
        let size = UVec2::new(16, 8);
        let mut painting = Painting::new(size, LightMaterial::EMPTY, 0.0);
        let mut scene = Scene::with_size(size);
        let (wall, haze) = (LightMaterial::wall(), LightMaterial::medium(Vec3::X));
        let lamp = LightMaterial::lamp(Vec3::ONE);
        // Partly outside.
        let (min, max) = (IVec2::new(-3, 5), IVec2::new(4, 20));
        painting.fill_rect(min, max, wall, 1.0);
        scene.fill_rect(min, max, wall);
        painting.fill_circle(Vec2::new(8.0, 4.5), 2.5, lamp, 0.0);
        scene.fill_circle(Vec2::new(8.0, 4.5), 2.5, lamp);
        painting.fill_where(haze, 0.0, |p| p.x > 13.0);
        scene.fill_where(haze, |p| p.x > 13.0);
        assert_eq!(painting.emission(), scene.emission());
        assert_eq!(painting.absorption(), scene.absorption());
        assert_eq!(painting.openness().iter().sum::<f32>(), 4.0 * 3.0);
        assert_eq!(painting.get(IVec2::new(3, 7)), (wall, 1.0));
    }

    const ORIGIN: Placement = Placement {
        top_left: Vec2::ZERO,
        cell_size: 1.0,
    };

    fn painted(size: u32, shape: Shape, placement: &Placement) -> Painting {
        let mut p = Painting::new(UVec2::splat(size), LightMaterial::EMPTY, 0.0);
        p.draw_shape(&shape.in_grid(placement, &mut Lobes::default()));
        p
    }

    fn total(p: &Painting) -> f32 {
        p.emission().iter().map(|e| e.x).sum()
    }

    #[test]
    fn placement_flips_y() {
        let p = Placement::centred(Vec2::new(10.0, 20.0), UVec2::new(8, 4), 0.5);
        assert_eq!(p.top_left, Vec2::new(8.0, 21.0));
        assert_eq!(p.to_grid(Vec2::new(8.0, 21.0)), Vec2::ZERO);
        assert_eq!(p.to_grid(Vec2::new(12.0, 19.0)), Vec2::new(8.0, 4.0));
        assert_eq!(p.to_world(Vec2::new(8.0, 4.0)), Vec2::new(12.0, 19.0));
    }

    /// A glowing shape adds its area times its emission, wherever it falls
    /// against the cells and however thin it is.
    #[test]
    fn capsules_add_their_own_area() {
        let glow = LightMaterial::glow(Vec3::ONE);
        for (radius, length) in [(0.05, 0.0), (0.3, 0.0), (0.3, 7.0), (2.0, 0.0), (3.5, 9.0)] {
            let area = 2.0 * radius * length + std::f32::consts::PI * radius * radius;
            for offset in [0.0, 0.25, 0.5, 0.71] {
                let a = Vec2::new(16.0 + offset, -16.0 - offset / 3.0);
                let b = a + Vec2::new(length * 0.6, length * 0.8);
                let p = painted(32, Shape::capsule(a, b, radius, glow), &ORIGIN);
                let got = total(&p);
                assert!(
                    (got / area - 1.0).abs() < 0.03,
                    "radius {radius}, length {length}, offset {offset}: {got} against {area}"
                );
            }
        }
    }

    /// Moving a lamp a fraction of a cell changes its cells smoothly: no
    /// cell jumps by more than the step allows.
    #[test]
    fn a_moving_disc_changes_its_cells_smoothly() {
        let glow = LightMaterial::glow(Vec3::ONE);
        let at = |x: f32| painted(16, Shape::disc(Vec2::new(x, -8.0), 0.2, glow), &ORIGIN);
        let mut last = at(8.0);
        for step in 1..=20 {
            let next = at(8.0 + step as f32 * 0.05);
            for (a, b) in last.emission().iter().zip(next.emission()) {
                assert!(
                    (a.x - b.x).abs() < 0.02,
                    "a cell jumped from {} to {}",
                    a.x,
                    b.x
                );
            }
            last = next;
        }
    }

    /// A lamp looks as wide as it is whatever the cells and wherever it
    /// falls against them, down to a quarter of a cell: what it blocks of
    /// light coming down each column adds up to its width, to within a quarter
    /// for one a cell wide and much closer for bigger ones. And it shows its
    /// own radiance.
    #[test]
    fn lamps_look_as_wide_at_any_cell_size() {
        let radius = 2.0;
        let lamp = LightMaterial::lamp(Vec3::splat(3.0));
        for cell_size in [0.5, 1.0, 2.0, 4.0, 8.0] {
            for offset in [0.0, 0.3, 0.5, 0.8] {
                let placement = Placement {
                    top_left: Vec2::ZERO,
                    cell_size,
                };
                let at = Vec2::new(8.0 + offset, -8.0 - offset / 3.0) * cell_size;
                let p = painted(16, Shape::disc(at, radius, lamp), &placement);
                let mut width = 0.0;
                for x in 0..16 {
                    let cells = (0..16).map(|y| p.get(IVec2::new(x, y)).0);
                    let depth: f32 = cells.clone().map(|m| m.absorption.x).sum();
                    width += (1.0 - (-depth).exp()) * cell_size;
                    for m in cells.filter(|m| m.absorption.x > 0.0) {
                        let shows = m.emission.x / m.absorption.x;
                        assert!((shows - 3.0).abs() < 1e-3, "shows {shows}");
                    }
                }
                assert!(
                    (width / (2.0 * radius) - 1.0).abs() < 0.25,
                    "cell {cell_size}, offset {offset}: {width} wide"
                );
            }
        }
    }

    /// A steady lamp gives as much light as a crisp one, from tiny to big and
    /// long: looked at from any way, it's as wide, wherever it falls against
    /// the cells. Tiny ones hardly vary with that at all.
    #[test]
    fn steady_lamps_look_as_wide() {
        let lamp = LightMaterial::lamp(Vec3::splat(3.0));
        // Down each column and along each row: a disc is as wide both ways.
        let widths = |p: &Painting| {
            [false, true].map(|turn| {
                let depth = |i: i32| -> f32 {
                    let cell = |j| {
                        if turn {
                            IVec2::new(j, i)
                        } else {
                            IVec2::new(i, j)
                        }
                    };
                    (0..48).map(|j| p.get(cell(j)).0.absorption.x).sum()
                };
                (0..48).map(|i| 1.0 - (-depth(i)).exp()).sum::<f32>()
            })
        };
        for radius in [0.2, 0.5, 1.0, 2.0, 4.0, 12.0] {
            for offset in [0.0, 0.3, 0.5, 0.8] {
                let at = Vec2::new(24.0 + offset, -24.0 - offset / 3.0);
                let p = painted(48, Shape::disc(at, radius, lamp).steady(), &ORIGIN);
                // The tiniest is too small to be quite opaque.
                let depth = LightMaterial::LAMP_ABSORPTION * std::f32::consts::FRAC_PI_2 * radius;
                let expected = 2.0 * radius * (1.0 - (-depth).exp());
                for width in widths(&p) {
                    let off = width / expected - 1.0;
                    assert!(off.abs() < 0.01, "radius {radius}, offset {offset}: {off}");
                }
                for m in (0..48 * 48).map(|i| p.get(IVec2::new(i % 48, i / 48)).0) {
                    assert!((m.emission.x - 3.0 * m.absorption.x).abs() < 1e-4);
                }
            }
        }
        // A strip light, turned: on average as wide as it is.
        let (radius, length) = (1.5, 14.0);
        let mean = (0..32).map(|i| {
            let along = Vec2::from_angle(i as f32 * std::f32::consts::PI / 32.0) * length / 2.0;
            let at = Vec2::new(24.0, -24.0);
            let strip = Shape::capsule(at - along, at + along, radius, lamp).steady();
            widths(&painted(48, strip, &ORIGIN))[0] / 32.0
        });
        let mean: f32 = mean.sum();
        let expected = 2.0 * radius + length * std::f32::consts::FRAC_2_PI;
        assert!(
            (mean / expected - 1.0).abs() < 0.03,
            "{mean}, not {expected}"
        );
    }

    /// Materials are per world unit: a wall a unit thick blocks the same at
    /// any cell size, and `at_least` widens thin ones.
    #[test]
    fn materials_scale_with_the_cell_size() {
        let wall = LightMaterial::medium(Vec3::splat(0.5));
        let line = Shape::line(Vec2::new(0.0, -64.0), Vec2::new(64.0, -64.0), 4.0, wall);
        for cell_size in [1.0, 2.0, 4.0] {
            let placement = Placement {
                top_left: Vec2::ZERO,
                cell_size,
            };
            let p = painted(128, line, &placement);
            // Optical depth down a column across the wall: σ × its width.
            let column = (32.0 / cell_size) as u32;
            let depth: f32 = (0..128)
                .map(|y| p.get(IVec2::new(column as i32, y)).0.absorption.x)
                .sum();
            let want = wall.absorption.x * 4.0;
            assert!(
                (depth / want - 1.0).abs() < 0.05,
                "cell {cell_size}: depth {depth}, want {want}"
            );
        }
        let thin = Shape::line(
            Vec2::new(0.0, -8.5),
            Vec2::new(16.0, -8.5),
            0.1,
            LightMaterial::wall(),
        );
        let p = painted(16, thin.at_least(1.0), &ORIGIN);
        assert!(p.get(IVec2::new(8, 8)).0.absorption.x > 400.0);
    }

    /// A square cut into two triangles covers each cell once, even where
    /// the cut crosses cells.
    #[test]
    fn triangles_sharing_an_edge_cover_cells_once() {
        let fill = LightMaterial::glow(Vec3::ONE);
        let (a, b, c, d) = (
            Vec2::new(2.3, -2.6),
            Vec2::new(13.7, -2.6),
            Vec2::new(13.7, -11.2),
            Vec2::new(2.3, -11.2),
        );
        let mut p = Painting::new(UVec2::splat(16), LightMaterial::EMPTY, 0.0);
        p.draw_shape(&Shape::triangle([a, b, c], fill).in_grid(&ORIGIN, &mut Lobes::default()));
        p.draw_shape(&Shape::triangle([a, c, d], fill).in_grid(&ORIGIN, &mut Lobes::default()));
        for y in 4..10 {
            for x in 4..12 {
                let e = p.get(IVec2::new(x, y)).0.emission.x;
                assert!((e - 1.0).abs() < 1e-6, "cell ({x}, {y}): {e}");
            }
        }
        let area = (13.7 - 2.3) * (11.2 - 2.6);
        // Counting 4 × 4 points rounds each edge cell to a sixteenth.
        assert!((total(&p) / area - 1.0).abs() < 0.04);
    }

    /// Rectangles square to the grid cover just what's in them, thin ones
    /// too, so tiles side by side cover each cell once.
    #[test]
    fn rectangles_cover_what_they_do() {
        let glow = LightMaterial::glow(Vec3::ONE);
        let paint = |shapes: &[Shape]| {
            let mut p = Painting::new(UVec2::splat(16), LightMaterial::EMPTY, 0.0);
            let shapes: Vec<_> = shapes
                .iter()
                .map(|s| s.in_grid(&ORIGIN, &mut Lobes::default()))
                .collect();
            p.draw_shapes(&shapes);
            p
        };
        let at = |p: &Painting, x, y| p.get(IVec2::new(x, y)).0.emission.x;
        // From 2.25 to 6.75 across and 3 to 5.5 down.
        let p = paint(&[Shape::rect(
            Vec2::new(4.5, -4.25),
            Vec2::new(4.5, 2.5),
            glow,
        )]);
        for (cell, cover) in [
            ((1, 4), 0.0),
            ((2, 4), 0.75),
            ((4, 4), 1.0),
            ((6, 5), 0.375),
        ] {
            let e = at(&p, cell.0, cell.1);
            assert!((e - cover).abs() < 1e-5, "{cell:?}: {e}");
        }
        assert!((total(&p) - 4.5 * 2.5).abs() < 1e-4);

        // Tiles of 1.3 cells, nine of them.
        let tiles: Vec<_> = (0..9)
            .map(|i| {
                let place = Vec2::new((i % 3) as f32, -((i / 3) as f32));
                Shape::rect(Vec2::new(3.4, -3.7) + place * 1.3, Vec2::splat(1.3), glow)
            })
            .collect();
        let whole = Shape::rect(Vec2::new(4.7, -5.0), Vec2::splat(3.9), glow);
        let (tiles, whole) = (paint(&tiles), paint(&[whole]));
        for (a, b) in tiles.emission().iter().zip(whole.emission()) {
            assert!((a.x - b.x).abs() < 1e-4, "{a} in tiles, {b} whole");
        }
    }

    /// At any angle, of any width and wherever it falls, a rectangle adds up
    /// to its area, and one that's been squashed askew does too.
    #[test]
    fn rectangles_add_their_own_area() {
        let glow = LightMaterial::glow(Vec3::ONE);
        for size in [
            Vec2::new(6.0, 4.0),
            Vec2::new(8.0, 0.3),
            Vec2::new(0.2, 0.4),
        ] {
            for k in 0..40 {
                let turn = k as f32 * 0.37;
                let at = Vec2::new(8.0 + (k as f32 * 0.618).fract(), -8.3);
                let squash = Affine2::from_scale(Vec2::new(1.0, 1.0 - 0.01 * k as f32));
                let by = Affine2::from_translation(at) * squash * Affine2::from_angle(turn);
                let shape = Shape::rect(Vec2::ZERO, size, glow).transformed(by);
                let p = painted(17, shape, &ORIGIN);
                let area = size.x * size.y * (1.0 - 0.01 * k as f32);
                let off = total(&p) / area - 1.0;
                assert!(off.abs() < 0.03, "{size} turned {turn}: {off}");
            }
        }
    }

    /// A thin wall a cell wide at least is solid however it's turned, and one
    /// of no width at all is too.
    #[test]
    fn thin_rectangles_can_be_kept_solid() {
        for height in [0.1, 0.0] {
            for k in 0..16 {
                let turn = k as f32 * 0.2;
                let wall = Shape::rect(Vec2::ZERO, Vec2::new(30.0, height), LightMaterial::wall())
                    .at_least(1.0)
                    .transformed(Affine2::from_angle_translation(turn, Vec2::new(8.0, -8.0)));
                let p = painted(16, wall, &ORIGIN);
                // Across it, through the middle.
                let across = Vec2::from_angle(turn).perp();
                let depth: f32 = (-30..=30)
                    .map(|i| {
                        let cell = ORIGIN.to_grid(Vec2::new(8.0, -8.0) + across * i as f32 * 0.1);
                        p.get(cell.floor().as_ivec2()).0.absorption.x * 0.1
                    })
                    .sum();
                assert!(depth > 100.0, "{height} high, turned {turn}: {depth}");
            }
        }
    }

    /// Whether `p` is within what `points` go round: by how many of its sides
    /// are to one side of it.
    fn within_polygon(p: Vec2, points: &[Vec2]) -> bool {
        let sides = (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()]));
        let crossed = sides.filter(|(a, b)| {
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
        });
        crossed.count() % 2 == 1
    }

    /// A polygon's triangles cover all that's in it once and nothing else,
    /// dents, spikes and corners on straight sides and all, either way round.
    #[test]
    fn polygons_cover_what_they_go_round() {
        let hash = |k: usize| {
            (k as f32 * 78.233)
                .sin()
                .mul_add(43_758.547, 0.0)
                .fract()
                .abs()
        };
        let of = |points: &[(f32, f32)]| points.iter().map(|&p| p.into()).collect::<Vec<Vec2>>();
        let mut polygons = vec![
            of(&[(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]),
            // An L, with a corner on a straight side and the first one twice.
            of(&[
                (0.0, 0.0),
                (4.0, 0.0),
                (8.0, 0.0),
                (8.0, 3.0),
                (3.0, 3.0),
                (3.0, 8.0),
                (0.0, 8.0),
                (0.0, 0.0),
            ]),
            // A comb.
            of(&[
                (0.0, 0.0),
                (9.0, 0.0),
                (9.0, 7.0),
                (7.0, 7.0),
                (7.0, 1.0),
                (5.0, 1.0),
                (5.0, 7.0),
                (3.0, 7.0),
                (3.0, 1.0),
                (1.0, 1.0),
                (1.0, 7.0),
                (0.0, 7.0),
            ]),
            // A ring, cut through where it goes in and out again.
            of(&[
                (0.0, 0.0),
                (9.0, 0.0),
                (9.0, 9.0),
                (0.0, 9.0),
                (0.0, 0.0),
                (3.0, 3.0),
                (3.0, 6.0),
                (6.0, 6.0),
                (6.0, 3.0),
                (3.0, 3.0),
            ]),
        ];
        // Stars.
        polygons.extend((0..60).map(|k| {
            let n = 3 + k % 17;
            (0..n)
                .map(|i| {
                    let way = Vec2::from_angle(i as f32 / n as f32 * std::f32::consts::TAU);
                    5.0 + way * (0.5 + 4.5 * hash(k * 31 + i))
                })
                .collect()
        }));
        for (k, points) in polygons.iter().enumerate() {
            for reversed in [false, true] {
                let mut points = points.clone();
                if reversed {
                    points.reverse();
                }
                let cut = triangles(&points);
                // Off the corners' own lines, where either answer would do.
                for i in 0..10_000 {
                    let p = Vec2::new((i % 100) as f32, (i / 100) as f32) * 0.1 + 0.0531;
                    let p = p + Vec2::new(0.0, 0.0071);
                    let within = |t: &&[Vec2; 3]| {
                        edges(p, **t).is_some_and(|e| e.iter().all(|e| e.within(Vec2::ZERO)))
                    };
                    let covered = cut.iter().filter(within).count();
                    let wanted = usize::from(within_polygon(p, &points));
                    assert_eq!(covered, wanted, "polygon {k} at {p}: {points:?}");
                }
            }
        }
        // Not enough to go round anything.
        assert!(triangles(&[]).is_empty());
        assert!(triangles(&of(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)])).is_empty());
        // One that crosses itself comes to an end.
        triangles(&of(&[(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 4.0)]));
    }

    /// Where the cut goes right through the points that are counted, they're
    /// in one of the triangles and not both.
    #[test]
    fn a_square_cut_corner_to_corner_is_even() {
        let corners = [(2.0, -2.0), (10.0, -2.0), (10.0, -10.0), (2.0, -10.0)].map(Vec2::from);
        let glow = LightMaterial::glow(Vec3::ONE);
        let mut p = Painting::new(UVec2::splat(12), LightMaterial::EMPTY, 0.0);
        for shape in Shape::polygon(&corners, glow) {
            p.draw_shape(&shape.in_grid(&ORIGIN, &mut Lobes::default()));
        }
        assert!((total(&p) - 64.0).abs() < 1e-4, "{}", total(&p));
        assert!(p.emission().iter().all(|e| e.x == 0.0 || e.x == 1.0));
    }

    /// A lamp that's a rectangle is as solid right across.
    #[test]
    fn square_lamps_are_even() {
        let lamp = LightMaterial::lamp(Vec3::ONE);
        let shape = Shape::rect(Vec2::new(6.0, -6.0), Vec2::splat(8.0), lamp);
        let p = painted(12, shape, &ORIGIN);
        for cell in p.absorption() {
            assert!(cell.x == 0.0 || (cell.x - 8.0).abs() < 1e-3, "{cell}");
        }
    }

    /// What's off the grid is left out without working it out, and the rest is
    /// the same, lamps' beams and all.
    #[test]
    fn only_what_reaches_the_grid_is_on_it() {
        let lamp = LightMaterial::lamp(Vec3::ONE);
        let size = UVec2::splat(16);
        let beam = Aim {
            half_angle: 1.0,
            ..Aim::default()
        };
        let shapes = [
            Shape::disc(Vec2::ZERO, 0.4, lamp).aimed(Aim::default()),
            Shape::disc(Vec2::ZERO, 1.0, lamp).steady().aimed(beam),
            Shape::rect(Vec2::ZERO, Vec2::new(4.0, 0.2), LightMaterial::wall()),
            Shape::rect(Vec2::ZERO, Vec2::new(3.0, 2.0), lamp),
            Shape::triangle([Vec2::ZERO, Vec2::X, Vec2::Y], lamp),
        ];
        for shape in shapes {
            let (mut on, mut off) = (0, 0);
            for i in 0..400 {
                let at =
                    Vec2::new((i % 20) as f32, -((i / 20) as f32)) * 1.37 - Vec2::new(5.1, -5.3);
                let shape = shape.transformed(Affine2::from_angle_translation(i as f32, at));
                let (mut some, mut all) = (Lobes::default(), Lobes::default());
                let whole = shape.in_grid(&ORIGIN, &mut all);
                match shape.on_grid(&ORIGIN, size, &mut some) {
                    Some(fitted) => {
                        assert_eq!((fitted, some), (whole, all));
                        on += 1;
                    }
                    None => {
                        assert!(some.as_slice().is_empty());
                        assert_eq!(total(&painted(16, shape, &ORIGIN)), 0.0, "{shape:?}");
                        off += 1;
                    }
                }
            }
            assert!(on > 50 && off > 50, "{on} on it and {off} off it");
        }
    }

    /// Space as the background, a hull fill closing it.
    #[test]
    fn fills_close_open_space() {
        let mut p = Painting::new(UVec2::splat(16), LightMaterial::EMPTY, 1.0);
        let hull = [
            Vec2::new(4.0, -4.0),
            Vec2::new(12.0, -4.0),
            Vec2::new(4.0, -12.0),
        ];
        p.draw_shape(
            &Shape::triangle(hull, LightMaterial::EMPTY)
                .with_open(-1.0)
                .in_grid(&ORIGIN, &mut Lobes::default()),
        );
        let scene = p.scene();
        assert!(!scene.open(IVec2::new(5, 5)));
        assert!(scene.open(IVec2::new(12, 12)) && scene.open(IVec2::new(1, 1)));
    }

    /// A layer's texels averaged over each cell, area-weighted, at cells
    /// larger and smaller than its texels.
    #[test]
    fn layers_average_over_each_cell() {
        let mut texels = Painting::new(UVec2::new(4, 2), LightMaterial::EMPTY, 0.0);
        texels.set(IVec2::new(1, 0), LightMaterial::glow(Vec3::splat(8.0)), 1.0);
        // Texels 2 world units across, the layer's top left at (0, 4).
        let layer = Layer {
            texels,
            over: over_rect(Vec2::ZERO, Vec2::new(8.0, 4.0)),
        };
        // Cells of 4 units over the layer, the grid's top left at (0, 4):
        // cell (0, 0) covers texels (0..2, 0..2), a quarter of them lit.
        let big = Placement {
            top_left: Vec2::new(0.0, 4.0),
            cell_size: 4.0,
        };
        let mut p = Painting::new(UVec2::new(4, 4), LightMaterial::EMPTY, 0.0);
        p.draw_layer(&layer, &big);
        let (m, open) = p.get(IVec2::ZERO);
        assert!(
            (m.emission.x - 8.0 / 4.0 * 4.0).abs() < 1e-5,
            "{}",
            m.emission.x
        );
        assert!((open - 0.25).abs() < 1e-5, "{open}");
        assert_eq!(p.get(IVec2::new(1, 0)).0.emission.x, 0.0);
        // Cells of 1 unit, offset by half a unit: half of cell (1, 0)
        // falls on the lit texel (2..4 units).
        let small = Placement {
            top_left: Vec2::new(1.5, 4.0),
            cell_size: 1.0,
        };
        let mut p = Painting::new(UVec2::new(8, 8), LightMaterial::EMPTY, 0.0);
        p.draw_layer(&layer, &small);
        let values: Vec<f32> = (0..4)
            .map(|x| p.get(IVec2::new(x, 0)).0.emission.x)
            .collect();
        assert_eq!(values, [4.0, 8.0, 4.0, 0.0]);
    }

    /// Turned, squashed or mirrored, a layer has as much in it as ever, in the
    /// same place, with cells bigger than its texels and smaller. With no width
    /// it has nothing.
    #[test]
    fn layers_keep_what_they_hold_at_any_angle() {
        let mut texels = Painting::new(UVec2::splat(8), LightMaterial::EMPTY, 0.0);
        for (x, y, glow) in [(1, 1, 3.0), (2, 1, 5.0), (6, 3, 2.0)] {
            texels.set(
                IVec2::new(x, y),
                LightMaterial::glow(Vec3::splat(glow)),
                1.0,
            );
        }
        // How much there is, and its middle.
        let drawn = |over: Affine2, cell_size: f32| {
            let cells = (24.0 / cell_size) as u32;
            let place = Placement::centred(Vec2::new(0.3, -0.2), UVec2::splat(cells), cell_size);
            let mut p = Painting::new(UVec2::splat(cells), LightMaterial::EMPTY, 0.0);
            let texels = texels.clone();
            p.draw_layer(&Layer { texels, over }, &place);
            let (mut amount, mut middle) = (0.0, Vec2::ZERO);
            for y in 0..cells as i32 {
                for x in 0..cells as i32 {
                    let cell = IVec2::new(x, y);
                    // Emission is per cell crossed, over the cell's area.
                    let glow = p.get(cell).0.emission.x * cell_size;
                    assert!(glow > -1e-4, "{glow}");
                    amount += glow;
                    middle += glow * place.to_world(cell.as_vec2() + 0.5);
                }
            }
            (amount, middle / amount)
        };
        let scale = |x: f32, y: f32| Affine2::from_scale(Vec2::new(x, y));
        for cell_size in [0.25, 1.0, 2.0] {
            for degrees in [0.0f32, 0.01, 17.0, 45.0, 90.0, 180.0, 233.0] {
                let turn = Affine2::from_angle(degrees.to_radians());
                for over in [
                    turn * scale(8.0, 8.0),
                    turn * scale(-8.0, 12.0),
                    scale(1.0, 0.5) * turn * scale(8.0, 8.0),
                ] {
                    let (amount, middle) = drawn(over, cell_size);
                    let texel = over.matrix2.determinant().abs() / 64.0;
                    let wanted = 10.0 * texel;
                    assert!(
                        (amount - wanted).abs() < 2e-3 * wanted,
                        "{degrees}°, cells of {cell_size}: {amount}, not {wanted}"
                    );
                    // Its middle in texels is (1.5 × 3 + 2.5 × 5 + 6.5 × 2) / 10
                    // = 3 across and (1.5 × 8 + 3.5 × 2) / 10 = 1.9 down. Cells
                    // only say to within where in them it is.
                    let wanted = over.transform_point2(Vec2::new(3.0 / 8.0 - 0.5, 0.5 - 1.9 / 8.0));
                    let near = 0.02 + 0.5 * cell_size;
                    assert!(
                        middle.distance(wanted) < near,
                        "{degrees}°, cells of {cell_size}: at {middle}, not {wanted}"
                    );
                }
            }
        }
        let flat = Layer {
            texels: texels.clone(),
            over: scale(8.0, 0.0),
        };
        assert_eq!(flat.footprint(&ORIGIN), None);
    }

    /// A wall a texel thick stays as solid however it's turned: light straight
    /// across it meets as much of it as when it's upright.
    #[test]
    fn turned_walls_stay_solid() {
        let mut texels = Painting::new(UVec2::splat(32), LightMaterial::EMPTY, 0.0);
        for x in 0..32 {
            texels.set(IVec2::new(x, 16), LightMaterial::wall(), 0.0);
        }
        let place = Placement::centred(Vec2::ZERO, UVec2::splat(48), 1.0);
        for degrees in 0..90 {
            let layer = Layer {
                texels: texels.clone(),
                over: Affine2::from_angle((degrees as f32).to_radians())
                    * Affine2::from_scale(Vec2::splat(32.0)),
            };
            let mut p = Painting::new(UVec2::splat(48), LightMaterial::EMPTY, 0.0);
            p.draw_layer(&layer, &place);
            let across = layer.over.matrix2.y_axis.normalize();
            for along in [-10.0, -3.3, 0.0, 7.7] {
                let middle = layer.over.transform_point2(Vec2::new(along / 32.0, 0.0));
                let steps = 400;
                let met: f32 = (0..steps)
                    .map(|i| {
                        let away = (i as f32 / steps as f32 - 0.5) * 8.0;
                        let cell = place.to_grid(middle + across * away).floor().as_ivec2();
                        p.get(cell).0.absorption.x * 8.0 / steps as f32
                    })
                    .sum();
                let wall = LightMaterial::wall().absorption.x;
                assert!(met > 0.6 * wall, "{degrees}° at {along}: {met} of {wall}");
            }
        }
    }
}
