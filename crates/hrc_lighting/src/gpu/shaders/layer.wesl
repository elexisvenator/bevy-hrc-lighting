// Draws a layer into a grid's scene inputs: an image of materials per
// world unit stretched over a world rectangle, added into the emission,
// absorption and surface textures (render targets one cell a pixel).
// Matches `Painting::draw_layer` in `shapes.rs` for emission and
// absorption; the emission's alpha is scattering per world unit.

import package::targets::Targets;

/// Where the grid's cells fall on a layer's texels (`Footprint` on the
/// CPU), and the cell size the layer's materials are multiplied by.
struct Layer {
    origin: vec2<f32>,
    per_cell: vec2<f32>,
    cell_size: f32,
}

/// The weight of a texel that isn't opaque at all against a wall's in the
/// surface (as in `shapes.rs`): it only counts where nothing opaque does.
const LEAST_SURFACE: f32 = 1.0 / 256.0;

@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var layer_emission: texture_2d<f32>;
@group(0) @binding(2) var layer_absorption: texture_2d<f32>;
/// Albedo in `.rgb` and its weight (how much of the texel has a surface) in
/// `.a`; a texel of zeros where the layer has none.
@group(0) @binding(3) var layer_surface: texture_2d<f32>;

/// One triangle that covers the grid.
@vertex
fn layer_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4(uv * 2.0 - 1.0, 0.0, 1.0);
}

/// The mean of the layer's texels over the cell's square, each weighted by
/// how much of it it covers.
@fragment
fn layer_fragment(@builtin(position) position: vec4<f32>) -> Targets {
    let cell = floor(position.xy);
    let lo = layer.origin + cell * layer.per_cell;
    let hi = lo + layer.per_cell;
    let dims = vec2<i32>(textureDimensions(layer_emission));
    // Texels outside the layer add nothing.
    let first = max(vec2<i32>(floor(lo)), vec2(0));
    let last = min(max(vec2<i32>(ceil(hi)) - 1, vec2<i32>(floor(lo))), dims - 1);
    if any(first > last) {
        discard;
    }
    // The surface texture may be a single texel standing for none.
    let has_surface = all(textureDimensions(layer_surface) == vec2<u32>(dims));
    var emission = vec4(0.0);
    var absorption = vec4(0.0);
    var surface = vec4(0.0);
    for (var ty = first.y; ty <= last.y; ty++) {
        let h = max(min(hi.y, f32(ty) + 1.0) - max(lo.y, f32(ty)), 0.0);
        for (var tx = first.x; tx <= last.x; tx++) {
            let w = max(min(hi.x, f32(tx) + 1.0) - max(lo.x, f32(tx)), 0.0);
            let texel = vec2(tx, ty);
            emission += textureLoad(layer_emission, texel, 0) * (w * h);
            let a = textureLoad(layer_absorption, texel, 0);
            absorption += a * (w * h);
            if has_surface {
                // By how opaque it is too: it's walls that bounce light, so
                // a wall's cell takes the wall's colour, not the floor's
                // beside it.
                let through = exp(-a.rgb * layer.cell_size);
                let opaque = 1.0 - max(through.r, max(through.g, through.b));
                let s = textureLoad(layer_surface, texel, 0);
                surface += vec4(s.rgb, 1.0) * (s.a * max(opaque, LEAST_SURFACE) * w * h);
            }
        }
    }
    let area = layer.per_cell.x * layer.per_cell.y;
    // Emission, absorption and scattering are per world unit; openness and
    // surface weight are not.
    let scale = vec4(vec3(layer.cell_size), 1.0) / area;
    return Targets(emission * layer.cell_size / area, absorption * scale, surface / area);
}
