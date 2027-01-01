//! Each feature's sample, with it and without.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

/// A feature, and its scene.
pub struct Feature {
    pub name: &'static str,
    /// Spawns the scene with the feature on.
    pub with: fn(&mut World),
    /// The same without.
    pub without: fn(&mut World),
    /// Whether it should look different. What only saves time shouldn't.
    #[allow(dead_code, reason = "only the test goes by it")]
    pub shows: bool,
}

/// Declares each feature's module, and lists them.
macro_rules! features {
    ($($name:ident $shows:literal,)*) => {
        $(pub mod $name;)*
        /// Every feature, in the guide's order.
        pub const FEATURES: &[Feature] = &[$(Feature {
            name: stringify!($name),
            with: |world| run(world, $name::with),
            without: |world| run(world, $name::without),
            shows: $shows,
        }),*];
    };
}

features! {
    bounce true,
    glass true,
    fog true,
    sunlight true,
    skylight true,
    aimed true,
    steady true,
    range true,
    direction true,
    normal_maps true,
    materials true,
    weather true,
    emissive true,
    occlusion true,
    low_shadows true,
    follow true,
    canvas true,
    digging true,
    smoke true,
    mask true,
    unlit_space true,
    layers true,
    bloom true,
    upscale true,
    glow_image true,
    blur true,
    near_field true,
    only_seen false,
}

/// Runs a sample as a startup system would be.
pub fn run<M>(world: &mut World, sample: impl IntoSystem<(), (), M> + 'static) {
    world.run_system_once(sample).expect("the sample runs");
}
