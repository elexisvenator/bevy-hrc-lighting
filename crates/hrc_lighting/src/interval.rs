//! Light gathered along a segment, and how segments join.

use glam::Vec3;

use crate::aim::{Aimed, Sight};
use crate::{LightMaterial, Lobe, Tag};

/// What a straight segment does to light travelling along it towards its
/// near end: the radiance it adds, and the fraction of light from beyond its
/// far end that gets through.
///
/// Segments join like premultiplied alpha: `radiance` is the colour already
/// multiplied by coverage, and `transmittance` is one minus coverage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    /// Radiance the segment delivers to its near end, RGB.
    pub radiance: Vec3,
    /// Fraction of light entering at the far end that leaves at the near
    /// end, RGB.
    pub transmittance: Vec3,
    /// Radiance added at the near end that shines one way, and which: it
    /// isn't in `radiance`, and counts only as far as it's seen from there.
    pub aimed: Aimed,
}

impl Interval {
    /// A segment that adds nothing and blocks nothing.
    pub const EMPTY: Self = Self {
        radiance: Vec3::ZERO,
        transmittance: Vec3::ONE,
        aimed: Aimed::NONE,
    };

    /// A segment of `length` through a uniform cell of `material`,
    /// integrated exactly.
    pub fn through_cell(material: LightMaterial, length: f32) -> Self {
        let e = material.emission;
        let s = material.absorption;
        let optical_depth = s * length;
        // 1 − exp(−σl), accurate for small σl.
        let absorbed = -Vec3::new(
            (-optical_depth.x).exp_m1(),
            (-optical_depth.y).exp_m1(),
            (-optical_depth.z).exp_m1(),
        );
        let radiance = Vec3::select(s.cmpgt(Vec3::ZERO), e * absorbed / s, e * length);
        Self {
            radiance,
            transmittance: Vec3::ONE - absorbed,
            aimed: Aimed::NONE,
        }
    }

    /// The segment with all its light shining as `tag` says, if it's aimed.
    #[must_use]
    pub fn aimed(self, tag: Tag) -> Self {
        if !tag.is_aimed() {
            return self;
        }
        Self {
            radiance: Vec3::ZERO,
            aimed: Aimed {
                light: self.radiance,
                tag,
            },
            ..self
        }
    }

    /// This segment followed by `far`, which lies beyond it.
    #[must_use]
    pub fn then(self, far: Self) -> Self {
        self.then_in(far, None)
    }

    /// [`then`](Self::then) in a ray that `sight` says the way of.
    #[must_use]
    pub fn then_in(self, far: Self, sight: Option<&Sight>) -> Self {
        let behind = far.aimed.times(self.transmittance);
        Self {
            radiance: self.radiance + self.transmittance * far.radiance,
            transmittance: self.transmittance * far.transmittance,
            aimed: self.aimed.and(behind, sight),
        }
    }

    /// The radiance it adds looking from angle `low` to `high`, on average.
    pub fn seen(&self, lobes: &[Lobe], low: f32, high: f32) -> Vec3 {
        self.radiance + self.aimed.seen(lobes, low, high)
    }

    /// The radiance at the near end when `background` radiance enters the
    /// far end.
    pub fn over(self, background: Vec3) -> Vec3 {
        self.radiance + self.transmittance * background
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Interval, b: Interval, tolerance: f32) -> bool {
        (a.radiance - b.radiance).abs().max_element() <= tolerance
            && (a.transmittance - b.transmittance).abs().max_element() <= tolerance
    }

    fn sample() -> [Interval; 3] {
        [
            Interval::through_cell(LightMaterial::lamp(Vec3::new(1.0, 2.0, 3.0)), 0.3),
            Interval::through_cell(LightMaterial::medium(Vec3::new(0.5, 0.6, 0.9)), 1.4),
            Interval::through_cell(LightMaterial::glow(Vec3::splat(0.25)), 2.0),
        ]
    }

    #[test]
    fn empty_joins_as_identity() {
        for i in sample() {
            assert_eq!(Interval::EMPTY.then(i), i);
            assert_eq!(i.then(Interval::EMPTY), i);
        }
    }

    #[test]
    fn joining_is_associative() {
        let [a, b, c] = sample();
        assert!(close(a.then(b).then(c), a.then(b.then(c)), 1e-6));
    }

    #[test]
    fn near_segment_hides_far_one() {
        let wall = Interval::through_cell(LightMaterial::wall(), 1.0);
        let lamp = Interval::through_cell(LightMaterial::lamp(Vec3::ONE), 1.0);
        assert_eq!(wall.then(lamp).radiance, Vec3::ZERO);
        assert!(lamp.then(wall).radiance.x > 0.99);
    }

    #[test]
    fn glow_adds_emission_times_length() {
        let i = Interval::through_cell(LightMaterial::glow(Vec3::new(1.0, 2.0, 0.0)), 1.5);
        assert_eq!(i.radiance, Vec3::new(1.5, 3.0, 0.0));
        assert_eq!(i.transmittance, Vec3::ONE);
    }

    #[test]
    fn thick_block_shows_its_source_function() {
        let lamp = Interval::through_cell(LightMaterial::lamp(Vec3::new(4.0, 2.0, 1.0)), 10.0);
        assert!(
            (lamp.radiance - Vec3::new(4.0, 2.0, 1.0))
                .abs()
                .max_element()
                < 1e-4
        );
        assert!(lamp.transmittance.max_element() < 1e-30);
    }

    /// Integration within a cell is exact, so cutting a segment anywhere and
    /// joining the pieces gives the same answer.
    #[test]
    fn split_segments_join_to_the_whole() {
        let m = LightMaterial {
            emission: Vec3::new(0.7, 1.3, 2.0),
            absorption: Vec3::new(0.0, 0.4, 3.0),
        };
        let whole = Interval::through_cell(m, 1.0);
        let joined = Interval::through_cell(m, 0.3).then(Interval::through_cell(m, 0.7));
        assert!(close(whole, joined, 1e-6), "{whole:?} vs {joined:?}");
    }

    /// The paper's figure 2: two blocks that each pass 50% of the light and
    /// have a source function of 4 (radiance 2 each) give radiance 3 and
    /// transmittance 0.25 together.
    #[test]
    fn paper_figure_2() {
        let block = Interval {
            radiance: Vec3::splat(2.0),
            transmittance: Vec3::splat(0.5),
            aimed: Aimed::NONE,
        };
        let both = block.then(block);
        assert_eq!(both.radiance, Vec3::splat(3.0));
        assert_eq!(both.transmittance, Vec3::splat(0.25));
        // The same blocks built from materials.
        let m = LightMaterial {
            emission: Vec3::splat(4.0 * std::f32::consts::LN_2),
            absorption: Vec3::splat(std::f32::consts::LN_2),
        };
        let cell = Interval::through_cell(m, 1.0);
        assert!(close(cell, block, 1e-6), "{cell:?}");
    }
}
