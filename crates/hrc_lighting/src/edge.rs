//! Light arriving from outside the grid.

use std::f32::consts::TAU;

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;
use glam::Vec3;

use crate::Rgb;

/// Radiance arriving from outside the grid, by direction.
///
/// The direction is the one you look in: the way a ray from a cell travels
/// before it leaves the grid. The ring is at infinity, so the light depends
/// only on direction, not on where the ray leaves. (Nothing outside the grid
/// blocks it: that's for the coarse exterior grid that builds the ring.)
///
/// Bins are evenly spaced, with bin `i` centred on angle `i · 2π / n`, and
/// sampled with linear interpolation around the circle. No bins means dark.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub struct EdgeRing {
    bins: Vec<Vec3>,
}

impl EdgeRing {
    /// No light from outside.
    pub fn dark() -> Self {
        Self::default()
    }

    /// The same radiance from every direction.
    pub fn uniform(radiance: impl Rgb) -> Self {
        Self {
            bins: vec![radiance.rgb()],
        }
    }

    /// Radiance per bin, bin `i` centred on angle `i · 2π / bins.len()`.
    pub fn from_bins(bins: Vec<Vec3>) -> Self {
        Self { bins }
    }

    /// `n` bins, each set from its centre angle.
    pub fn from_fn<C: Rgb>(n: usize, radiance: impl Fn(f32) -> C) -> Self {
        Self {
            bins: (0..n)
                .map(|i| radiance(i as f32 / n as f32 * TAU).rgb())
                .collect(),
        }
    }

    /// The same light in a frame whose `y` points the other way, where
    /// angles turn the other way too.
    pub fn mirrored(&self) -> Self {
        let n = self.bins.len();
        Self {
            bins: (0..n).map(|i| self.bins[(n - i) % n]).collect(),
        }
    }

    /// The bins, bin `i` centred on angle `i · 2π / n`.
    pub fn bins(&self) -> &[Vec3] {
        &self.bins
    }

    /// Radiance arriving from outside when looking towards `angle`.
    pub fn radiance(&self, angle: f32) -> Vec3 {
        let n = self.bins.len();
        match n {
            0 => Vec3::ZERO,
            1 => self.bins[0],
            _ => {
                let position = (angle / TAU).rem_euclid(1.0) * n as f32;
                let i = position.floor() as usize % n;
                let f = position.fract();
                self.bins[i].lerp(self.bins[(i + 1) % n], f)
            }
        }
    }

    /// The radiance integrated over the arc of directions from `from` to
    /// `to` (radians, `from ≤ to`): the angular fluence arriving from
    /// outside through that arc. Exact for the ring's piecewise-linear
    /// interpolation, so a narrow sun lobe is never missed between samples.
    pub fn integrate(&self, from: f32, to: f32) -> Vec3 {
        debug_assert!(from <= to, "arc runs backwards: {from} to {to}");
        let n = self.bins.len();
        if n <= 1 {
            return self.radiance(from) * (to - from);
        }
        // Trapezoids between the bin centres inside the arc, which are where
        // the interpolation bends.
        let step = TAU / n as f32;
        let mut sum = Vec3::ZERO;
        let mut a = from;
        let mut value_a = self.radiance(a);
        while a < to {
            let mut b = ((a / step).floor() + 1.0) * step;
            if b <= a {
                // Rounding put `a` just past a bin centre.
                b = a + step;
            }
            let b = b.min(to);
            let value_b = self.radiance(b);
            sum += (value_a + value_b) * 0.5 * (b - a);
            a = b;
            value_a = value_b;
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrates_arcs_exactly() {
        let uniform = EdgeRing::uniform(Vec3::splat(2.0));
        assert!(
            (uniform.integrate(-1.0, 0.5) - Vec3::splat(3.0))
                .abs()
                .max_element()
                < 1e-6
        );
        // A triangle peaking at bin 1, so its integral is one bin wide.
        let ring = EdgeRing::from_bins(vec![Vec3::ZERO, Vec3::ONE, Vec3::ZERO, Vec3::ZERO]);
        let quarter = TAU / 4.0;
        let whole = ring.integrate(-0.3, TAU - 0.3);
        assert!((whole.x - quarter).abs() < 1e-5, "{whole}");
        let half = ring.integrate(0.0, quarter);
        assert!((half.x - quarter / 2.0).abs() < 1e-5, "{half}");
        // Arcs that cross angle 0 and lie past 2π.
        let last = EdgeRing::from_bins(vec![Vec3::ONE, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO]);
        assert!((last.integrate(-quarter, quarter).x - quarter).abs() < 1e-5);
        assert!((last.integrate(TAU - quarter, TAU + quarter).x - quarter).abs() < 1e-5);
    }

    #[test]
    fn dark_and_uniform() {
        assert_eq!(EdgeRing::dark().radiance(1.0), Vec3::ZERO);
        let ring = EdgeRing::uniform(Vec3::splat(2.0));
        for k in 0..10 {
            assert_eq!(ring.radiance(k as f32 * 0.9 - 3.0), Vec3::splat(2.0));
        }
    }

    #[test]
    fn mirrored_turns_the_other_way() {
        for n in [0, 1, 2, 5, 8] {
            let ring = EdgeRing::from_fn(n, |a| Vec3::new(a, a.sin(), 1.0));
            let mirrored = ring.mirrored();
            for k in 0..20 {
                let angle = k as f32 * 0.37 - 3.0;
                let off = ring.radiance(angle) - mirrored.radiance(-angle);
                assert!(off.abs().max_element() < 1e-4, "{n} bins at {angle}: {off}");
            }
            assert_eq!(mirrored.mirrored(), ring);
        }
    }

    #[test]
    fn interpolates_and_wraps() {
        let ring = EdgeRing::from_bins(vec![Vec3::ZERO, Vec3::ONE, Vec3::ZERO, Vec3::ZERO]);
        let quarter = TAU / 4.0;
        assert_eq!(ring.radiance(quarter), Vec3::ONE);
        assert!((ring.radiance(quarter * 0.5) - Vec3::splat(0.5)).max_element() < 1e-6);
        assert!(
            (ring.radiance(quarter + TAU) - Vec3::ONE)
                .abs()
                .max_element()
                < 1e-5
        );
        assert!(
            (ring.radiance(quarter - TAU) - Vec3::ONE)
                .abs()
                .max_element()
                < 1e-5
        );
        // Between the last bin and the first.
        let last = EdgeRing::from_bins(vec![Vec3::ONE, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO]);
        assert!(
            (last.radiance(-quarter * 0.5) - Vec3::splat(0.5))
                .abs()
                .max_element()
                < 1e-5
        );
    }
}
