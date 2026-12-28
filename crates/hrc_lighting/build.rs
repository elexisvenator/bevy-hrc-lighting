//! Compiles the WESL shaders in `src/gpu/shaders` to WGSL in `OUT_DIR`.
//!
//! Each entry in `SHADERS` is one variant of a main module (one with entry
//! points): the file it starts from and the `@if` conditions turned on. The
//! modules it imports are pulled in by the compiler. `src/gpu/shaders.rs`
//! includes the results with `include_str!`.

use std::path::Path;

use wesl::{CompileOptions, Compiler, Features};

struct Shader {
    /// Output name: `OUT_DIR/<name>.wgsl`.
    name: &'static str,
    /// Main module file stem in `src/gpu/shaders`.
    main: &'static str,
    /// `@if` conditions turned on. All others are off.
    features: &'static [&'static str],
}

/// The HRC passes, in the order they run (bar the sun pass, which runs
/// first). The passes that store rays, cones or the fluence, and the sun
/// pass, come in two variants: f32 storage, and half floats (`f16`). Those
/// that store cones or the fluence also come with how far light spreads
/// (`spread`).
const SHADERS: &[Shader] = &[
    Shader {
        name: "trace",
        main: "trace",
        features: &[],
    },
    Shader {
        name: "trace_f16",
        main: "trace",
        features: &["f16"],
    },
    Shader {
        name: "extend",
        main: "extend",
        features: &[],
    },
    Shader {
        name: "extend_f16",
        main: "extend",
        features: &["f16"],
    },
    Shader {
        name: "merge",
        main: "merge",
        features: &[],
    },
    Shader {
        name: "merge_f16",
        main: "merge",
        features: &["f16"],
    },
    Shader {
        name: "merge_spread",
        main: "merge",
        features: &["spread"],
    },
    Shader {
        name: "merge_f16_spread",
        main: "merge",
        features: &["f16", "spread"],
    },
    Shader {
        name: "accumulate",
        main: "accumulate",
        features: &[],
    },
    Shader {
        name: "accumulate_f16",
        main: "accumulate",
        features: &["f16"],
    },
    Shader {
        name: "accumulate_spread",
        main: "accumulate",
        features: &["spread"],
    },
    Shader {
        name: "accumulate_f16_spread",
        main: "accumulate",
        features: &["f16", "spread"],
    },
    Shader {
        name: "beams",
        main: "beams",
        features: &[],
    },
    Shader {
        name: "beams_f16",
        main: "beams",
        features: &["f16"],
    },
    Shader {
        name: "beams_spread",
        main: "beams",
        features: &["spread"],
    },
    Shader {
        name: "beams_f16_spread",
        main: "beams",
        features: &["f16", "spread"],
    },
    Shader {
        name: "resolve",
        main: "resolve",
        features: &[],
    },
    Shader {
        name: "resolve_f16",
        main: "resolve",
        features: &["f16"],
    },
    Shader {
        name: "resolve_spread",
        main: "resolve",
        features: &["spread"],
    },
    Shader {
        name: "resolve_f16_spread",
        main: "resolve",
        features: &["f16", "spread"],
    },
    // Direct sunlight, before the quadrants. Its output texture is a
    // scene texture, in the storage's format.
    Shader {
        name: "sun",
        main: "sun",
        features: &[],
    },
    Shader {
        name: "sun_f16",
        main: "sun",
        features: &["f16"],
    },
    // Bounce light, after the sun: also a scene texture.
    Shader {
        name: "bounce",
        main: "bounce",
        features: &[],
    },
    Shader {
        name: "bounce_f16",
        main: "bounce",
        features: &["f16"],
    },
    // Not HRC passes: draw the scene inputs from shapes and layers.
    Shader {
        name: "paint",
        main: "paint",
        features: &[],
    },
    Shader {
        name: "layer",
        main: "layer",
        features: &[],
    },
    // Not an HRC pass: applies the light to a rendered view.
    Shader {
        name: "composite",
        main: "composite",
        features: &[],
    },
];

fn main() {
    let dir = Path::new("src/gpu/shaders");
    // Rerun when any shader changes, including a new file that a main module
    // starts importing.
    println!("cargo::rerun-if-changed={}", dir.display());

    for shader in SHADERS {
        let mut features = Features::new();
        for flag in shader.features {
            features.set(flag, true);
        }
        let compiler = Compiler::new(CompileOptions {
            features,
            ..Default::default()
        });
        let path = dir.join(format!("{}.wesl", shader.main));
        let result = compiler
            .compile(&path)
            .unwrap_or_else(|e| panic!("WESL error in {}:\n{e}", path.display()));
        result.emit_rerun_if_changed();
        result.write_artifact(shader.name);
    }
}
