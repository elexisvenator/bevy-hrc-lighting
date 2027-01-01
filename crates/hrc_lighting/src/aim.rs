//! Lamps in the cascade that shine one way: torches, spotlights, screens.
//!
//! What a cell emits, it emits all round, and a ray is made of short pieces
//! in a few directions, so when a ray picks light up there's no telling well
//! which way it will go. But rays are joined into longer ones, and by the
//! time a cone gathers a ray's light, its direction is known to about a cell
//! at any distance. So aimed light rides along rays with a [`Tag`] that says
//! what sort of light it is, its [`Lobe`], and which way it shines, and is
//! only weighed by that where it's gathered.
//!
//! A ray has room for one tag. Where two aimed lights meet in it, one that
//! no ray made from it could show is dropped. Of two alike that shine nearly
//! the same way, it keeps the way between them, and otherwise the brighter
//! one's ([`Aimed::and`]). They have to be close together, or one behind the
//! other, to meet.
//!
//! Lamps cost nothing each, as any in the cascade, but every ray is twice the
//! size. Small ones shimmer as they move or turn, as other small lamps do,
//! unless they're steady ([`Shape::steady`](crate::shapes::Shape::steady)).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::ops::Mul;

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;
use glam::Vec3;

/// How a sort of light spreads: as bright as an ordinary lamp ahead of it,
/// fading to nothing at the sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lobe {
    /// How far to each side it shines, in radians, up to π for all round.
    pub half_angle: f32,
    /// How much of that it fades over: 0 for a hard edge, 1 for all of it.
    pub softness: f32,
}

/// The least angle a lobe fades over.
const LEAST_FADE: f32 = 1e-3;

impl Lobe {
    /// The most lobes there can be in a grid.
    pub const MOST: usize = 256;

    /// As a lamp that isn't aimed: what lobes that aren't set are.
    pub const ROUND: Self = Self {
        half_angle: f32::INFINITY,
        softness: 0.0,
    };

    /// How far off its middle it starts to fade, and is gone.
    pub(crate) fn fades(&self) -> [f32; 2] {
        if self.half_angle > PI {
            return [PI, PI + LEAST_FADE];
        }
        let gone = self.half_angle.max(LEAST_FADE);
        let full = gone * (1.0 - self.softness.clamp(0.0, 1.0));
        [full.min(gone - LEAST_FADE), gone]
    }

    /// How bright it is `off` radians from its middle, 0 to 1.
    pub fn at(&self, off: f32) -> f32 {
        let [full, gone] = self.fades();
        let off = (off + PI).rem_euclid(TAU) - PI;
        ((gone - off.abs()) / (gone - full)).clamp(0.0, 1.0)
    }

    /// [`at`](Self::at) on average from `low` to `high`, less than a turn
    /// apart: `aim.wesl` has the same.
    pub fn over(&self, low: f32, high: f32) -> f32 {
        let [full, gone] = self.fades();
        let middle = (low + high) / 2.0;
        let middle = middle - TAU * (middle / TAU + 0.5).floor();
        let half = (high - low) / 2.0;
        if middle.abs() + half <= full {
            return 1.0;
        }
        // Its area from its middle to `x`, no further than π.
        let area = |x: f32| {
            let fade = gone - full;
            let left = (gone - x).clamp(0.0, fade);
            x.min(full) + (fade * fade - left * left) / (2.0 * fade)
        };
        // Past π it comes back round.
        let upto = |x: f32| {
            let size = x.abs();
            let area = if size > PI {
                2.0 * area(PI) - area(TAU - size)
            } else {
                area(size)
            };
            if x < 0.0 { -area } else { area }
        };
        ((upto(middle + half) - upto(middle - half)) / (2.0 * half)).clamp(0.0, 1.0)
    }
}

