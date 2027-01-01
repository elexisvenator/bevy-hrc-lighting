//! Colours, however they're given.

use glam::Vec3;

/// Light or a tint: red, green and blue, linear. A [`Vec3`] is taken as it is.
/// With the `bevy` feature, which the Bevy plugin turns on, so is any of Bevy's
/// colours, whose alpha is ignored.
pub trait Rgb {
    /// As linear red, green and blue, each 1 at full brightness and more for
    /// brighter light.
    fn rgb(self) -> Vec3;
}

impl Rgb for Vec3 {
    fn rgb(self) -> Vec3 {
        self
    }
}

#[cfg(feature = "bevy")]
macro_rules! bevy_colours {
    ($($colour:ident),*) => {
        $(impl Rgb for bevy_color::$colour {
            fn rgb(self) -> Vec3 {
                let linear = bevy_color::LinearRgba::from(self);
                Vec3::new(linear.red, linear.green, linear.blue)
            }
        })*
    };
}

#[cfg(feature = "bevy")]
bevy_colours!(
    Color, LinearRgba, Srgba, Hsla, Hsva, Hwba, Laba, Lcha, Oklaba, Oklcha, Okhsla, Okhsva, Okhwba,
    Xyza
);
