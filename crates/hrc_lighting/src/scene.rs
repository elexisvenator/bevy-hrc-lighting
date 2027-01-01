//! Layer 0: the scene every layer lights.
//!
//! # Conventions
//!
//! These hold across the crate: CPU references, GPU engine and plugin.
//!
//! - **Grid.** `width` × `height` cells (`size: UVec2`), square or not, each
//!   side a power of two or a multiple of 64 (see [`valid_side`]). Cell `(x, y)`
//!   covers `[x, x+1) × [y, y+1)` and its centre is `(x + 0.5, y + 0.5)`.
//!   Grids are stored row-major: cell `(x, y)` is at index `y * width + x`.
//! - **Length.** One cell is one unit of length.
//! - **Axes and angles.** `+x` is increasing column, `+y` increasing row. An
//!   angle θ is measured from `+x` towards `+y`. PNG dumps put row 0 at the
//!   top, so on screen `+y` points down and angles turn clockwise. (Bevy's
//!   world has `+y` up; the plugin flips rows.)
//! - **Emission.** Radiance added per unit length travelled through a cell,
//!   RGB, linear.
//! - **Absorption.** An extinction coefficient σ per unit length, RGB, so a
//!   tinted glass can absorb one channel more than another. Transmittance
//!   through a length `l` is `exp(−σl)`: straight across a cell, `exp(−σ)`.
//! - **Within a cell** emission and absorption are uniform and integrated
//!   exactly (see [`Interval::through_cell`](crate::Interval::through_cell)).
//!   A segment of length `l` adds radiance `e(1 − exp(−σl))/σ` (`e·l` when
//!   σ = 0). The ratio `e/σ` is the paper's *source function*: the radiance
//!   of a thick enough block of the material.
//! - **Fluence** at a point is radiance integrated over every direction, with
//!   no cosine term: `∫ L(θ) dθ` over `2π`. Radiance `L` arriving equally from
//!   every direction gives fluence `2πL`.
//!
//! # Ranges
//!
//! Chosen so every value fits 16-bit floats (max 65504) for phase 4:
//!
//! - **Brightness.** Radiance 1 is a well-lit surface before exposure and
//!   tonemapping. Lamps are about 1 to 20, the sun up to about 1000.
//! - **Walls** use σ = [`LightMaterial::WALL_ABSORPTION`] (1000): nothing gets
//!   through one cell.
//! - **Lamps** are dense emitting blocks ([`LightMaterial::lamp`]) with σ =
//!   [`LightMaterial::LAMP_ABSORPTION`] (8), so they look the same brightness
//!   whatever their size, and their emission (`8 ×` their radiance) stays
//!   small.
//! - **Glass and smoke** are set by how much light gets through one cell.

use glam::{IVec2, UVec2, Vec2, Vec3};

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;

use crate::{Lobe, Rgb, Tag};

/// What a cell, or something drawn into cells, is made of.
///
/// Its values are per unit of length: a cell in a [`Scene`], and a world unit in a
/// [`Shape`](crate::shapes::Shape).
///
/// ```
/// # use glam::Vec3;
/// # use hrc_lighting::LightMaterial;
/// let wall = LightMaterial::wall();
/// let lamp = LightMaterial::lamp(Vec3::new(20.0, 15.0, 10.0));
/// // A bulb a tenth of a unit across, in a game measured in metres.
/// let bulb = LightMaterial::small_lamp(Vec3::splat(40.0), 0.1);
/// // A pane two units thick that lets through most of the blue.
/// let window = LightMaterial::glass(Vec3::new(0.5, 0.7, 0.9), 2.0);
/// // Smoke that lets 98% of the light through for each unit it crosses.
/// let smoke = LightMaterial::medium(Vec3::splat(0.98));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub struct LightMaterial {
    /// Radiance added per unit length, RGB.
    pub emission: Vec3,
    /// Extinction coefficient σ per unit length, RGB.
    pub absorption: Vec3,
}

