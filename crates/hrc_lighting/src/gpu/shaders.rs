//! WGSL compiled from the WESL sources in `shaders/` by `build.rs`: one
//! shader per HRC pass, each with a `main` entry point, in variants by how
//! things are stored and what is.

macro_rules! compiled {
    ($name:literal) => {
        include_str!(concat!(env!("OUT_DIR"), "/", $name, ".wgsl"))
    };
}

/// The passes' shaders for one way of storing rays and cones.
#[derive(Clone, Copy, Debug)]
pub struct Passes {
    /// Trace levels 0 to 2 directly.
    pub trace: &'static str,
    /// Build each higher ray level from the one below.
    pub extend: &'static str,
    /// Merge cones down from the top level.
    pub merge: &'static str,
    /// Add one quadrant's light to every cell.
    pub accumulate: &'static str,
    /// Add light that shines one way.
    pub beams: &'static str,
    /// Blur and write the output texture.
    pub resolve: &'static str,
    /// Direct sunlight, before the quadrants (in the scene texture format).
    pub sun: &'static str,
    /// Bounce light, after the sun (in the scene texture format).
    pub bounce: &'static str,
}

/// Rays, cones and the fluence stored as f32, matching the CPU to float
/// rounding.
pub const F32: Passes = Passes {
    trace: compiled!("trace"),
    extend: compiled!("extend"),
    merge: compiled!("merge"),
    accumulate: compiled!("accumulate"),
    beams: compiled!("beams"),
    resolve: compiled!("resolve"),
    sun: compiled!("sun"),
    bounce: compiled!("bounce"),
};

/// Rays, cones and the fluence packed to half floats (`@if(f16)`).
pub const F16: Passes = Passes {
    trace: compiled!("trace_f16"),
    extend: compiled!("extend_f16"),
    merge: compiled!("merge_f16"),
    accumulate: compiled!("accumulate_f16"),
    beams: compiled!("beams_f16"),
    resolve: compiled!("resolve_f16"),
    sun: compiled!("sun_f16"),
    bounce: compiled!("bounce_f16"),
};

/// [`F32`], with how far each quadrant's light spreads (`@if(spread)`).
pub const F32_SPREAD: Passes = Passes {
    merge: compiled!("merge_spread"),
    accumulate: compiled!("accumulate_spread"),
    beams: compiled!("beams_spread"),
    resolve: compiled!("resolve_spread"),
    ..F32
};

/// [`F16`], with how far each quadrant's light spreads.
pub const F16_SPREAD: Passes = Passes {
    merge: compiled!("merge_f16_spread"),
    accumulate: compiled!("accumulate_f16_spread"),
    beams: compiled!("beams_f16_spread"),
    resolve: compiled!("resolve_f16_spread"),
    ..F16
};

impl Passes {
    /// The passes for half floats or not (`f16`), with how far light spreads
    /// or not (`spread`), with light that shines one way or not (`aimed`).
    pub fn new(f16: bool, spread: bool, aimed: bool) -> Self {
        let passes = match (f16, spread) {
            (false, false) => F32,
            (true, false) => F16,
            (false, true) => F32_SPREAD,
            (true, true) => F16_SPREAD,
        };
        if !aimed {
            return passes;
        }
        let (trace, extend) = if f16 {
            (compiled!("trace_f16_aimed"), compiled!("extend_f16_aimed"))
        } else {
            (compiled!("trace_aimed"), compiled!("extend_aimed"))
        };
        let (merge, accumulate) = match (f16, spread) {
            (false, false) => (compiled!("merge_aimed"), compiled!("accumulate_aimed")),
            (true, false) => (
                compiled!("merge_f16_aimed"),
                compiled!("accumulate_f16_aimed"),
            ),
            (false, true) => (
                compiled!("merge_spread_aimed"),
                compiled!("accumulate_spread_aimed"),
            ),
            (true, true) => (
                compiled!("merge_f16_spread_aimed"),
                compiled!("accumulate_f16_spread_aimed"),
            ),
        };
        Self {
            trace,
            extend,
            merge,
            accumulate,
            ..passes
        }
    }
}

/// Applies a grid's light to a rendered view: a full-screen triangle
/// (`vertex`) and the lit colour (`fragment`). Used by the Bevy plugin.
pub const COMPOSITE: &str = compiled!("composite");