/// How a [`Shape`](crate::shapes::Shape) shines one way: as bright as an
/// ordinary lamp straight ahead, fading to nothing at the sides. By default a
/// torch, along `+x`.
///
/// Wide and soft it's a screen, bright from in front and dark from the side:
/// 1.5 to each side, all of it fading.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub struct Aim {
    /// The way it shines, in radians anticlockwise from `+x` (up is `+y`).
    pub angle: f32,
    /// How far to each side of that it shines, in radians, up to π for all
    /// round.
    pub half_angle: f32,
    /// How much of that it fades over: 0 for a hard edge, 1 for all of it.
    pub softness: f32,
}

impl Default for Aim {
    fn default() -> Self {
        Self {
            angle: 0.0,
            half_angle: 0.4,
            softness: 0.6,
        }
    }
}

impl Aim {
    /// How it spreads, whichever way it shines.
    pub fn lobe(&self) -> Lobe {
        Lobe {
            half_angle: self.half_angle,
            softness: self.softness,
        }
    }
}

/// The lobes of what shines one way in a grid, for [`Tag`]s to refer to.
/// Those that spread alike share one.
#[derive(Clone, Debug, Default)]
pub struct Lobes {
    lobes: Vec<Lobe>,
    /// Where each is, by how it fades.
    places: HashMap<[u32; 2], u8>,
}

impl PartialEq for Lobes {
    fn eq(&self, other: &Self) -> bool {
        self.lobes == other.lobes
    }
}

impl Lobes {
    /// Which one `lobe` is, added if it's new. Once there are
    /// [`Lobe::MOST`], it's the one most like it.
    pub fn place(&mut self, lobe: Lobe) -> u8 {
        let fades = lobe.fades();
        let key = fades.map(f32::to_bits);
        if let Some(&place) = self.places.get(&key) {
            return place;
        }
        let place = if self.lobes.len() < Lobe::MOST {
            self.lobes.push(lobe);
            self.lobes.len() - 1
        } else {
            let unlike = |other: &Lobe| {
                let [full, gone] = other.fades();
                (full - fades[0]).abs() + (gone - fades[1]).abs()
            };
            let by_likeness =
                |a: &usize, b: &usize| unlike(&self.lobes[*a]).total_cmp(&unlike(&self.lobes[*b]));
            (0..self.lobes.len()).min_by(by_likeness).unwrap_or(0)
        };
        // At most `Lobe::MOST` of them.
        let place = place as u8;
        self.places.insert(key, place);
        place
    }

    /// The lobes, in the order that [`Tag::lobe`] counts them.
    pub fn as_slice(&self) -> &[Lobe] {
        &self.lobes
    }
}

/// An [`Aim`] in the grid's frame, as cells and rays keep it: a lobe and one
/// of 4096 ways, from `+x` towards the grid's `+y`. 0 for light that isn't
/// aimed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tag(u32);

/// Ways a tag can point.
const WAYS: u32 = 4096;
/// Set in every tag but [`Tag::NONE`].
const AIMED: u32 = 1 << 20;
/// Alike lights up to this many ways apart, 22½°, share the way between them
/// when they meet. Any further and neither shines that way.
const NEAR: i32 = 256;

impl Tag {
    /// The tag of light that isn't aimed.
    pub const NONE: Self = Self(0);

    /// Lobe `lobe`, shining at `angle` radians from `+x` towards the grid's
    /// `+y`.
    pub fn new(lobe: u8, angle: f32) -> Self {
        let turns = (angle / TAU).rem_euclid(1.0);
        let way = (turns * WAYS as f32 + 0.5) as u32 % WAYS;
        Self(AIMED | u32::from(lobe) << 12 | way)
    }

    /// As the tag texture has it.
    pub fn bits(self) -> u32 {
        self.0
    }

    /// Whether it's for light that shines one way, not [`NONE`](Self::NONE).
    pub fn is_aimed(self) -> bool {
        self.0 != 0
    }

    /// Which of the grid's [`Lobes`] the light spreads by.
    pub fn lobe(self) -> u8 {
        (self.0 >> 12) as u8
    }

    /// The way it shines, 0 to 2π.
    pub fn angle(self) -> f32 {
        (self.0 % WAYS) as f32 * (TAU / WAYS as f32)
    }

