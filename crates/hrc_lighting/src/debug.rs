//! PNG dumps of any grid, for tests, examples and debugging.
//!
//! Values are linear and can be far above 1, so they are tonemapped
//! (Reinhard, `v / (1 + v)` per channel, after multiplying by an exposure)
//! and sRGB encoded. Row 0 is the top of the image.

use std::path::Path;

use glam::{UVec2, Vec3};
use image::{ImageResult, Rgb, RgbImage, imageops};

use crate::{Fluence, Scene};

/// Tonemaps row-major linear values on a grid of `size` (width, height).
pub fn tonemap(values: &[Vec3], size: UVec2, exposure: f32) -> RgbImage {
    RgbImage::from_fn(size.x, size.y, |x, y| {
        to_srgb(reinhard(values[(y * size.x + x) as usize] * exposure))
    })
}

/// How far `test` is from `reference` as they would look.
///
/// It's the root mean square difference of their tonemapped values (0 to 1, before
/// sRGB encoding), as in [`fluence_image`] at `exposure`. Comparable to the
/// paper's RMSE figures, which compare displayed images.
///
/// # Panics
///
/// If they aren't the same size.
pub fn display_rmse(reference: &Fluence, test: &Fluence, exposure: f32) -> f32 {
    assert_eq!(reference.size(), test.size(), "grids differ in size");
    let scale = exposure / std::f32::consts::TAU;
    let sum: f32 = reference
        .values()
        .iter()
        .zip(test.values())
        .map(|(&r, &t)| (reinhard(r * scale) - reinhard(t * scale)).length_squared())
        .sum();
    (sum / (3 * reference.values().len()) as f32).sqrt()
}

/// Where `test` differs from `reference` as displayed: orange where it's
/// brighter, blue where it's darker, scaled by `gain` so small errors show.
pub fn difference_image(reference: &Fluence, test: &Fluence, exposure: f32, gain: f32) -> RgbImage {
    let size = reference.size();
    let scale = exposure / std::f32::consts::TAU;
    RgbImage::from_fn(size.x, size.y, |x, y| {
        let i = (y * size.x + x) as usize;
        let r = reinhard(reference.values()[i] * scale);
        let t = reinhard(test.values()[i] * scale);
        let d = ((t - r).dot(Vec3::ONE) / 3.0 * gain).clamp(-1.0, 1.0);
        let colour = if d >= 0.0 {
            Vec3::new(1.0, 0.55, 0.1) * d
        } else {
            Vec3::new(0.2, 0.5, 1.0) * -d
        };
        to_srgb(colour)
    })
}

/// The fluence as the average radiance arriving at each cell (fluence ÷ 2π),
/// so exposure 1 shows radiance 1 at half brightness.
pub fn fluence_image(fluence: &Fluence, exposure: f32) -> RgbImage {
    tonemap(
        fluence.values(),
        fluence.size(),
        exposure / std::f32::consts::TAU,
    )
}

/// What the scene is made of, as a picture.
///
/// It shows emitters in their own colour (their source
/// function, or their emission if they don't absorb), absorbers as grey by
/// how much of the light one cell blocks, tinted by what they let through.
pub fn scene_image(scene: &Scene) -> RgbImage {
    let size = scene.size();
    RgbImage::from_fn(size.x, size.y, |x, y| {
        let i = (y * size.x + x) as usize;
        let e = scene.emission()[i];
        let s = scene.absorption()[i];
        let source = Vec3::select(s.cmpgt(Vec3::ZERO), e / s.max(Vec3::splat(1e-6)), e);
        let through = (-s).exp();
        let blocked = 1.0 - through.max_element();
        // Tinted media show the colour they let through; walls are grey.
        let hue = if through.max_element() > 1e-6 {
            through / through.max_element()
        } else {
            Vec3::ONE
        };
        let colour = if e.max_element() > 0.0 {
            reinhard(source)
        } else {
            Vec3::splat(0.65) * hue * blocked.max(0.0).sqrt()
        };
        to_srgb(colour)
    })
}

/// The lit scene: fluence (as in [`fluence_image`]) with absorbers that
/// don't emit drawn over it in grey, so walls show against the dark.
pub fn lit_image(scene: &Scene, fluence: &Fluence, exposure: f32) -> RgbImage {
    let size = scene.size();
    let scale = exposure / std::f32::consts::TAU;
    RgbImage::from_fn(size.x, size.y, |x, y| {
        let i = (y * size.x + x) as usize;
        let light = reinhard(fluence.values()[i] * scale);
        if scene.emission()[i].max_element() > 0.0 {
            return to_srgb(light);
        }
        let blocked = 1.0 - (-scene.absorption()[i]).exp().max_element();
        let wall = Vec3::new(0.30, 0.33, 0.40);
        to_srgb(light.lerp(wall, 0.85 * blocked))
    })
}

/// Scales an image up by a whole factor, keeping cells sharp.
pub fn enlarge(image: &RgbImage, factor: u32) -> RgbImage {
    imageops::resize(
        image,
        image.width() * factor,
        image.height() * factor,
        imageops::FilterType::Nearest,
    )
}

/// Lays images out in a row with `gap` pixels of dark grey between them.
pub fn row(images: &[RgbImage], gap: u32) -> RgbImage {
    let width =
        images.iter().map(|i| i.width()).sum::<u32>() + gap * images.len().saturating_sub(1) as u32;
    let height = images.iter().map(|i| i.height()).max().unwrap_or(0);
    let mut out = RgbImage::from_pixel(width, height, Rgb([24, 24, 28]));
    let mut x = 0;
    for image in images {
        imageops::replace(&mut out, image, x.into(), 0);
        x += image.width() + gap;
    }
    out
}

/// Lays images out in a column with `gap` pixels between them.
pub fn column(images: &[RgbImage], gap: u32) -> RgbImage {
    let width = images.iter().map(|i| i.width()).max().unwrap_or(0);
    let height = images.iter().map(|i| i.height()).sum::<u32>()
        + gap * images.len().saturating_sub(1) as u32;
    let mut out = RgbImage::from_pixel(width, height, Rgb([24, 24, 28]));
    let mut y = 0;
    for image in images {
        imageops::replace(&mut out, image, 0, y.into());
        y += image.height() + gap;
    }
    out
}

/// Saves a PNG, creating its folder if needed.
///
/// # Errors
///
/// If the folder can't be made or the file can't be written.
pub fn save(image: &RgbImage, path: impl AsRef<Path>) -> ImageResult<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    image.save(path)
}

fn reinhard(v: Vec3) -> Vec3 {
    let v = v.max(Vec3::ZERO);
    v / (Vec3::ONE + v)
}

fn to_srgb(linear: Vec3) -> Rgb<u8> {
    let encode = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    Rgb([encode(linear.x), encode(linear.y), encode(linear.z)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tonemap_is_monotonic_and_bounded() {
        let values = [0.0, 0.1, 1.0, 10.0, 100.0].map(Vec3::splat);
        let mut last = 0;
        for v in values {
            let Rgb([r, _, _]) = to_srgb(reinhard(v));
            assert!(r >= last);
            last = r;
        }
        assert_eq!(to_srgb(reinhard(Vec3::ZERO)), Rgb([0, 0, 0]));
        assert!(last < 255);
    }

    #[test]
    fn layout_sizes() {
        let a = RgbImage::new(4, 3);
        let b = RgbImage::new(2, 5);
        let r = row(&[a.clone(), b.clone()], 1);
        assert_eq!(r.dimensions(), (7, 5));
        let c = column(&[a, b], 2);
        assert_eq!(c.dimensions(), (4, 10));
    }
}