impl LightMaterial {
    /// Empty space: no emission, no absorption.
    pub const EMPTY: Self = Self {
        emission: Vec3::ZERO,
        absorption: Vec3::ZERO,
    };
    /// Absorption of a wall. `exp(−1000)` is zero in any float format.
    pub const WALL_ABSORPTION: f32 = 1000.0;
    /// Absorption of a lamp: about 0.03% of light gets through one cell.
    pub const LAMP_ABSORPTION: f32 = 8.0;

    /// A wall: blocks all light, emits none.
    pub const fn wall() -> Self {
        Self {
            emission: Vec3::ZERO,
            absorption: Vec3::splat(Self::WALL_ABSORPTION),
        }
    }

    /// A lamp that shines with `radiance`: a dense block whose source
    /// function is `radiance`. In a [`Shape`](crate::shapes::Shape) much narrower
    /// than a world unit some light gets through it, so it's dimmer: half as bright
    /// at a tenth of a unit. Make those with [`small_lamp`](Self::small_lamp).
    pub fn lamp(radiance: impl Rgb) -> Self {
        Self {
            emission: radiance.rgb() * Self::LAMP_ABSORPTION,
            absorption: Vec3::splat(Self::LAMP_ABSORPTION),
        }
    }

    /// A lamp that shines with `radiance` however small it is, `width` across: for
    /// games measured in metres, where a bulb is a tenth of a unit. It's as dense
    /// for its width as a [`lamp`](Self::lamp) a unit across, and the same as one
    /// from there up.
    pub fn small_lamp(radiance: impl Rgb, width: f32) -> Self {
        let mut lamp = Self::lamp(radiance);
        let denser = width.clamp(1e-3, 1.0).recip();
        lamp.emission *= denser;
        lamp.absorption *= denser;
        lamp
    }

    /// Glass, smoke or anything that lets `transmittance` of the light through
    /// for each unit of length it crosses (per channel, so it can tint). Emits
    /// nothing. The unit is a cell in a [`Scene`], and a world unit in a
    /// [`Shape`](crate::shapes::Shape), where a pane 4 thick lets
    /// `transmittance` to the power of 4 through: see [`glass`](Self::glass).
    pub fn medium(transmittance: impl Rgb) -> Self {
        Self {
            emission: Vec3::ZERO,
            absorption: -transmittance.rgb().max(Vec3::splat(f32::MIN_POSITIVE)).ln(),
        }
    }

    /// Glass that lets `transmittance` of the light through a pane `thickness`
    /// across, so windows look the same however thick they are: light that
    /// crosses at a slant goes through more, and loses more. Draw the pane that
    /// thick: [`Shape::at_least`](crate::shapes::Shape::at_least) can make it
    /// thicker, and so darker.
    pub fn glass(transmittance: impl Rgb, thickness: f32) -> Self {
        let mut glass = Self::medium(transmittance);
        glass.absorption /= thickness.max(1e-6);
        glass
    }

    /// A glow that adds `emission` per unit length and blocks nothing (hot
    /// gas, the blueprint's glowing linework).
    pub fn glow(emission: impl Rgb) -> Self {
        Self {
            emission: emission.rgb(),
            absorption: Vec3::ZERO,
        }
    }
}

/// Whether `side` can be a side of a grid: a power of two of at least 4, or
/// any multiple of [`SIDE_STEP`].
///
/// HRC halves the grid level by level, so a
/// side that isn't a power of two has a last probe column that falls short
/// of the edge at the levels that don't divide it; the GPU's passes cover
/// the grid in tiles that the step keeps whole.
pub fn valid_side(side: u32) -> bool {
    (side.is_power_of_two() && side >= 4) || (side > 0 && side.is_multiple_of(SIDE_STEP))
}

/// Sides that aren't powers of two are multiples of this.
pub const SIDE_STEP: u32 = 64;

/// The smallest [`valid_side`] of at least `cells`.
pub fn side_at_least(cells: u32) -> u32 {
    let cells = cells.max(4);
    cells
        .next_power_of_two()
        .min(cells.next_multiple_of(SIDE_STEP))
}

/// Anything light travels through: a [`Scene`], or a rotated view of one.
pub trait Medium {
    /// Cells across (`x`) and down (`y`).
    fn size(&self) -> UVec2;

