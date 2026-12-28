//! Compiles the WESL shaders in `src/gpu/shaders` to WGSL in `OUT_DIR`.
//!
//! Each entry in `SHADERS` is a main module (one with entry points) and the
//! `@if` conditions it comes in variants for. The modules it imports are
//! pulled in by the compiler. `src/gpu/shaders.rs`
//! includes the results with `include_str!`.

use std::path::Path;

use wesl::{CompileOptions, Compiler, Features};

/// A main module's file stem in `src/gpu/shaders`, and the `@if` conditions
/// it's compiled with and without, in every combination, all others off. Each
/// result is `OUT_DIR/<main>[_<condition>…].wgsl`, with those that are on, in
/// this order: half floats (`f16`), how far light spreads (`spread`), and
/// light that shines one way (`aimed`).
type Shader = (&'static str, &'static [&'static str]);

/// The HRC passes, in the order they run (bar the sun and bounce passes,
/// which run first, and whose output textures are scene textures in the
/// storage's format).
const SHADERS: &[Shader] = &[
    ("trace", &["f16", "aimed"]),
    ("extend", &["f16", "aimed"]),
    ("merge", &["f16", "spread", "aimed"]),
    ("accumulate", &["f16", "spread", "aimed"]),
    ("beams", &["f16", "spread"]),
    ("resolve", &["f16", "spread"]),
    ("sun", &["f16"]),
    ("bounce", &["f16"]),
    // Not HRC passes: draw the scene inputs from shapes and layers.
    ("paint", &[]),
    ("layer", &[]),
    // Not an HRC pass: applies the light to a rendered view.
    ("composite", &[]),
];

fn main() {
    let dir = Path::new("src/gpu/shaders");
    // Rerun when any shader changes, including a new file that a main module
    // starts importing.
    println!("cargo::rerun-if-changed={}", dir.display());

    for &(main, conditions) in SHADERS {
        for on in 0..1u32 << conditions.len() {
            let mut name = main.to_string();
            let mut features = Features::new();
            for (i, condition) in conditions.iter().enumerate() {
                if on >> i & 1 == 1 {
                    name = format!("{name}_{condition}");
                    features.set(condition, true);
                }
            }
            let compiler = Compiler::new(CompileOptions {
                features,
                ..Default::default()
            });
            let path = dir.join(format!("{main}.wesl"));
            let result = compiler
                .compile(&path)
                .unwrap_or_else(|e| panic!("WESL error in {}:\n{e}", path.display()));
            result.emit_rerun_if_changed();
            result.write_artifact(&name);
        }
    }
}