    fn turned_ways(self, ways: i32) -> Self {
        let way = self.0.wrapping_add_signed(ways) % WAYS;
        Self(self.0 & !(WAYS - 1) | way)
    }

    /// Turned by so many quarter turns, from `+x` towards `+y`.
    #[must_use]
    pub fn turned(self, quarters: i32) -> Self {
        if self.is_aimed() {
            self.turned_ways(quarters * (WAYS / 4) as i32)
        } else {
            self
        }
    }

    /// How much of its light is seen looking towards `angle`.
    pub fn seen_at(self, lobes: &[Lobe], angle: f32) -> f32 {
        let lobe = lobes.get(self.lobe() as usize).unwrap_or(&Lobe::ROUND);
        lobe.at(angle + PI - self.angle())
    }

    /// How much of its light is seen on average looking from angle `low` to
    /// `high`.
    pub fn seen(self, lobes: &[Lobe], low: f32, high: f32) -> f32 {
        let lobe = lobes.get(self.lobe() as usize).unwrap_or(&Lobe::ROUND);
        let back = PI - self.angle();
        lobe.over(low + back, high + back)
    }

    /// The tag of this light, `light` bright, with some of `other`.
    fn with(self, light: f32, other: Self, other_light: f32) -> Self {
        let half = (WAYS / 2) as i32;
        let apart = (other.0 as i32 - self.0 as i32 + half).rem_euclid(WAYS as i32) - half;
        if self.lobe() == other.lobe() && apart.abs() <= NEAR {
            let by = apart as f32 * other_light / (light + other_light);
            self.turned_ways((by + 0.5).floor() as i32)
        } else if other_light > light {
            other
        } else {
            self
        }
    }
}

/// The ray some light is in, by its level and number, to tell which light can
/// still be seen.
#[derive(Clone, Copy, Debug)]
pub struct Sight<'a> {
    /// The grid's lobes, which tags count into.
    pub lobes: &'a [Lobe],
    /// The ray's level.
    pub n: u32,
    /// The ray's number among those of its level from one probe.
    pub k: u32,
}

impl Sight<'_> {
    /// Whether a ray made from this one could show light tagged `tag`. They
    /// all lie between the rays to either side of it.
    fn shows(&self, tag: Tag) -> bool {
        let along = (1 << self.n) as f32;
        let way = |k: f32| ((2.0 * k - along) / along).atan();
        let k = self.k as f32;
        tag.seen(self.lobes, way(k - 1.0), way(k + 1.0)) > 0.0
    }
}

/// Light that shines one way, picked up by a ray but not yet weighed by
/// which way the ray goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aimed {
    /// The light, RGB, before that weighing.
    pub light: Vec3,
    /// How it spreads and which way it shines.
    pub tag: Tag,
}

impl Aimed {
    /// No light.
    pub const NONE: Self = Self {
        light: Vec3::ZERO,
        tag: Tag::NONE,
    };

    /// `share` of the light, shining the same way.
    #[must_use]
    pub fn times<T>(self, share: T) -> Self
    where
        Vec3: Mul<T, Output = Vec3>,
    {
        Self {
            light: self.light * share,
            ..self
        }
    }

    /// Both lights, with one tag for them (see [`aim`](self)), in the ray
    /// that's `sight`, if it's one long enough to tell what it shows:
    /// `aim.wesl` has the same.
    #[must_use]
    pub fn and(self, other: Self, sight: Option<&Sight>) -> Self {
        let bright = |light: Vec3| light.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let (mine, others) = (bright(self.light), bright(other.light));
        if others <= 0.0 {
            return self;
        }
        if mine <= 0.0 {
            return other;
        }
        let light = self.light + other.light;
        if self.tag == other.tag {
            return Self { light, ..self };
        }
        if let Some(sight) = sight {
            if !sight.shows(self.tag) {
                return other;
            }
            if !sight.shows(other.tag) {
                return self;
            }
        }
        Self {
            light,
            tag: self.tag.with(mine, other.tag, others),
        }
    }