    /// The material at `cell`, or empty space outside the grid.
    fn get(&self, cell: IVec2) -> LightMaterial;

    /// Whether `cell` is open space (see [`Scene::set_open`]). False outside
    /// the grid, where the edge ring stands in for everything.
    fn open(&self, _cell: IVec2) -> bool {
        false
    }

    /// Which way the light `cell` emits shines (see [`Scene::set_tag`]).
    fn tag(&self, _cell: IVec2) -> Tag {
        Tag::NONE
    }

    /// The lobes tags refer to.
    fn lobes(&self) -> &[Lobe] {
        &[]
    }

    /// Whether `cell` is inside the grid.
    fn contains(&self, cell: IVec2) -> bool {
        inside(cell, self.size())
    }
}

/// Whether `cell` is inside a grid of `size` cells.
pub fn inside(cell: IVec2, size: UVec2) -> bool {
    cell.cmpge(IVec2::ZERO).all() && cell.cmplt(size.as_ivec2()).all()
}

impl Medium for Scene {
    fn size(&self) -> UVec2 {
        Scene::size(self)
    }

    fn get(&self, cell: IVec2) -> LightMaterial {
        Scene::get(self, cell)
    }

    fn open(&self, cell: IVec2) -> bool {
        Scene::open(self, cell)
    }

    fn tag(&self, cell: IVec2) -> Tag {
        Scene::tag(self, cell)
    }

    fn lobes(&self) -> &[Lobe] {
        &self.lobes
    }
}

/// The scene: emission and absorption per cell, on a grid whose sides are
/// powers of two or multiples of [`SIDE_STEP`] (see [`valid_side`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    size: UVec2,
    emission: Vec<Vec3>,
    absorption: Vec<Vec3>,
    open: Vec<bool>,
    tags: Vec<Tag>,
    lobes: Vec<Lobe>,
}

impl Scene {
    /// An empty square scene of `size` × `size` cells.
    ///
    /// # Panics
    ///
    /// If `size` is not a power of two of at least 4.
    pub fn new(size: u32) -> Self {
        Self::with_size(UVec2::splat(size))
    }

    /// An empty scene `size.x` cells across and `size.y` down.
    ///
    /// # Panics
    ///
    /// If either side is neither a power of two of at least 4 nor a
    /// multiple of [`SIDE_STEP`].
    pub fn with_size(size: UVec2) -> Self {
        assert!(
            valid_side(size.x) && valid_side(size.y),
            "scene sides must be powers of two of at least 4 or multiples of {SIDE_STEP}, not {size}"
        );
        let cells = (size.x * size.y) as usize;
        Self {
            size,
            emission: vec![Vec3::ZERO; cells],
            absorption: vec![Vec3::ZERO; cells],
            open: vec![false; cells],
            tags: vec![Tag::NONE; cells],
            lobes: Vec::new(),
        }
    }

    /// Cells across (`x`) and down (`y`).
    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// Whether `cell` is inside the grid.
    pub fn contains(&self, cell: IVec2) -> bool {
        inside(cell, self.size)
    }

    fn index(&self, cell: IVec2) -> usize {
        debug_assert!(self.contains(cell), "{cell} is outside the grid");
        (cell.y as u32 * self.size.x + cell.x as u32) as usize
    }

    /// The material at `cell`, or empty space outside the grid.
    pub fn get(&self, cell: IVec2) -> LightMaterial {
        if !self.contains(cell) {
            return LightMaterial::EMPTY;
        }
        let i = self.index(cell);
        LightMaterial {
            emission: self.emission[i],
            absorption: self.absorption[i],
        }
    }

    /// Sets the material at `cell`. Cells outside the grid are ignored.
    pub fn set(&mut self, cell: IVec2, material: LightMaterial) {
        if self.contains(cell) {
            let i = self.index(cell);
            self.emission[i] = material.emission;
            self.absorption[i] = material.absorption;
        }
    }

