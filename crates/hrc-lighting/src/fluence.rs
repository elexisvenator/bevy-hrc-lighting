//! The lighting result.

use glam::{UVec2, Vec3};

/// Fluence per cell, RGB: radiance integrated over every direction (see the
/// conventions in [`scene`](crate::scene)). Row-major, like the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Fluence {
    size: UVec2,
    values: Vec<Vec3>,
}

impl Fluence {
    /// All zero, `size.x` cells across and `size.y` down.
    pub fn new(size: UVec2) -> Self {
        Self::from_values(size, vec![Vec3::ZERO; (size.x * size.y) as usize])
    }

    /// From row-major values.
    ///
    /// # Panics
    ///
    /// If there aren't `size.x × size.y` values.
    pub fn from_values(size: UVec2, values: Vec<Vec3>) -> Self {
        assert_eq!(
            values.len(),
            (size.x * size.y) as usize,
            "expected width × height values"
        );
        Self { size, values }
    }

    /// Cells across (`x`) and down (`y`).
    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// The fluence at `cell`.
    pub fn get(&self, cell: UVec2) -> Vec3 {
        self.values[(cell.y * self.size.x + cell.x) as usize]
    }

    /// Every cell, row-major.
    pub fn values(&self) -> &[Vec3] {
        &self.values
    }

    /// Every cell, row-major, mutable.
    pub fn values_mut(&mut self) -> &mut [Vec3] {
        &mut self.values
    }
}
