//! The four quadrants, by index mapping rather than rotated copies.

use std::f32::consts::FRAC_PI_2;

use glam::{IVec2, UVec2};

use crate::{LightMaterial, Lobe, Medium, Tag};

/// One of the four quadrants HRC splits the light into.
///
/// Each quadrant runs the same code in its own *local* frame, where it
/// gathers the light arriving from local `+x`: directions within 45° of it.
/// Local `+x` is world angle `index · 90°`, so quadrant 0 gathers from `+x`,
/// 1 from `+y`, 2 from `−x` and 3 from `−y`. The local frame is the world
/// turned by that angle about the grid's centre, so local cells map one to
/// one onto world cells and angles just add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quadrant(u8);

impl Quadrant {
    /// All four, in order.
    pub const ALL: [Self; 4] = [Self(0), Self(1), Self(2), Self(3)];

    /// 0 to 3.
    pub fn index(self) -> u8 {
        self.0
    }

    /// The world angle of local `+x`. Add it to a local angle to get the
    /// world angle.
    pub fn angle(self) -> f32 {
        self.0 as f32 * FRAC_PI_2
    }

    /// The grid's size in this quadrant's local frame, for a world grid of
    /// `size`: quadrants 1 and 3 swap width and height.
    pub fn local_size(self, size: UVec2) -> UVec2 {
        if self.0.is_multiple_of(2) {
            size
        } else {
            UVec2::new(size.y, size.x)
        }
    }

    /// The world cell for a local cell, in a world grid of `size`. Cells
    /// outside the grid map to cells outside it.
    pub fn to_world(self, local: IVec2, size: UVec2) -> IVec2 {
        let last = size.as_ivec2() - 1;
        let IVec2 { x, y } = local;
        match self.0 {
            0 => IVec2::new(x, y),
            1 => IVec2::new(last.x - y, x),
            2 => IVec2::new(last.x - x, last.y - y),
            _ => IVec2::new(y, last.y - x),
        }
    }
}

/// A medium seen from a quadrant's local frame.
pub struct QuadrantView<'a, M> {
    medium: &'a M,
    quadrant: Quadrant,
}

impl<'a, M: Medium> QuadrantView<'a, M> {
    /// `medium` as `quadrant` sees it, whose light comes from local `+x`.
    pub fn new(medium: &'a M, quadrant: Quadrant) -> Self {
        Self { medium, quadrant }
    }
}

impl<M: Medium> Medium for QuadrantView<'_, M> {
    fn size(&self) -> UVec2 {
        self.quadrant.local_size(self.medium.size())
    }

    fn get(&self, local: IVec2) -> LightMaterial {
        self.medium
            .get(self.quadrant.to_world(local, self.medium.size()))
    }

    fn open(&self, local: IVec2) -> bool {
        self.medium
            .open(self.quadrant.to_world(local, self.medium.size()))
    }

    fn tag(&self, local: IVec2) -> Tag {
        self.medium
            .tag(self.quadrant.to_world(local, self.medium.size()))
            .turned(-i32::from(self.quadrant.index()))
    }

    fn lobes(&self) -> &[Lobe] {
        self.medium.lobes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn maps_the_grid_onto_itself() {
        for q in Quadrant::ALL {
            let mut seen = [false; 64];
            for y in 0..8 {
                for x in 0..8 {
                    let w = q.to_world(IVec2::new(x, y), UVec2::splat(8));
                    assert!((0..8).contains(&w.x) && (0..8).contains(&w.y));
                    seen[(w.y * 8 + w.x) as usize] = true;
                }
            }
            assert!(seen.iter().all(|&s| s), "quadrant {q:?} is not one to one");
        }
    }

    /// Stepping along local `+x` steps along world angle `q · 90°`, and local
    /// `+y` along `q · 90° + 90°`: a rotation, not a mirror.
    #[test]
    fn local_axes_turn_with_the_quadrant() {
        for q in Quadrant::ALL {
            let origin = q.to_world(IVec2::new(3, 4), UVec2::splat(8));
            let x_step = (q.to_world(IVec2::new(4, 4), UVec2::splat(8)) - origin).as_vec2();
            let y_step = (q.to_world(IVec2::new(3, 5), UVec2::splat(8)) - origin).as_vec2();
            let x_angle = Vec2::from_angle(q.angle());
            let y_angle = Vec2::from_angle(q.angle() + FRAC_PI_2);
            assert!((x_step - x_angle).length() < 1e-6, "{q:?}: {x_step}");
            assert!((y_step - y_angle).length() < 1e-6, "{q:?}: {y_step}");
        }
    }

    #[test]
    fn view_reads_through_the_mapping() {
        let mut scene = crate::Scene::new(8);
        scene.set(IVec2::new(7, 2), LightMaterial::wall());
        let view = QuadrantView::new(&scene, Quadrant(2));
        assert_eq!(view.get(IVec2::new(0, 5)), LightMaterial::wall());
        assert_eq!(view.get(IVec2::new(-1, 5)), LightMaterial::EMPTY);
    }
}