    /// Whether `cell` is open space: outside every hull, with nothing beyond
    /// it but sky. With a light range (`GridSettings::range`), a ray that
    /// reaches the end of the range in open space takes the edge ring's
    /// light from there on, so a planet's glow still comes in through
    /// windows anywhere in the grid. False outside the grid.
    pub fn open(&self, cell: IVec2) -> bool {
        self.contains(cell) && self.open[self.index(cell)]
    }

    /// Marks `cell` as open space or not. Cells outside the grid are ignored.
    pub fn set_open(&mut self, cell: IVec2, open: bool) {
        if self.contains(cell) {
            let i = self.index(cell);
            self.open[i] = open;
        }
    }

    /// Which way the light `cell` emits shines: all round, if it isn't
    /// aimed.
    pub fn tag(&self, cell: IVec2) -> Tag {
        if self.contains(cell) {
            self.tags[self.index(cell)]
        } else {
            Tag::NONE
        }
    }

    /// Has the light `cell` emits shine as `tag` says, with one of the
    /// [`set_lobes`](Self::set_lobes). Cells outside the grid are ignored.
    /// The GPU engine needs `GridSettings::aimed` for it.
    pub fn set_tag(&mut self, cell: IVec2, tag: Tag) {
        if self.contains(cell) {
            let i = self.index(cell);
            self.tags[i] = tag;
        }
    }

    /// Sets the lobes tags refer to.
    pub fn set_lobes(&mut self, lobes: Vec<Lobe>) {
        self.lobes = lobes;
    }

    /// The lobes tags refer to.
    pub fn lobes(&self) -> &[Lobe] {
        &self.lobes
    }

    /// The tag per cell, row-major.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// The scene turned a quarter turn, so angles grow by 90°: the cell at
    /// `(x, y)` moves to `(height − 1 − y, x)`, and a `width` × `height`
    /// scene becomes `height` × `width`.
    #[must_use]
    pub fn rotated_quarter(&self) -> Self {
        let mut out = Self::with_size(UVec2::new(self.size.y, self.size.x));
        let last = self.size.y as i32 - 1;
        for y in 0..self.size.y as i32 {
            for x in 0..self.size.x as i32 {
                let (from, to) = (IVec2::new(x, y), IVec2::new(last - y, x));
                out.set(to, self.get(from));
                out.set_open(to, self.open(from));
                out.set_tag(to, self.tag(from).turned(1));
            }
        }
        out.set_lobes(self.lobes.clone());
        out
    }

    /// Fills the cells from `min` (inclusive) to `max` (exclusive), clipped
    /// to the grid.
    pub fn fill_rect(&mut self, min: IVec2, max: IVec2, material: LightMaterial) {
        let size = self.size.as_ivec2();
        let min = min.clamp(IVec2::ZERO, size);
        let max = max.clamp(IVec2::ZERO, size);
        for y in min.y..max.y {
            for x in min.x..max.x {
                self.set(IVec2::new(x, y), material);
            }
        }
    }

    /// Fills the cells whose centres are within `radius` of `centre`.
    pub fn fill_circle(&mut self, centre: Vec2, radius: f32, material: LightMaterial) {
        self.fill_where(material, |p| p.distance_squared(centre) <= radius * radius);
    }

    /// Fills the cells whose centres pass `inside`.
    pub fn fill_where(&mut self, material: LightMaterial, inside: impl Fn(Vec2) -> bool) {
        for y in 0..self.size.y as i32 {
            for x in 0..self.size.x as i32 {
                let cell = IVec2::new(x, y);
                if inside(cell.as_vec2() + 0.5) {
                    self.set(cell, material);
                }
            }
        }
    }

    /// Emission per cell, row-major.
    pub fn emission(&self) -> &[Vec3] {
        &self.emission
    }

    /// Absorption per cell, row-major.
    pub fn absorption(&self) -> &[Vec3] {
        &self.absorption
    }

