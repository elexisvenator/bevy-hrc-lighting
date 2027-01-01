//! The 1-cell cross blur that removes HRC's checkerboard (equation 21).

use glam::IVec2;

use crate::{Fluence, Scene};

/// Two cells whose opacities differ by more than this don't blur into each
/// other, so light doesn't smear across walls.
pub const OPACITY_STEP: f32 = 0.5;

/// Blurs with the kernel `[0 1 0; 1 4 1; 0 1 0] / 8`, but not across walls.
///
/// It skips neighbours outside the grid, or with an opacity (light blocked by one
/// cell) more than [`OPACITY_STEP`] from the centre's, and renormalises over the
/// rest.
pub fn cross_blur(scene: &Scene, fluence: &Fluence) -> Fluence {
    let size = scene.size().as_ivec2();
    let opacity = |cell: IVec2| 1.0 - (-scene.get(cell).absorption).exp().max_element();
    let mut out = Fluence::new(scene.size());
    for y in 0..size.y {
        for x in 0..size.x {
            let cell = IVec2::new(x, y);
            let own = opacity(cell);
            let mut sum = 4.0 * fluence.get(cell.as_uvec2());
            let mut weight = 4.0;
            for step in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                let n = cell + step;
                if scene.contains(n) && (opacity(n) - own).abs() <= OPACITY_STEP {
                    sum += fluence.get(n.as_uvec2());
                    weight += 1.0;
                }
            }
            out.values_mut()[(y * size.x + x) as usize] = sum / weight;
        }
    }
    out
}

/// Blurs ignoring the scene: every neighbour inside the grid counts.
pub fn plain_cross_blur(fluence: &Fluence) -> Fluence {
    cross_blur(&Scene::with_size(fluence.size()), fluence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LightMaterial;
    use glam::{UVec2, Vec3};

    fn at(fluence: &Fluence, x: u32, y: u32) -> Vec3 {
        fluence.get(UVec2::new(x, y))
    }

    #[test]
    fn uniform_light_is_unchanged() {
        let flat = Fluence::from_values(UVec2::splat(8), vec![Vec3::splat(3.0); 64]);
        assert_eq!(plain_cross_blur(&flat), flat);
    }

    #[test]
    fn spreads_an_eighth_to_each_neighbour() {
        let mut spike = Fluence::new(UVec2::splat(8));
        spike.values_mut()[4 * 8 + 4] = Vec3::splat(8.0);
        let blurred = plain_cross_blur(&spike);
        assert_eq!(at(&blurred, 4, 4), Vec3::splat(4.0));
        assert_eq!(at(&blurred, 5, 4), Vec3::splat(1.0));
        assert_eq!(at(&blurred, 4, 3), Vec3::splat(1.0));
        assert_eq!(at(&blurred, 5, 5), Vec3::ZERO);
    }

    #[test]
    fn walls_stop_the_blur() {
        let mut scene = Scene::new(8);
        scene.fill_rect(IVec2::new(5, 0), IVec2::new(6, 8), LightMaterial::wall());
        let mut light = Fluence::new(UVec2::splat(8));
        light.values_mut()[4 * 8 + 4] = Vec3::splat(8.0);
        let blurred = cross_blur(&scene, &light);
        // The wall cell to the right gets nothing, and the light cell keeps
        // the wall's share.
        assert_eq!(at(&blurred, 5, 4), Vec3::ZERO);
        assert_eq!(at(&blurred, 4, 4), Vec3::splat(8.0 * 4.0 / 7.0));
    }
}
