//! Light that shines one way: torches, headlights and spotlights.
//!
//! The cascade can't aim light: what a cell emits, it emits all round. A lamp
//! in a hood of walls does shine one way, but only while a cell is much
//! smaller than the hood: on coarser grids it's shut in and goes dark. So
//! beams have a pass of their own, in which each cell a beam may reach looks
//! straight at its lamp. It costs more the more beams there are and the more
//! cells they cover, unlike lamps in the cascade, which cost nothing each.

use glam::{IVec2, UVec2, Vec2, Vec3};

/// A lamp that shines one way, in cells and in the grid's frame (`+y` down).
///
/// Straight ahead it's as bright as a round lamp in the grid of the same
/// radiance and radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    /// The lamp's middle.
    pub at: Vec2,
    /// The way it shines, in radians from `+x` towards `+y`.
    pub angle: f32,
    /// RGB.
    pub radiance: Vec3,
    /// How big the lamp is: bigger is brighter, with softer shadows.
    pub radius: f32,
    /// How far to each side it shines, in radians, up to π for all round.
    pub half_angle: f32,
    /// How much of that it fades over: 0 for a hard edge, 1 for all of it.
    pub softness: f32,
    /// Where it has faded out. What it costs goes up with this squared.
    pub reach: f32,
}

impl Beam {
    /// The cells it may light in a grid of `size`, from the first up to but
    /// not including the second, or `None` if none.
    pub fn cells(&self, size: UVec2) -> Option<(IVec2, IVec2)> {
        if self.reach <= 0.0 || self.half_angle <= 0.0 || self.radius <= 0.0 {
            return None;
        }
        let (mut min, mut max) = (self.at, self.at);
        let quarter = std::f32::consts::FRAC_PI_2;
        // Its edges, and wherever between them it reaches furthest along an
        // axis.
        let axes = (0..4).map(|i| i as f32 * quarter).filter(|axis| {
            let off = (axis - self.angle).rem_euclid(4.0 * quarter);
            off.min(4.0 * quarter - off) <= self.half_angle
        });
        let edges = [self.angle - self.half_angle, self.angle + self.half_angle];
        for angle in edges.into_iter().chain(axes) {
            let end = self.at + self.reach * Vec2::from_angle(angle);
            (min, max) = (min.min(end), max.max(end));
        }
        let min = min.floor().as_ivec2().max(IVec2::ZERO);
        let max = max.ceil().as_ivec2().min(size.as_ivec2());
        min.cmplt(max).all().then_some((min, max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every cell with its middle in the beam is in its cells, whichever way
    /// it points.
    #[test]
    fn cells_hold_the_whole_beam() {
        let size = UVec2::new(64, 48);
        for i in 0..32 {
            let beam = Beam {
                at: Vec2::new(30.0, 20.0),
                angle: i as f32 * 0.4 - 6.0,
                radiance: Vec3::ONE,
                radius: 1.0,
                half_angle: 0.1 + 0.09 * i as f32,
                softness: 0.5,
                reach: 25.0,
            };
            let (min, max) = beam.cells(size).unwrap();
            assert!(min.cmpge(IVec2::ZERO).all() && max.cmple(size.as_ivec2()).all());
            for y in 0..48 {
                for x in 0..64 {
                    let to = Vec2::new(x as f32, y as f32) + 0.5 - beam.at;
                    let off = to.angle_to(Vec2::from_angle(beam.angle)).abs();
                    if to.length() < beam.reach && off < beam.half_angle {
                        let cell = IVec2::new(x, y);
                        assert!(cell.cmpge(min).all() && cell.cmplt(max).all(), "{beam:?}");
                    }
                }
            }
        }
        let away = Beam {
            at: Vec2::new(-10.0, 20.0),
            angle: std::f32::consts::PI,
            radiance: Vec3::ONE,
            radius: 1.0,
            half_angle: 0.3,
            softness: 0.5,
            reach: 25.0,
        };
        assert_eq!(away.cells(size), None);
    }
}
