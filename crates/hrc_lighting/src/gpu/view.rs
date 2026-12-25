//! Rectangles of cells, for an engine that only has to light some of its
//! grid ([`HrcEngine::set_view`]). `runs.rs` works out the rays and cones
//! that takes.
//!
//! [`HrcEngine::set_view`]: super::HrcEngine::set_view

use glam::{IVec2, UVec2};

use crate::reference::hrc::Quadrant;

/// Cells from `min` up to but not including `max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub min: IVec2,
    pub max: IVec2,
}

impl Area {
    /// All of a grid.
    pub fn all(size: UVec2) -> Self {
        Self {
            min: IVec2::ZERO,
            max: size.as_ivec2(),
        }
    }

    pub fn size(self) -> UVec2 {
        (self.max - self.min).max(IVec2::ZERO).as_uvec2()
    }

    /// Grown by `cells` on every side.
    pub fn grown(self, cells: i32) -> Self {
        Self {
            min: self.min - cells,
            max: self.max + cells,
        }
    }

    /// Grown to whole tiles, then cut off at the grid's edges, which must be
    /// at whole tiles too.
    pub fn tiled(self, tile: IVec2, grid: UVec2) -> Self {
        let up = |v: IVec2| (v + tile - 1).div_euclid(tile) * tile;
        Self {
            min: (self.min.div_euclid(tile) * tile).clamp(IVec2::ZERO, grid.as_ivec2()),
            max: up(self.max).clamp(IVec2::ZERO, grid.as_ivec2()),
        }
    }

    /// This area of the world as `quadrant` sees it, in a world grid of
    /// `size` cells: the inverse of `Quadrant::to_world`.
    pub fn local(self, quadrant: Quadrant, size: UVec2) -> Self {
        let last = size.as_ivec2() - 1;
        let turned = |w: IVec2| match quadrant.index() {
            0 => w,
            1 => IVec2::new(w.y, last.x - w.x),
            2 => last - w,
            _ => IVec2::new(last.y - w.y, w.x),
        };
        let (a, b) = (turned(self.min), turned(self.max - 1));
        Self {
            min: a.min(b),
            max: a.max(b) + 1,
        }
    }

    /// The cells in both.
    pub fn common(self, other: Self) -> Self {
        Self {
            min: self.min.max(other.min),
            max: self.max.min(other.max),
        }
    }

    pub fn contains(self, other: Self) -> bool {
        self.min.cmple(other.min).all() && self.max.cmpge(other.max).all()
    }
}

/// The cells one dispatch covers (`Params` in `cascade.wesl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cover {
    /// The first, and how many.
    pub columns: (u32, u32),
    pub rows: (u32, u32),
}

impl Cover {
    /// Cells, for the passes that write cells.
    pub fn cells(area: Area) -> Self {
        let size = area.size();
        Self {
            columns: (area.min.x as u32, size.x),
            rows: (area.min.y as u32, size.y),
        }
    }

    /// Threads for one a stored value, in `directions` directions.
    pub fn threads(self, directions: u32) -> u32 {
        self.columns.1 * self.rows.1 * directions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Area::local` undoes `Quadrant::to_world`, on a grid that isn't
    /// square.
    #[test]
    fn local_areas_are_the_worlds() {
        let size = UVec2::new(24, 16);
        let area = Area {
            min: IVec2::new(3, 5),
            max: IVec2::new(10, 7),
        };
        for q in Quadrant::ALL {
            let local = area.local(q, size);
            assert_eq!(local.size().element_product(), 14, "{q:?}");
            for y in local.min.y..local.max.y {
                for x in local.min.x..local.max.x {
                    let w = q.to_world(IVec2::new(x, y), size);
                    assert!(w.cmpge(area.min).all() && w.cmplt(area.max).all(), "{q:?}");
                }
            }
        }
    }
}