    /// Open space per cell, row-major. On the GPU it's the absorption
    /// texture's alpha: 1 where open.
    pub fn open_mask(&self) -> &[bool] {
        &self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small lamp is as solid as one a unit across, and as bright.
    #[test]
    fn small_lamps_are_as_bright() {
        let light = Vec3::new(4.0, 2.0, 0.5);
        let across = |lamp: LightMaterial, width: f32| {
            let solid = 1.0 - (-lamp.absorption * width).exp();
            solid * lamp.emission / lamp.absorption
        };
        let unit = across(LightMaterial::lamp(light), 1.0);
        for width in [0.002, 0.1, 0.4] {
            let small = across(LightMaterial::small_lamp(light, width), width);
            assert!(small.abs_diff_eq(unit, 1e-3), "{small} at {width}");
        }
        // The plain one isn't.
        assert!(across(LightMaterial::lamp(light), 0.1).x < 0.6 * unit.x);
        for width in [1.0, 24.0] {
            let wide = LightMaterial::small_lamp(light, width);
            assert_eq!(wide, LightMaterial::lamp(light));
        }
        let none = LightMaterial::small_lamp(light, 0.0);
        assert!(none.emission.is_finite() && none.absorption.is_finite());
    }

    /// A pane of glass lets the same light through, however thick it is.
    #[test]
    fn glass_goes_by_its_thickness() {
        let tint = Vec3::new(0.9, 0.5, 1.0);
        for thickness in [0.05, 1.0, 12.0] {
            let glass = LightMaterial::glass(tint, thickness);
            let through = (-glass.absorption * thickness).exp();
            assert!(through.abs_diff_eq(tint, 1e-6), "{through}");
            assert_eq!(glass.emission, Vec3::ZERO);
        }
        assert_eq!(LightMaterial::glass(tint, 1.0), LightMaterial::medium(tint));
        let none = LightMaterial::glass(Vec3::ZERO, 0.0).absorption;
        assert!(none.is_finite(), "{none}");
    }

    #[test]
    #[should_panic(expected = "powers of two")]
    fn size_must_be_a_power_of_two_or_a_multiple_of_the_step() {
        Scene::new(48);
    }

    #[test]
    fn sides_can_be_multiples_of_the_step() {
        assert!(valid_side(SIDE_STEP * 15) && valid_side(4) && valid_side(2048));
        assert!(!valid_side(0) && !valid_side(2) && !valid_side(96));
        let size = UVec2::new(960, 576);
        assert_eq!(Scene::with_size(size).size(), size);
    }

    #[test]
    fn sides_round_up_to_the_nearest_valid_one() {
        let sides: Vec<_> = [0, 5, 33, 64, 65, 129, 700, 1025]
            .map(side_at_least)
            .to_vec();
        assert_eq!(sides, [4, 8, 64, 64, 128, 192, 704, 1088]);
        assert!((1..3000).all(|n| {
            let side = side_at_least(n);
            valid_side(side) && side >= n && (n.max(4)..side).all(|s| !valid_side(s))
        }));
    }

    #[test]
    fn outside_the_grid_is_empty_space() {
        let mut scene = Scene::new(4);
        scene.set(IVec2::new(-1, 0), LightMaterial::wall());
        scene.set(IVec2::new(0, 4), LightMaterial::wall());
        assert_eq!(scene.get(IVec2::new(-1, 0)), LightMaterial::EMPTY);
        assert!(scene.absorption().iter().all(|&a| a == Vec3::ZERO));
    }

    #[test]
    fn rects_are_clipped_and_exclusive() {
        let mut scene = Scene::new(4);
        scene.fill_rect(IVec2::new(-2, 1), IVec2::new(2, 2), LightMaterial::wall());
        let walls = scene.absorption().iter().filter(|a| a.x > 0.0).count();
        assert_eq!(walls, 2);
        assert_eq!(scene.get(IVec2::new(1, 1)), LightMaterial::wall());
        assert_eq!(scene.get(IVec2::new(2, 1)), LightMaterial::EMPTY);
    }

    #[test]
    fn medium_transmits_what_it_says() {
        let glass = LightMaterial::medium(Vec3::new(0.5, 0.8, 1.0));
        let through = (-glass.absorption).exp();
        assert!((through - Vec3::new(0.5, 0.8, 1.0)).abs().max_element() < 1e-6);
    }
}