/// Draws shapes into a grid's emission and absorption (`shape_vertex`,
/// `shape_fragment`). Used by [`Painter`](super::paint::Painter).
pub const PAINT: &str = compiled!("paint");

/// Draws a layer into a grid's emission and absorption (`layer_vertex`,
/// `layer_fragment`).
pub const LAYER: &str = compiled!("layer");

/// One of the crate's shaders on `device`, without the counter wgpu
/// otherwise adds to every loop in case it never ends.
pub fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    let mut checks = wgpu::ShaderRuntimeChecks::checked();
    checks.force_loop_bounding = false;
    let descriptor = wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    };
    // SAFETY: every loop in these shaders counts up to a constant or to a
    // number the engine passes in, so they all end; the other checks stay.
    unsafe { device.create_shader_module_trusted(descriptor, checks) }
}

impl Passes {
    /// Every shader, by name.
    pub fn all(&self) -> [(&'static str, &'static str); 8] {
        [
            ("trace", self.trace),
            ("extend", self.extend),
            ("merge", self.merge),
            ("accumulate", self.accumulate),
            ("beams", self.beams),
            ("resolve", self.resolve),
            ("sun", self.sun),
            ("bounce", self.bounce),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga;

    /// Parses and validates WGSL with naga, as wgpu would, without a GPU.
    fn validate(name: &str, source: &str, capabilities: naga::valid::Capabilities) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{name} does not parse:\n{}", e.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} is invalid:\n{}", e.emit_to_string(source)));
    }

    /// The f32 passes need nothing past the defaults; the f16 ones need only
    /// what `DownlevelFlags::SHADER_F16_IN_F32` grants (`Storage::best`).
    #[test]
    fn every_shader_is_valid_wgsl() {
        use naga::valid::Capabilities;
        let both = [false, true];
        for (spread, aimed) in both.into_iter().flat_map(|s| both.map(|a| (s, a))) {
            for (name, source) in Passes::new(false, spread, aimed).all() {
                validate(name, source, Capabilities::default());
            }
            for (name, source) in Passes::new(true, spread, aimed).all() {
                let caps = Capabilities::default() | Capabilities::SHADER_FLOAT16_IN_FLOAT32;
                validate(name, source, caps);
            }
        }
        validate("composite", COMPOSITE, Capabilities::default());
        validate("paint", PAINT, Capabilities::default());
        validate("layer", LAYER, Capabilities::default());
    }

    /// The shared modules are inlined into each pass, which is plain WGSL.
    #[test]
    fn imports_are_inlined() {
        for (name, source) in F32.all().into_iter().chain(F16.all()) {
            assert!(!source.contains("import "), "{name} still imports");
            assert!(source.contains("fn main"), "{name} has no entry point");
        }
        assert!(F32.trace.contains("through_cell"), "{}", F32.trace);
    }

    /// Without `spread`, nothing is worked out or bound for it.
    #[test]
    fn only_spread_variants_spread() {
        let writes = |passes: Passes| passes.resolve.contains("rgba8unorm");
        assert!(!writes(F32) && !writes(F16) && writes(F32_SPREAD) && writes(F16_SPREAD));
        for passes in [F32, F16] {
            for (name, source) in passes.all() {
                assert!(!source.contains("mat2x3"), "{name} holds spread");
            }
        }
    }

    /// Without `aimed`, nothing is worked out or bound for it.
    #[test]
    fn only_aimed_variants_aim() {
        for f16 in [false, true] {
            for spread in [false, true] {
                let aims = |aimed: bool| {
                    let passes = Passes::new(f16, spread, aimed).all();
                    passes.map(|(_, source)| source.contains("tag_map"))
                };
                assert_eq!(aims(false), [false; 8]);
                let [trace, _, merge, accumulate, ..] = aims(true);
                assert!(trace && merge && accumulate);
            }
        }
    }

    /// `@if(f16)` picks the packed storage.
    #[test]
    fn f16_variant_packs_half_floats() {
        for (name, source) in F16.all().into_iter().take(4) {
            assert!(source.contains("pack2x16float"), "{name} doesn't pack");
        }
        for (name, source) in F32.all() {
            assert!(!source.contains("pack2x16float"), "{name} packs");
        }
    }
}