    /// What's seen of it looking from angle `low` to `high`, on average.
    pub fn seen(self, lobes: &[Lobe], low: f32, high: f32) -> Vec3 {
        if self.light == Vec3::ZERO {
            return Vec3::ZERO;
        }
        self.light * self.tag.seen(lobes, low, high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lobes_average_is_the_average() {
        for (half_angle, softness) in [(0.3, 0.0), (0.4, 0.6), (1.5, 1.0), (3.0, 0.5), (PI, 1.0)] {
            let lobe = Lobe {
                half_angle,
                softness,
            };
            for i in 0..60 {
                let low = -7.0 + 0.23 * i as f32;
                let high = low + 0.02 + 0.03 * i as f32;
                let n = 20_000;
                let sum: f32 = (0..n)
                    .map(|j| lobe.at(low + (high - low) * (j as f32 + 0.5) / n as f32))
                    .sum();
                let (got, want) = (lobe.over(low, high), sum / n as f32);
                assert!(
                    (got - want).abs() < 2e-3,
                    "{lobe:?} {low} to {high}: {got}, not {want}"
                );
            }
        }
        assert_eq!(Lobe::ROUND.over(3.0, 3.4), 1.0);
    }

    #[test]
    fn lobes_alike_share_a_place() {
        let lobe = |half_angle| Lobe {
            half_angle,
            softness: 0.5,
        };
        let mut lobes = Lobes::default();
        for i in 0..Lobe::MOST {
            let new = lobe(0.01 + 0.01 * i as f32);
            assert_eq!(usize::from(lobes.place(new)), i);
        }
        assert_eq!(lobes.place(lobe(0.01 + 0.01 * 7.0)), 7);
        // Full: the nearest.
        assert_eq!(lobes.place(lobe(0.01 + 0.01 * 200.3)), 200);
        assert_eq!(lobes.place(lobe(0.0101)), 0);
        assert_eq!(lobes.as_slice().len(), Lobe::MOST);
    }

    #[test]
    fn tags_hold_a_lobe_and_a_way() {
        for lobe in [0, 7, 255] {
            for i in 0..100 {
                let angle = i as f32 * 0.31 - 12.0;
                let tag = Tag::new(lobe, angle);
                assert!(tag.is_aimed() && tag.lobe() == lobe);
                let off = (tag.angle() - angle + PI).rem_euclid(TAU) - PI;
                assert!(off.abs() < 1e-3, "{angle} came out as {}", tag.angle());
                assert_eq!(tag.turned(5), Tag::new(lobe, tag.angle() + TAU / 4.0));
                // Floats hold them exactly, as rays keep them on the GPU.
                assert_eq!((tag.bits() as f32) as u32, tag.bits());
            }
        }
        assert_eq!(Tag::NONE.turned(1), Tag::NONE);
    }

    #[test]
    fn lights_that_meet_share_a_tag() {
        let lobes = [Lobe {
            half_angle: 0.3,
            softness: 0.0,
        }; 2];
        let light = |x: f32, lobe, angle| Aimed {
            light: Vec3::splat(x),
            tag: Tag::new(lobe, angle),
        };
        // Alike and close: the way between, by brightness, across 0 too.
        let both = light(1.0, 0, 0.1).and(light(3.0, 0, -0.1), None);
        assert_eq!(both.light, Vec3::splat(4.0));
        assert!((both.tag.angle() - (TAU - 0.05)).abs() < 2e-3);
        // Otherwise the brighter's.
        let (dim, bright) = (light(1.0, 0, 0.0), light(3.0, 0, 2.0));
        assert_eq!(dim.and(bright, None).tag, bright.tag);
        let bright = light(3.0, 1, 0.1);
        assert_eq!(bright.and(dim, None).tag, bright.tag);
        // Looking along +x sees light that shines along −x, however dim.
        let (toward, away) = (light(1.0, 0, PI), light(9.0, 0, 0.0));
        let sight = Some(&Sight {
            lobes: &lobes,
            n: 4,
            k: 8,
        });
        assert_eq!(toward.and(away, sight), toward);
        assert_eq!(away.and(toward, sight), toward);
        assert_eq!(Aimed::NONE.and(away, sight), away);
    }
}
