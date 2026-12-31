// The scene as the passes read it, per world cell: bound in group 1, which
// holds the per-frame inputs. The sun pass reads the painter's own
// absorption, whose alpha is 1 in open space and 0 elsewhere, and what comes
// after reads what `prepare.wesl` makes of it all: the emission with all that
// surfaces send on added, and in alpha how much of the sun the cell sees; the
// absorption, and in alpha whether it's open space, negative if it glows.

/// The absorption's alpha in open space, and elsewhere.
const OPEN: f32 = 1.0;
const OTHER: f32 = 0.5;

@group(1) @binding(0) var emission_map: texture_2d<f32>;
@group(1) @binding(1) var absorption_map: texture_2d<f32>;

fn emission(world: vec2<i32>) -> vec3<f32> {
    return textureLoad(emission_map, world, 0).rgb;
}

/// How much of the sun's light reaches a cell.
fn sunlit(world: vec2<i32>) -> f32 {
    return textureLoad(emission_map, world, 0).a;
}

fn absorption(world: vec2<i32>) -> vec3<f32> {
    return textureLoad(absorption_map, world, 0).rgb;
}

/// Absorption in `.rgb`; for `.a`, see the top.
fn absorption_and_open(world: vec2<i32>) -> vec4<f32> {
    return textureLoad(absorption_map, world, 0);
}

/// Whether a world cell is open space.
fn open(world: vec2<i32>) -> bool {
    return abs(textureLoad(absorption_map, world, 0).a) > 0.75;
}
