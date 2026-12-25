// The scene's input textures: emission and absorption per cell, RGB, in
// world cells. Bound in group 1, which holds the per-frame inputs.
//
// With the sun on, the emission texture is the sun pass's output: the
// scene's emission plus the sun's bounce, with each cell's visibility of the
// sun in alpha (`sun.wesl`).

@group(1) @binding(0) var emission_map: texture_2d<f32>;
@group(1) @binding(1) var absorption_map: texture_2d<f32>;

fn emission(world: vec2<i32>) -> vec3<f32> {
    return textureLoad(emission_map, world, 0).rgb;
}

/// How much of the sun's light reaches a cell: the emission texture's alpha
/// when the sun pass wrote it.
fn sunlit(world: vec2<i32>) -> f32 {
    return textureLoad(emission_map, world, 0).a;
}

fn absorption(world: vec2<i32>) -> vec3<f32> {
    return textureLoad(absorption_map, world, 0).rgb;
}

/// Absorption in `.rgb`; `.a` is 1 in open space, else 0.
fn absorption_and_open(world: vec2<i32>) -> vec4<f32> {
    return textureLoad(absorption_map, world, 0);
}

/// Whether a world cell is open space: the absorption texture's alpha.
fn open(world: vec2<i32>) -> bool {
    return textureLoad(absorption_map, world, 0).a > 0.5;
}
