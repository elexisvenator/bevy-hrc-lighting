// Applies a grid's light to a rendered view: a full-screen pass that reads
// the view's colour (the scene's albedo) and writes it lit. It knows nothing
// of Bevy: the caller passes the matrix from clip space to grid cells.
//
// Light is fluence / 2π, so a cell lit evenly from every side by radiance 1
// gets light 1. Wall-aware upscaling blends the four nearest cells, each
// weighted by how much light gets from the pixel to that cell's centre, so a
// thin wall never lets light through. Walls don't lend their own light,
// which is dark inside: a pixel inside one takes the light on its side, so a
// wall thinner than a cell shows as thin as it's drawn, lit from each side.
// How much each cell blocks comes with its light (`resolve.wesl`), so all
// this reads four texels. Lamps block nothing there: they're dense too, but
// as bright inside as they look.
// Where all four are dense or blocked (floor between a wall cell's middle
// and the wall, or by a corner), it looks one ring of cells further out, and
// deeper in a wall than that it's dark.
//
// Ambient occlusion takes three passes of its own before that one, at half
// the view's resolution: `heights` finds how high everything stands,
// `occlude` gathers it, each pixel of a 4×4 block looking in different
// directions, and `soften` averages the blocks, which `fragment` smooths up
// to full resolution.
//
// Things that don't reach the ceiling (tables, crates, people) aren't in the
// grid, so they block none of its light. They cast short shadows here
// instead: from each pixel, a line climbs towards the light, and whatever in
// the height map stands above it is in the way. A shadow is so as long as
// what casts it is high above what it falls on, and nothing falls on
// anything as high. Each quadrant's light casts one of its own, taking only
// that quadrant's light, in two passes like ambient occlusion's
// (`cast_shadows`, `soften_shadows`). The sun's is crisp, so `fragment` casts
// it, at full resolution.

import package::wedges::unpack_light;

/// The pass's constants. 256 bytes; the CPU side writes the same layout.
struct Composite {
    /// Clip space to grid cells: x right, y down, cell (0, 0) at the top
    /// left, one unit per cell.
    grid_from_clip: mat4x4<f32>,
    /// The view in target pixels: x, y, width, height.
    viewport: vec4<f32>,
    /// Light outside the grid, RGB; `.w` is 1 to show open space unlit.
    outside: vec4<f32>,
    /// Grid size in cells: across, down.
    size: vec2<u32>,
    /// What to show: `LIT`, `LIGHT`, `EMISSION` or `ABSORPTION`.
    view: u32,
    /// `NEAREST`, `BILINEAR` or `WALL_AWARE`.
    upscale: u32,
    /// Scales the light.
    exposure: f32,
    /// Scales each cell's own glow.
    glow: f32,
    /// 1 if `glow_map` holds the glow over `glow_rect` (at any resolution),
    /// 0 to take it from each cell's emission and absorption.
    glow_image: u32,
    /// How much of the target this grid's pass makes: 1, or a share of
    /// a crossfade, the other grid's pass adding the rest.
    weight: f32,
    /// The glow image's top left corner in grid cells (`.xy`), and one
    /// over its width and height in cells (`.zw`).
    glow_rect: vec4<f32>,
    /// 1 if `mask_map` says how much of each pixel is lit (red, over the
    /// viewport), the rest showing as drawn; 0 to light every pixel.
    masked: u32,
    /// What shading has to go on: `SHADED` and the other flags below.
    surfaces: u32,
    /// How anisotropic brushed surfaces are, 0 to 1.
    brushing: f32,
    /// How far each quadrant's light turns from its wedge's middle to where
    /// it comes from, 0 to 1 (`Shading::lean`).
    lean: f32,
    /// Shading: how high light stands per unit across, the highlights'
    /// scale, a normal map's height of 1 in pixels, and walls' height in
    /// pixels.
    shade: vec4<f32>,
    /// Shading: ambient occlusion's strength, its radius in pixels, grid
    /// cells per pixel, and how much darker wet surfaces are.
    shade2: vec4<f32>,
    /// Shading: dirt's colour, and how much of a surface's own glow it
    /// hides.
    dirt: vec4<f32>,
    /// Shadows of what stands in the height map: how much of the light they
    /// take, their length per unit of height by lamps and by the sun, and how
    /// soft lamps' are (`Shading::shadow_softness`).
    shadow: vec4<f32>,
    /// The sun's fluence in full sun, `.rgb`.
    sun_light: vec4<f32>,
    /// Towards the sun, in the grid's frame: `.xy`. `.z` is how many pixels
    /// across `nearby_map`'s tiles are, a power of two from 4.
    sun_toward: vec4<f32>,
}

/// Shade each pixel by what it's made of.
const SHADED: u32 = 1u;
/// `direction_map` holds each cell's light from each quadrant.
const SHARES: u32 = 2u;
/// `normals_map` holds normals (`.rg`) and height (`.b`).
const NORMALS: u32 = 4u;
/// `material_map` holds roughness, metalness and brushing.
const MATERIAL: u32 = 8u;
/// `weather_map` holds wetness and dirt.
const WEATHER: u32 = 16u;
/// `emissive_map` holds what surfaces show of themselves.
const EMISSIVE: u32 = 32u;
/// `occlusion_map` holds ambient occlusion.
const OCCLUDED: u32 = 64u;
/// Some of the light has bounced off walls.
const BOUNCED: u32 = 128u;
/// `shadow_map` holds shadows of what stands in the height map.
const SHADOWED: u32 = 256u;
/// `sunlit_map` holds how much of the sun each cell sees.
const SUNLIT: u32 = 512u;
/// The grid keeps how far its light spreads (`Settings::spread`).
const SPREAD: u32 = 1024u;

const LIT: u32 = 0u;
const LIGHT: u32 = 1u;
const EMISSION: u32 = 2u;
const ABSORPTION: u32 = 3u;

const NEAREST: u32 = 0u;
const BILINEAR: u32 = 1u;
const WALL_AWARE: u32 = 2u;

const TAU: f32 = 6.283185307179586;
/// The weight of the four nearest samples under which a pixel also looks
/// at the cells around them, all of them below none.
const NEAR_ENOUGH: f32 = 0.01;
/// What an open cell that doesn't touch a pixel's own counts for in
/// `wide_light`, next to one that does: only where there's nothing else.
const FAR_SHARE: f32 = 1e-3;
/// The weight of the open cells round a pixel deep in a wall, none of them
/// touching its cell, under which it goes dark: a straight wall's face is 1¼
/// cells off.
const FAR_ENOUGH: f32 = 0.25;
/// What cells deep in walls all block more than, of which nothing shows.
const OPAQUE: f32 = 30.0;
/// From here up, a cell has a wall in it, and as much again if it's all wall
/// (`resolve.wesl`).
const WALL: f32 = 1000.0;

@group(0) @binding(0) var<uniform> params: Composite;
@group(0) @binding(1) var colour_map: texture_2d<f32>;
/// Each cell's fluence, and how much it blocks in `.a`: an optical depth, none
/// in bright lamps and negative in dim ones, and in walls `WALL` or more.
@group(0) @binding(2) var fluence_map: texture_2d<f32>;
@group(0) @binding(3) var emission_map: texture_2d<f32>;
@group(0) @binding(4) var absorption_map: texture_2d<f32>;
/// The glow image, or any texture when `glow_image` is 0.
@group(0) @binding(5) var glow_map: texture_2d<f32>;
/// The light mask, or any texture when `masked` is 0.
@group(0) @binding(6) var mask_map: texture_2d<f32>;
/// Each cell's light from `+x`, `+y` (down), `−x`, `−y` (`wedges.wesl`),
/// with `SHARES`.
@group(0) @binding(7) var direction_map: texture_2d<u32>;
/// The surface maps over the viewport, each any texture without its flag.
@group(0) @binding(8) var normals_map: texture_2d<f32>;
@group(0) @binding(9) var material_map: texture_2d<f32>;
@group(0) @binding(10) var weather_map: texture_2d<f32>;
@group(0) @binding(11) var emissive_map: texture_2d<f32>;
/// The luminance of each light in `direction_map` times the average sine of
/// the angle it comes from, from the quadrant's middle towards the next
/// one's.
@group(0) @binding(12) var tilt_map: texture_2d<f32>;
/// Ambient occlusion over the viewport at half its resolution: how much of
/// the sky is hidden (`.r`), and how high the surface it was found for
/// stands (`.g`), in pixels. `occlude`'s output in `soften`, and
/// `soften`'s in `fragment`, there any texture without `OCCLUDED`.
@group(0) @binding(13) var occlusion_map: texture_2d<f32>;
/// How high what might hide some sky stands, in pixels, on average over each
/// 2×2 of the viewport's pixels (`.r`), and the same leaving out walls, or
/// `IN_WALL` in them (`.g`): `heights`' output, for `occlude` and
/// `cast_shadows`.
@group(0) @binding(14) var height_map: texture_2d<f32>;
/// Each cell's visibility of the sun in `.a`, with `SUNLIT`.
@group(0) @binding(15) var sunlit_map: texture_2d<f32>;
/// How much of each quadrant's light, the sun's aside, gets past what stands
/// in the height map, at half the viewport's resolution: `cast_shadows`'
/// output in `soften_shadows`, and `soften_shadows`' in `fragment`, there any
/// texture without `SHADOWED`.
@group(0) @binding(16) var shadow_map: texture_2d<f32>;
/// How far each quadrant's light spreads round where it comes from, but for
/// the sun's: the standard deviation of its sine, over `MOST_SINE`. Only
/// `cast_shadows` reads it, with `SPREAD`.
@group(0) @binding(17) var spread_map: texture_2d<f32>;
/// For each tile of the viewport (`sun_toward.z` pixels across), what there
/// may be near its pixels: `nearby`'s output, a `Nearby`. In `nearby` itself
/// it's `tallest`'s: how high the highest thing in the tile stands, with walls
/// (`.r`) and without (`.g`).
@group(0) @binding(18) var nearby_map: texture_2d<f32>;
/// For reading four texels at once.
@group(0) @binding(19) var texels: sampler;

/// What makes `upscaled_wedges` each quadrant's share of the light at the
/// pixel, by channel: one over their sum, before any shadows.
var<private> upscaled_scale: vec3<f32>;
/// The sine of the angle each quadrant's light comes from, from its middle
/// towards the next one's, as far as `params.lean` says.
var<private> upscaled_sines: vec4<f32>;
/// How much each quadrant's light blurs its highlights, for coming from all
/// across the quadrant rather than one place: added to roughness squared.
var<private> upscaled_blurs: vec4<f32>;
/// How much each of the four cells round the pixel blocks: `blocks_round`,
/// as `upscaled` read them.
var<private> upscaled_blocks: vec4<f32>;
/// The light from each quadrant, a column each, and its tilts, the sun's too,
/// and how much of the sun is seen, blended as `upscaled` last blended all of
/// the light. `take_shadows` takes what's in shadow from the light.
var<private> upscaled_wedges: mat4x3<f32>;
var<private> upscaled_tilts: vec4<f32>;
var<private> upscaled_sun: f32;
/// How much each of the four cells round the pixel counted for them, or
/// nothing where only its own did.
var<private> upscaled_weights: vec4<f32>;

struct Varyings {
    @builtin(position) position: vec4<f32>,
}

/// One triangle that covers the screen.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Varyings {
    let uv = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return Varyings(vec4(uv * 2.0 - 1.0, 0.0, 1.0));
}

fn clamp_cell(cell: vec2<i32>) -> vec2<i32> {
    return clamp(cell, vec2(0), vec2<i32>(params.size) - 1);
}

fn cell_of(g: vec2<f32>) -> vec2<i32> {
    return clamp_cell(vec2<i32>(floor(g)));
}

/// A cell's light, and how much it blocks in `.a`, negative in lamps.
fn light_at(cell: vec2<i32>) -> vec4<f32> {
    return textureLoad(fluence_map, clamp_cell(cell), 0) * vec4(vec3(1.0 / TAU), 1.0);
}

/// The top left of the four cells whose centres are round `g`.
fn round_from(g: vec2<f32>) -> vec2<i32> {
    return vec2<i32>(floor(g - 0.5));
}

/// How much each of the 2 × 2 cells from `base` blocks, row by row.
fn blocks_round(base: vec2<i32>) -> vec4<f32> {
    // Row by row, where a gather goes round anticlockwise from the bottom left.
    return textureGather(3, fluence_map, texels, vec2<f32>(base + 1) / vec2<f32>(params.size)).wzxy;
}

/// The bilinear weights at `f` between the 2 × 2 cells, row by row.
fn bilinear(f: vec2<f32>) -> vec4<f32> {
    let g = 1.0 - f;
    return vec4(g.x * g.y, f.x * g.y, g.x * f.y, f.x * f.y);
}

fn tilts_at(cell: vec2<i32>) -> vec4<f32> {
    if params.lean <= 0.0 && !has(SHADOWED) {
        return vec4(0.0);
    }
    return textureLoad(tilt_map, clamp_cell(cell), 0);
}

/// The light from each quadrant, a column each.
fn wedges_at(cell: vec2<i32>) -> mat4x3<f32> {
    let w = textureLoad(direction_map, clamp_cell(cell), 0);
    return mat4x3(unpack_light(w.x), unpack_light(w.y), unpack_light(w.z), unpack_light(w.w));
}

/// How much of the sun a cell sees, 0 to 1.
fn sunlit_at(cell: vec2<i32>) -> f32 {
    if !has(SUNLIT) {
        return 0.0;
    }
    return textureLoad(sunlit_map, clamp_cell(cell), 0).r;
}

/// Sets `upscaled_wedges` and `upscaled_sines` from the light from each
/// quadrant and its tilts.
fn set_upscaled(wedges: mat4x3<f32>, tilts: vec4<f32>) {
    upscaled_tilts = tilts;
    upscaled_wedges = wedges;
    // Rows are channels, so this is each column's luminance.
    let luminances = vec3(0.2126, 0.7152, 0.0722) * wedges;
    upscaled_sines = clamp(params.lean * tilts / max(luminances, vec4(1e-7)), vec4(-1.0), vec4(1.0));
    if !has(BOUNCED) {
        return;
    }
    // Next to a lamp's light, a dim quadrant's is mostly off walls, unless it
    // comes from the quadrant's edge: that's the lamp again, straddling it.
    let most = max(max(luminances.x, luminances.y), max(luminances.z, luminances.w));
    upscaled_blurs = ROUND_BLUR
        * (1.0 - smoothstep(vec4(0.05), vec4(0.2), luminances / max(most, 1e-7)))
        * (1.0 - smoothstep(vec4(0.2), vec4(0.5), abs(upscaled_sines)));
}

/// Makes shares of `upscaled_wedges`, with `upscaled_scale`: an even split of a
/// channel with no light. Not for what goes by how much light there is
/// (`cast_shadows`), where that split would be light from all over.
fn set_shares() {
    let w = upscaled_wedges;
    let all = w[0] + w[1] + w[2] + w[3];
    let lit = all > vec3(1e-7);
    upscaled_scale = select(vec3(1.0), 1.0 / max(all, vec3(1e-7)), lit);
    let dark = select(vec3(0.25), vec3(0.0), lit);
    upscaled_wedges = mat4x3(w[0] + dark, w[1] + dark, w[2] + dark, w[3] + dark);
}

/// How much is in the way from `f`, between the centres of the 2 × 2 cells
/// (0 to 1 each way), to each centre, row by row: nothing to its own cell and
/// those beside it, and to the one across the corner, the less of what the
/// two between block. So it only changes at cells' edges, where light has
/// another way round or none.
fn in_the_way(f: vec2<f32>, blocks: vec4<f32>) -> vec4<f32> {
    let right = f.x >= 0.5;
    let down = f.y >= 0.5;
    let between = select(min(blocks.x, blocks.w), min(blocks.y, blocks.z), right == down);
    let across = vec4(right && down, !right && down, right && !down, !right && !down);
    return select(vec4(0.0), vec4(between), across);
}

/// The light at `g` (grid cells), upscaled from the cell centres. With
/// `shares`, also blends the cells' light from each quadrant, and its tilts,
/// the same way, into `upscaled_wedges` and `upscaled_sines`.
fn upscaled(g: vec2<f32>) -> vec3<f32> {
    let base = round_from(g);
    let own = cell_of(g);
    if params.upscale == NEAREST {
        upscaled_blocks = blocks_round(base);
        upscaled_weights = vec4(0.0);
        return light_at(own).rgb;
    }
    // Written out for each of the four, row by row: arrays picked from by a
    // variable are slow on some GPUs.
    let c0 = light_at(base);
    let c1 = light_at(base + vec2(1, 0));
    let c2 = light_at(base + vec2(0, 1));
    let c3 = light_at(base + vec2(1, 1));
    upscaled_blocks = vec4(c0.a, c1.a, c2.a, c3.a);
    let f = g - 0.5 - vec2<f32>(base);
    var weights = bilinear(f);
    if params.upscale == WALL_AWARE && any(upscaled_blocks != vec4(0.0)) {
        let blocks = abs(upscaled_blocks);
        // Blocked on the way, or a wall, whose own light (dark inside) isn't
        // what it shows: a pixel in one looks out of it.
        weights *= exp(-blocks - in_the_way(f, blocks));
    }
    let total = weights.x + weights.y + weights.z + weights.w;
    let sum = weights.x * c0.rgb + weights.y * c1.rgb + weights.z * c2.rgb + weights.w * c3.rgb;
    upscaled_weights = select(vec4(0.0), weights / max(total, 1e-30), total > 1e-6);
    // Fading out where the four samples are all walls or blocked: floor
    // between a wall cell's middle and the wall, or a corner, where the
    // nearest open cells have no bilinear weight.
    let near = smoothstep(0.0, NEAR_ENOUGH, total);
    if near == 1.0 || params.upscale != WALL_AWARE {
        return sum / max(total, 1e-30);
    }
    let wide = wide_light(g);
    if total == 0.0 {
        return wide;
    }
    return mix(wide, sum / total, near);
}

/// Blends the light from each quadrant round `g`, and its tilts, as `upscaled`
/// last blended all of it.
fn upscale_shares(g: vec2<f32>) {
    let w = upscaled_weights;
    let base = round_from(g);
    if any(w > vec4(0.0)) {
        set_upscaled(
            w.x * wedges_at(base) + w.y * wedges_at(base + vec2(1, 0))
                + w.z * wedges_at(base + vec2(0, 1)) + w.w * wedges_at(base + vec2(1, 1)),
            w.x * tilts_at(base) + w.y * tilts_at(base + vec2(1, 0))
                + w.z * tilts_at(base + vec2(0, 1)) + w.w * tilts_at(base + vec2(1, 1)),
        );
        upscaled_sun = w.x * sunlit_at(base) + w.y * sunlit_at(base + vec2(1, 0))
            + w.z * sunlit_at(base + vec2(0, 1)) + w.w * sunlit_at(base + vec2(1, 1));
    } else {
        let own = cell_of(g);
        set_upscaled(wedges_at(own), tilts_at(own));
        upscaled_sun = sunlit_at(own);
    }
}

/// The light at `g` from the 4 × 4 cells around it, for a pixel whose
/// nearest four are walls or blocked: a tent two cells wide, so it has no
/// seams, over the open cells that touch its own (`in_the_way`).
///
/// Where none does, all the open cells lend it theirs, fading out by how far
/// off they are: deep in a wall it's dark. A pixel there may be floor, in the
/// corner where a thin wall meets a thick one, as a light mask shows it, and
/// the nearest open floor's light is the likeliest.
///
/// Holds as little as it can from one cell to the next: a pixel shader is
/// given room for the most it ever holds, so loading all 16 cells at once,
/// a quarter of the reads, made every pixel slower (0.72 to 0.83 ms).
fn wide_light(g: vec2<f32>) -> vec3<f32> {
    let base = round_from(g) - 1;
    // How much each blocks, row by row, lamps too.
    let a = abs(blocks_round(base));
    let b = abs(blocks_round(base + vec2(2, 0)));
    let c = abs(blocks_round(base + vec2(0, 2)));
    let d = abs(blocks_round(base + vec2(2, 2)));
    if all(min(min(a, b), min(c, d)) > vec4(OPAQUE)) {
        return vec3(0.0);
    }
    // Tents two cells wide either side of each centre.
    let steps = vec4(0.5, 1.5, 2.5, 3.5);
    let tx = max(vec4(0.0), 1.0 - abs(f32(base.x) + steps - g.x) / 2.0);
    let ty = max(vec4(0.0), 1.0 - abs(f32(base.y) + steps - g.y) / 2.0);
    // Which of the four the pixel's own is, the second or the third: so what
    // the cells in its row block, and those in its column.
    let own = vec2<i32>(floor(g)) - base;
    let right = own.x == 2;
    let down = own.y == 2;
    let row = select(vec4(a.zw, b.zw), vec4(c.xy, d.xy), down);
    let column = select(vec4(a.y, a.w, c.y, c.w), vec4(b.x, b.z, d.x, d.z), right);
    // Those that touch it.
    let beside_x = select(vec4(1.0, 1.0, 1.0, 0.0), vec4(0.0, 1.0, 1.0, 1.0), right);
    let beside_y = select(vec4(1.0, 1.0, 1.0, 0.0), vec4(0.0, 1.0, 1.0, 1.0), down);
    // Nothing's in the way to those in its own row or column.
    let over = select(row, vec4(0.0), vec4(0, 1, 2, 3) == vec4(own.x));
    let along = select(column, vec4(0.0), vec4(0, 1, 2, 3) == vec4(own.y));
    let blocks = array(vec4(a.xy, b.xy), vec4(a.zw, b.zw), vec4(c.xy, d.xy), vec4(c.zw, d.zw));
    var sum = vec3(0.0);
    var total = 0.0;
    for (var y = 0; y < 4; y++) {
        let reach = FAR_SHARE + beside_y[y] * beside_x * exp(-min(over, vec4(along[y])));
        let weights = ty[y] * tx * exp(-blocks[y]) * reach;
        for (var x = 0; x < 4; x++) {
            if weights[x] > 1e-9 {
                sum += weights[x] * light_at(base + vec2(x, y)).rgb;
            }
        }
        total += dot(weights, vec4(1.0));
    }
    return sum / max(total, 1e-30) * smoothstep(0.0, FAR_ENOUGH * FAR_SHARE, total);
}

/// How open the scene is at `g` (grid cells), 0 to 1: the absorption
/// texture's alpha, bilinear between cell centres, so the edge of a hull
/// is smooth rather than blocky.
fn openness(g: vec2<f32>) -> f32 {
    let base = vec2<i32>(floor(g - 0.5));
    let f = g - 0.5 - vec2<f32>(base);
    let top = mix(open_at(base), open_at(base + vec2(1, 0)), f.x);
    let bottom = mix(open_at(base + vec2(0, 1)), open_at(base + vec2(1, 1)), f.x);
    return mix(top, bottom, f.y);
}

/// A cell's openness, 0 to 1. Shapes add theirs up, so it can be outside
/// that range.
fn open_at(cell: vec2<i32>) -> f32 {
    return clamp(textureLoad(absorption_map, clamp_cell(cell), 0).a, 0.0, 1.0);
}

/// The radiance a cell shows of its own: what it emits across one cell.
fn glow_at(cell: vec2<i32>) -> vec3<f32> {
    let e = textureLoad(emission_map, cell, 0).rgb;
    let a = textureLoad(absorption_map, cell, 0).rgb;
    let absorbed = 1.0 - exp(-a);
    let thick = a > vec3(1e-4);
    return select(e, e * absorbed / select(vec3(1.0), a, thick), thick);
}

fn glow_texel(texel: vec2<i32>, dims: vec2<i32>) -> vec3<f32> {
    return textureLoad(glow_map, clamp(texel, vec2(0), dims - 1), 0).rgb;
}

/// The glow image at `g` (grid cells), bilinear.
fn glow_image_at(g: vec2<f32>) -> vec3<f32> {
    let dims = vec2<i32>(textureDimensions(glow_map));
    let t = (g - params.glow_rect.xy) * params.glow_rect.zw * vec2<f32>(dims) - 0.5;
    let base = vec2<i32>(floor(t));
    let f = t - vec2<f32>(base);
    return mix(
        mix(glow_texel(base, dims), glow_texel(base + vec2(1, 0), dims), f.x),
        mix(glow_texel(base + vec2(0, 1), dims), glow_texel(base + vec2(1, 1), dims), f.x),
        f.y,
    );
}

/// How much of the pixel at `uv` (0 to 1 over the viewport) is lit: the
/// mask's red there. The mask covers the viewport at any size, so it lines
/// up even on the frame a window is resized.
fn mask_at(uv: vec2<f32>) -> f32 {
    let dims = vec2<f32>(textureDimensions(mask_map));
    let texel = vec2<i32>(clamp(uv * dims, vec2(0.0), dims - 1.0));
    return clamp(textureLoad(mask_map, texel, 0).r, 0.0, 1.0);
}

const PI: f32 = 3.141592653589793;
/// The smoothest a highlight gets (GGX alpha) with each quadrant's light
/// coming from its wedge's middle: it could be from anywhere in 90°, so a
/// mirror shows it blurred.
const MIN_ALPHA_WEDGE: f32 = 0.15;
/// The smoothest with light turned to where it comes from (`params.lean`):
/// a roughness of 0.2.
const MIN_ALPHA_LEAN: f32 = 0.04;
/// How much a surface that curves within a pixel blurs its highlight, added
/// to alpha² for each unit² the normal turns by from pixel to pixel, up to
/// `MOST_CURVE_BLUR`. Unblurred, it falls between pixels and flickers as
/// things move. After Tokuyoshi and Kaplanyan, "Improved Geometric Specular
/// Antialiasing" (2019), at twice their strength: theirs still flickered.
const CURVE_BLUR: f32 = 0.64;
const MOST_CURVE_BLUR: f32 = 0.18;
/// How far across the plane the average ray of a 90° wedge points.
const WEDGE_SPREAD: f32 = 0.9;
/// `upscaled_blurs` for light evenly from all across a quadrant.
const ROUND_BLUR: f32 = 0.06;
/// A normal leaning less than this is flat: 8-bit maps have no middle, and
/// store flat as half a step (0.004) either side of it.
const FLAT: f32 = 0.006;
/// Ambient occlusion's samples for each of its pixels: directions, and
/// distances in each.
const AO_DIRECTIONS: i32 = 8;
const AO_RINGS: i32 = 4;
/// How far apart two heights are, as a share of ambient occlusion's radius,
/// before one hardly counts in smoothing the other: so a crate's top and
/// the floor beside it keep to themselves.
const AO_SAME_HEIGHT: f32 = 0.1;
/// `height_map`'s height without walls where there is one.
const IN_WALL: f32 = -1.0;
/// Shadow rays a pixel casts towards each quadrant's light, which
/// `soften_shadows` makes 16 of, and samples along each. Fewer rays averaged
/// over more pixels blurred shadows where they meet what casts them, and all
/// but lost those of low things.
const SHADOW_RAYS: i32 = 4;
const SHADOW_STEPS: i32 = 8;
/// How far something must stand above a shadow ray to be in the way, as a
/// share of a normal map's height of 1: maps hold heights to 1/255, and
/// surfaces aren't to shade themselves by rounding.
const SHADOW_BIAS: f32 = 0.02;
/// As `AO_SAME_HEIGHT` for shadows, as a share of a normal map's height of 1.
const SHADOW_SAME_HEIGHT: f32 = 0.08;
/// Shadows of light evenly from all across a quadrant: as `shadow_softness`,
/// about how far its light is from the quadrant's middle, in radians.
const ROUND_SOFTNESS: f32 = 0.6;
/// How much of the light a quadrant needs to cast a shadow worth looking for,
/// fading in from the first to the second.
const FAINT_SHADOW: vec2<f32> = vec2(0.02, 0.05);
/// The sun's shadows: where across its disc each ray goes, from one edge (−1)
/// to the other, most samples along each, pixels between samples if that's
/// enough of them, and the disc's half width, as a slope.
const SUN_RAYS: vec3<f32> = vec3(-2.0 / 3.0, 0.0, 2.0 / 3.0);
const SUN_STEPS: i32 = 32;
const SUN_STRIDE: f32 = 1.5;
const SUN_WIDTH: f32 = 0.02;

fn has(flag: u32) -> bool {
    return (params.surfaces & flag) != 0u;
}

/// A surface map at `uv` (0 to 1 over the viewport), nearest texel.
fn surface_at(map: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(map));
    let texel = vec2<i32>(clamp(uv * dims, vec2(0.0), dims - 1.0));
    return textureLoad(map, texel, 0);
}

/// The normal in a texel of the normal map.
fn normal_of(texel: vec4<f32>) -> vec3<f32> {
    let xy = texel.xy * 2.0 - 1.0;
    if all(abs(xy) < vec2(FLAT)) {
        return vec3(0.0, 0.0, 1.0);
    }
    return normalize(vec3(xy, sqrt(max(0.0, 1.0 - dot(xy, xy)))));
}

/// The normal map's normal at `uv`.
fn normal_at(uv: vec2<f32>) -> vec3<f32> {
    return normal_of(surface_at(normals_map, uv));
}

/// How much to blur the highlights at `uv`, where the normal is `n`, for how
/// the surface curves there (`CURVE_BLUR`). Looks to every side, so both
/// edges of a thin bevel count.
fn curve_blur(uv: vec2<f32>, n: vec3<f32>) -> f32 {
    let pixel = 1.0 / params.viewport.zw;
    let right = normal_at(uv + vec2(pixel.x, 0.0)) - n;
    let left = normal_at(uv - vec2(pixel.x, 0.0)) - n;
    let down = normal_at(uv + vec2(0.0, pixel.y)) - n;
    let up = normal_at(uv - vec2(0.0, pixel.y)) - n;
    let turn = dot(right, right) + dot(left, left) + dot(down, down) + dot(up, up);
    return min(CURVE_BLUR * 0.5 * turn, MOST_CURVE_BLUR);
}

const LUMINANCE: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);
/// The most a quadrant's sines get to, at its edges (`light.wesl`).
const MOST_SINE: f32 = 0.70710678;

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, LUMINANCE);
}

/// How much of the cells that block `blocks` is wall: what a wall covers, or
/// how opaque anything thinner is. Lamps aren't walls: they don't darken the
/// floor they light.
fn solid_in(blocks: vec4<f32>) -> vec4<f32> {
    let thin = 1.0 - exp(-max(blocks, vec4(0.0)));
    return select(thin, blocks / WALL - 1.0, blocks >= vec4(WALL));
}

/// How much is wall at `g`, bilinear between cell centres: a half at a wall's
/// edge, wherever in a cell that is.
fn solid_at(g: vec2<f32>, blocks: vec4<f32>) -> f32 {
    return dot(bilinear(g - 0.5 - vec2<f32>(round_from(g))), solid_in(blocks));
}

/// How high a normal map's surface stands at `uv` (over the viewport), in
/// pixels.
fn raised_at(uv: vec2<f32>) -> f32 {
    if has(NORMALS) {
        return surface_at(normals_map, uv).z * params.shade.z;
    }
    return 0.0;
}

/// How high walls stand at `g`, in pixels: all the way from their edge,
/// softened over one of the half-size maps' pixels. `blocks` is how much the
/// four cells round `g` block.
fn wall_at(g: vec2<f32>, blocks: vec4<f32>) -> f32 {
    if params.shade.w <= 0.0 || all(blocks <= vec4(0.0)) {
        return 0.0;
    }
    let wide = min(2.0 * params.shade2.z, 1.0);
    return saturate((solid_at(g, blocks) - 0.5) / wide + 0.5) * params.shade.w;
}

/// How high the surface stands at `uv` (over the viewport) and `g` (in the
/// grid), in pixels: as its normal map says, or on a wall.
fn height_at(uv: vec2<f32>, g: vec2<f32>) -> f32 {
    return max(raised_at(uv), wall_at(g, blocks_round(round_from(g))));
}

/// Where `uv` (over the viewport) is in the grid, in cells.
fn grid_at(uv: vec2<f32>) -> vec2<f32> {
    let clip = vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    let projected = params.grid_from_clip * clip;
    return projected.xy / projected.w;
}

/// The most there may be near a pixel, as heights in pixels. Most pixels have
/// nothing near that could shade them, and this saves looking for it: the
/// passes after it take about half as long (1080p, RTX 4060 laptop). Never too
/// low, so what they find is the same.
struct Nearby {
    /// The highest thing or wall within ambient occlusion's radius.
    around: f32,
    /// The highest that lamps' shadows get here, and the sun's: how high
    /// what casts them stands, less how far they fall on the way.
    lamps: f32,
    sun: f32,
    /// The highest thing whose shadow could be long enough.
    things: f32,
}

fn nearby_at(uv: vec2<f32>) -> Nearby {
    let tile = vec2<i32>(uv * params.viewport.zw / params.sun_toward.z);
    let n = textureLoad(nearby_map, tile, 0);
    return Nearby(n.x, n.y, n.z, n.w);
}

/// How far a lamp's shadow may turn from `params.shadow.y` times as long as
/// what casts it is high, as a share of that (`cast_shadows`).
const MOST_TURN: f32 = 0.6;
/// How much further than its tile something may be from a pixel it shades, in
/// pixels: for rounding, and for softening's reach.
const NEARBY_MARGIN: f32 = 8.0;
/// Higher than anything stands.
const HIGHEST: f32 = 1e4;

fn most_of(v: vec4<f32>) -> f32 {
    return max(max(v.x, v.y), max(v.z, v.w));
}

/// How high the highest thing in each tile stands, with walls and without.
@fragment
fn tallest(in: Varyings) -> @location(0) vec4<f32> {
    let side = i32(params.sun_toward.z);
    let first = vec2<i32>(in.position.xy) * side;
    // Four texels at a time.
    let heights_across = 1.0 / vec2<f32>(textureDimensions(height_map));
    var walls = vec4(0.0);
    let quarter = side / 4;
    for (var i = 0; i < quarter * quarter / 4; i++) {
        let at = vec2<f32>(first / 2 + 4 * vec2(i % (quarter / 2), i / (quarter / 2)) + 1);
        // Four at once, rather than wait for each.
        let a = textureGather(0, height_map, texels, at * heights_across);
        let b = textureGather(0, height_map, texels, (at + vec2(2.0, 0.0)) * heights_across);
        let c = textureGather(0, height_map, texels, (at + vec2(0.0, 2.0)) * heights_across);
        let d = textureGather(0, height_map, texels, (at + 2.0) * heights_across);
        walls = max(max(walls, max(a, b)), max(c, d));
    }
    var things = vec4(0.0);
    if has(NORMALS) {
        let half = side / 2;
        let across = 1.0 / params.viewport.zw;
        for (var i = 0; i < half * half / 4; i++) {
            let at = vec2<f32>(first + 4 * vec2(i % (half / 2), i / (half / 2)) + 1);
            let a = textureGather(2, normals_map, texels, at * across);
            let b = textureGather(2, normals_map, texels, (at + vec2(2.0, 0.0)) * across);
            let c = textureGather(2, normals_map, texels, (at + vec2(0.0, 2.0)) * across);
            let d = textureGather(2, normals_map, texels, (at + 2.0) * across);
            things = max(max(things, max(a, b)), max(c, d));
        }
    }
    return vec4(most_of(walls), most_of(things) * params.shade.z, 0.0, 1.0);
}

/// What's near each tile, from the tiles round it (`Nearby`).
@fragment
fn nearby(in: Varyings) -> @location(0) vec4<f32> {
    let here = vec2<i32>(in.position.xy);
    let side = params.sun_toward.z;
    let last = vec2<i32>(textureDimensions(nearby_map)) - 1;
    // Never 0, to divide by.
    let lamps_length = max(params.shadow.y * (1.0 + MOST_TURN), 1e-3);
    let sun_length = max(params.shadow.z, 1e-3);
    let radius = params.shade2.y;
    // How far off the highest there is could cast a shadow from.
    let shadows = params.shade.z * max(lamps_length, select(0.0, sun_length, has(SUNLIT)));
    let reach = i32(ceil((max(shadows, radius) + NEARBY_MARGIN) / side));
    let way = pixel_way(params.sun_toward.xy);
    // How far two tiles' pixels may be from as far apart as their middles
    // are, along any way.
    let corner = side * (abs(way.x) + abs(way.y)) + NEARBY_MARGIN;
    var near = Nearby(0.0, 0.0, 0.0, 0.0);
    // There may be walls out of view, which `occlude` finds for itself.
    let before = vec2<f32>(here) * side;
    let after = params.viewport.zw - before - side;
    if params.shade.w > 0.0
        && min(min(before.x, before.y), min(after.x, after.y)) < radius + NEARBY_MARGIN {
        near.around = HIGHEST;
    }
    let first = max(here - reach, vec2(0));
    let end = min(here + reach, last);
    for (var y = first.y; y <= end.y; y++) {
        for (var x = first.x; x <= end.x; x++) {
            let by = vec2<f32>(vec2(x, y) - here);
            // As near as two of their pixels get.
            let gap = max(length(max(abs(by) - 1.0, vec2(0.0))) * side - NEARBY_MARGIN, 0.0);
            let there = textureLoad(nearby_map, vec2(x, y), 0);
            if gap < radius {
                near.around = max(near.around, there.r);
            }
            if gap < shadows {
                near.things = max(near.things, there.g);
            }
            near.lamps = max(near.lamps, there.g - gap / lamps_length);
            // Only what's towards the sun is in its way.
            let along = dot(by * side, way);
            let off = abs(by.x * way.y - by.y * way.x) * side;
            if along + corner >= 0.0 && off <= corner {
                near.sun = max(near.sun, there.g - max(along - corner, 0.0) / sun_length);
            }
        }
    }
    return vec4(near.around, near.lamps, near.sun, near.things);
}

/// What `occlude` looks for round each of its pixels, so that a sample is one
/// read rather than a normal map's, a cell's and the height they make. The
/// average of the view's four pixels in each: just one of them would put
/// edges half a pixel to one side, and miss gaps a pixel wide.
@fragment
fn heights(in: Varyings) -> @location(0) vec4<f32> {
    let pixel = 1.0 / params.viewport.zw;
    let cells = params.shade2.z;
    let uv = (floor(in.position.xy) * 2.0 + 0.5) * pixel;
    let g = grid_at(uv);
    // Walls once, in the middle: they're as soft as the four would make them.
    let middle = g + 0.5 * cells;
    let blocks = blocks_round(round_from(middle));
    let wall = wall_at(middle, blocks);
    let raised = vec4(
        raised_at(uv),
        raised_at(uv + vec2(pixel.x, 0.0)),
        raised_at(uv + vec2(0.0, pixel.y)),
        raised_at(uv + pixel),
    );
    let with_walls = dot(max(raised, vec4(wall)), vec4(0.25));
    let alone = select(dot(raised, vec4(0.25)), IN_WALL, solid_at(middle, blocks) > 0.5);
    return vec4(with_walls, alone, 0.0, 1.0);
}

/// Ambient occlusion for every other pixel each way: how much of the sky
/// above it its surroundings hide, 0 to 1, from how steeply they rise above
/// it, and its own height. What's further off counts for less, down to
/// nothing at the radius.
@fragment
fn occlude(in: Varyings) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let uv = (vec2<f32>(pixel) * 2.0 + 0.5) / params.viewport.zw;
    let g = grid_at(uv);
    let here = height_at(uv, g);
    if nearby_at(uv).around <= here {
        return vec4(0.0, here, 0.0, 1.0);
    }
    let size = vec2<i32>(textureDimensions(height_map));
    let radius = params.shade2.y;
    // Each pixel of a 4×4 block turns its directions, and draws in its
    // rings, by a different sixteenth of the way to the next.
    let block = pixel & vec2(3);
    let turn = ((block.x + 4 * block.y) * 7) & 15;
    let turned = (f32(turn) + 0.5) / 16.0;
    let drawn_in = (f32((turn * 5) & 15) + 0.5) / 16.0;
    var hidden = 0.0;
    let turn_by = TAU / f32(AO_DIRECTIONS);
    let next = vec2(cos(turn_by), sin(turn_by));
    var dir = vec2(cos(turned * turn_by), sin(turned * turn_by));
    for (var d = 0; d < AO_DIRECTIONS; d++) {
        var steepest = 0.0;
        for (var r = 1; r <= AO_RINGS; r++) {
            let far = (f32(r) - drawn_in) / f32(AO_RINGS);
            let offset = dir * radius * far;
            // This pixel is the first of its 2×2: a quarter of the way in.
            let at = pixel + vec2<i32>(floor(offset * 0.5 + 0.25));
            if all(at == pixel) {
                // Nothing hides its own sky.
                continue;
            }
            var there: f32;
            if all(at >= vec2(0)) && all(at < size) {
                there = textureLoad(height_map, at, 0).r;
            } else {
                // Off the view, but the grid goes on.
                there = height_at(uv + offset / params.viewport.zw, g + offset * params.shade2.z);
            }
            steepest = max(steepest, (1.0 - far * far) * (there - here) / (radius * far));
        }
        // The sine of the horizon's elevation: how much of that side's sky
        // it hides.
        hidden += steepest / sqrt(1.0 + steepest * steepest);
        dir = vec2(dir.x * next.x - dir.y * next.y, dir.x * next.y + dir.y * next.x);
    }
    return vec4(hidden / f32(AO_DIRECTIONS), here, 0.0, 1.0);
}

/// How much occlusion found at height `there` counts at height `here`,
/// never quite nothing.
fn same_height(there: f32, here: f32) -> f32 {
    let apart = (there - here) / (AO_SAME_HEIGHT * params.shade2.y);
    return exp(-apart * apart) + 1e-4;
}

/// `occlusion_map` at `pixel`, or the nearest it has.
fn occlusion_at(pixel: vec2<i32>) -> vec2<f32> {
    let last = vec2<i32>(textureDimensions(occlusion_map)) - 1;
    return textureLoad(occlusion_map, clamp(pixel, vec2(0), last), 0).rg;
}

/// Averages `occlude`'s 4×4 pixels round each, whatever their place in its
/// blocks, so its pattern goes.
@fragment
fn soften(in: Varyings) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    // The view's pixel in the middle of the 4×4.
    let uv = (vec2<f32>(pixel) * 2.0 + 1.5) / params.viewport.zw;
    let here = height_at(uv, grid_at(uv));
    if nearby_at(uv).around <= 0.0 {
        return vec4(0.0, here, 0.0, 1.0);
    }
    var hidden = 0.0;
    var weights = 0.0;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let there = occlusion_at(pixel + vec2(x, y));
            let weight = same_height(there.g, here);
            hidden += there.r * weight;
            weights += weight;
        }
    }
    return vec4(hidden / weights, here, 0.0, 1.0);
}

/// How much light ambient occlusion leaves a pixel, 0 to 1: bilinear between
/// `soften`'s pixels, as far as they're at its height, `raised` or on a wall.
fn ambient(uv: vec2<f32>, g: vec2<f32>, raised: f32) -> f32 {
    if !has(OCCLUDED) {
        return 1.0;
    }
    // `soften`'s pixel `p` is for the view's `2p + 1`.
    let at = (floor(uv * params.viewport.zw) - 1.0) / 2.0;
    let base = vec2<i32>(floor(at));
    let a = occlusion_at(base);
    let b = occlusion_at(base + vec2(1, 0));
    let c = occlusion_at(base + vec2(0, 1));
    let d = occlusion_at(base + vec2(1, 1));
    let hidden = vec4(a.r, b.r, c.r, d.r);
    if all(hidden <= vec4(0.0)) {
        return 1.0;
    }
    let here = max(raised, wall_at(g, upscaled_blocks));
    let weights = bilinear(at - vec2<f32>(base)) * vec4(
        same_height(a.g, here),
        same_height(b.g, here),
        same_height(c.g, here),
        same_height(d.g, here),
    );
    return 1.0 - params.shade2.x * dot(hidden, weights) / dot(weights, vec4(1.0));
}

/// Each quadrant's share of the sun's direct light: how squarely it faces the
/// sun (`resolve.wesl`).
fn sun_shares() -> vec4<f32> {
    let toward = params.sun_toward.xy;
    let facing = max(vec4(toward, -toward), vec4(0.0));
    return facing / max(facing.x + facing.y + facing.z + facing.w, 1e-6);
}

/// The sun's direct light at the pixel, as `upscaled` last blended it.
fn sun_here() -> vec3<f32> {
    return params.sun_light.rgb * upscaled_sun;
}

/// The unit vector across the viewport's pixels that points along `way` across
/// the grid: the same, unless the camera is turned.
fn pixel_way(way: vec2<f32>) -> vec2<f32> {
    let right = params.grid_from_clip[0].xy / params.viewport.z;
    let down = -params.grid_from_clip[1].xy / params.viewport.w;
    // The inverse of (right, down), but for its scale.
    let across = vec2(down.y * way.x - down.x * way.y, right.x * way.y - right.y * way.x);
    return normalize(across * sign(right.x * down.y - right.y * down.x));
}

/// How far to either side of its middle each quadrant's light comes from at
/// `g`, in radians, if it's even across that: √3 standard deviations. After
/// `upscaled`.
fn light_widths(g: vec2<f32>, sines: vec4<f32>) -> vec4<f32> {
    let base = round_from(g);
    let w = upscaled_weights;
    var spread: vec4<f32>;
    if any(w > vec4(0.0)) {
        spread = w.x * spread_at(base) + w.y * spread_at(base + vec2(1, 0))
            + w.z * spread_at(base + vec2(0, 1)) + w.w * spread_at(base + vec2(1, 1));
    } else {
        spread = spread_at(cell_of(g));
    }
    // From sines to angles.
    return 1.7320508 * MOST_SINE * spread / sqrt(1.0 - sines * sines);
}

fn spread_at(cell: vec2<i32>) -> vec4<f32> {
    return textureLoad(spread_map, clamp_cell(cell), 0);
}

/// How much `there`, a height in pixels, is in the way of a ray at `ray`.
fn blocks_ray(there: f32, ray: f32) -> f32 {
    let bias = SHADOW_BIAS * params.shade.z;
    return saturate((there - ray) / bias - 1.0);
}

/// How much of each quadrant's light gets to every other pixel each way past
/// what stands in the height map. A few rays a quadrant, towards where its
/// light comes from, climbing as steeply as makes shadows `params.shadow.y`
/// times as long as what casts them is high. Each ray of each pixel of a 2×2
/// block turns and tilts by a different amount, up to how wide the light is, or
/// without `SPREAD` is taken to be, so shadows are soft where they're far from
/// what casts them.
/// The sun's light is left out.
@fragment
fn cast_shadows(in: Varyings) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let uv = (vec2<f32>(pixel) * 2.0 + 0.5) / params.viewport.zw;
    let g = grid_at(uv);
    let here = raised_at(uv);
    let most = params.shade.z;
    if here >= most || textureLoad(height_map, pixel, 0).g < 0.0
        || any(g < vec2(0.0)) || any(g >= vec2<f32>(params.size)) {
        return vec4(1.0);
    }
    let near = nearby_at(uv);
    let bias = SHADOW_BIAS * most;
    if near.lamps <= here + bias {
        return vec4(1.0);
    }
    upscaled(g);
    upscale_shares(g);
    let sun = luminance(sun_here()) * sun_shares();
    let toward = params.sun_toward.xy;
    let sun_sines = vec4(toward.y, -toward.x, -toward.y, toward.x);
    let light = max(LUMINANCE * upscaled_wedges - sun, vec4(0.0));
    let sines = clamp(
        (upscaled_tilts - sun * sun_sines) / max(light, vec4(1e-7)),
        vec4(-MOST_SINE),
        vec4(MOST_SINE),
    );
    let all = light.x + light.y + light.z + light.w + luminance(sun_here());
    let brightest = max(max(light.x, light.y), max(light.z, light.w));
    let size = vec2<i32>(textureDimensions(height_map));
    let block = pixel & vec2(1);
    var widths = vec4(params.shadow.w);
    if has(SPREAD) {
        widths = light_widths(g, sines);
    }
    var passes = vec4(1.0);
    for (var q = 0; q < 4; q++) {
        let share = light[q] / max(all, 1e-7);
        if share <= FAINT_SHADOW.x {
            continue;
        }
        // Light bounced off walls comes from all over, as for highlights
        // (`set_upscaled`).
        var softness = widths[q];
        if has(BOUNCED) && !has(SPREAD) {
            let round = (1.0 - smoothstep(0.05, 0.2, light[q] / max(brightest, 1e-7)))
                * (1.0 - smoothstep(0.2, 0.5, abs(sines[q])));
            softness = mix(softness, max(softness, ROUND_SOFTNESS), round);
        }
        let middle = asin(sines[q]);
        var lowest = middle - softness;
        var highest = middle + softness;
        if has(SPREAD) {
            // None of it comes from outside the quadrant.
            lowest = max(lowest, -TAU / 8.0);
            highest = min(highest, TAU / 8.0);
        }
        let length = params.shadow.y;
        var hidden = 0.0;
        for (var r = 0; r < SHADOW_RAYS; r++) {
            // How far this ray is across the light, up it, and into its steps.
            let k = block.x + 2 * block.y + 4 * r;
            let across = (f32(k) + 0.5) / 16.0;
            let up = (f32((k * 5) & 15) + 0.5) / 8.0 - 1.0;
            let start = (f32((k * 11) & 15) + 0.5) / 16.0;
            let angle = mix(lowest, highest, across);
            // From the quadrant's middle towards the next one's.
            var way = vec2(cos(angle), sin(angle));
            if (q & 1) == 1 {
                way = vec2(-way.y, way.x);
            }
            if q >= 2 {
                way = -way;
            }
            way = pixel_way(way);
            // Turning a ray up by an angle makes its shadow shorter by this,
            // for small angles, as a share.
            let steeper = clamp(up * softness * (length + 1.0 / length), -MOST_TURN, MOST_TURN);
            let along = length * (1.0 + steeper);
            let reach = (most - here) * along;
            // Past here it's above everything.
            let above = (near.things - bias - here) * along;
            var ray = 0.0;
            for (var i = 0; i < SHADOW_STEPS; i++) {
                let far = reach * (f32(i) + start) / f32(SHADOW_STEPS);
                if far >= above {
                    break;
                }
                let at = pixel + vec2<i32>(floor(way * far * 0.5 + 0.25));
                if any(at < vec2(0)) || any(at >= size) {
                    break;
                }
                let there = textureLoad(height_map, at, 0).g;
                if there < 0.0 {
                    // Past a wall is another room.
                    break;
                }
                ray = max(ray, blocks_ray(there, here + far / along));
                if ray >= 1.0 {
                    break;
                }
            }
            hidden += ray / f32(SHADOW_RAYS);
        }
        passes[q] = 1.0 - hidden * smoothstep(FAINT_SHADOW.x, FAINT_SHADOW.y, share);
    }
    return passes;
}

/// `shadow_map` at `pixel`, or the nearest it has.
fn shadow_at(pixel: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(shadow_map)) - 1;
    return textureLoad(shadow_map, clamp(pixel, vec2(0), last), 0);
}

/// How far apart shadows are when `soften_shadows` takes them for different
/// ones: more than one ray in a pixel's four.
const ALIKE: f32 = 0.35;

/// How much a shadow found at height `there` counts at height `here`, never
/// quite nothing.
fn same_shadow(there: f32, here: f32) -> f32 {
    let apart = (there - here) / (SHADOW_SAME_HEIGHT * params.shade.z);
    return exp(-apart * apart) + 1e-4;
}

/// Averages `cast_shadows`' 2×2 pixels round each, whatever their place in its
/// blocks, so its pattern goes.
@fragment
fn soften_shadows(in: Varyings) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let uv = (vec2<f32>(pixel) * 2.0 + 1.5) / params.viewport.zw;
    if nearby_at(uv).lamps <= 0.0 {
        return vec4(1.0);
    }
    let here = raised_at(uv);
    var passes = vec4(0.0);
    var weights = 0.0;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let at = pixel + vec2(x, y);
            let there = raised_at((vec2<f32>(at) * 2.0 + 0.5) / params.viewport.zw);
            let weight = same_shadow(there, here);
            passes += shadow_at(at) * weight;
            weights += weight;
        }
    }
    let near = passes / weights;
    if !has(SPREAD) {
        return near;
    }
    // A wide light's few rays leave grain, so the 12 pixels round those count
    // too, for each quadrant, as far as they're like them: all of them within
    // a soft shadow, and none across a sharp edge.
    var sum = 4.0 * near;
    var total = vec4(4.0);
    for (var i = 0; i < 16; i++) {
        let by = vec2(i & 3, i >> 2u) - 1;
        if all(by >= vec2(0)) && all(by < vec2(2)) {
            continue;
        }
        let at = pixel + by;
        let there = raised_at((vec2<f32>(at) * 2.0 + 0.5) / params.viewport.zw);
        let passed = shadow_at(at);
        let unlike = (passed - near) / ALIKE;
        let weight = same_shadow(there, here) * exp(-unlike * unlike);
        sum += passed * weight;
        total += weight;
    }
    return sum / total;
}

/// How much of the sun gets to the pixel at `uv`, `raised` pixels high, past
/// what stands in the normal map: a few rays across its disc, spreading out
/// from a pixel's width.
fn sun_passes(uv: vec2<f32>, raised: f32) -> f32 {
    let along = params.shadow.z;
    let reach = (params.shade.z - raised) * along;
    let near = nearby_at(uv);
    let bias = SHADOW_BIAS * params.shade.z;
    if reach <= 0.0 || near.sun <= raised + bias {
        return 1.0;
    }
    let way = pixel_way(params.sun_toward.xy);
    let side = vec2(-way.y, way.x);
    let steps = clamp(i32(ceil(reach / SUN_STRIDE)), 1, SUN_STEPS);
    let stride = reach / f32(steps);
    // Past here they're above everything.
    let above = (near.things - bias - raised) * along;
    // Each ray's sideways place across the sun, and how much it's hidden.
    let across = SUN_RAYS;
    var hidden = vec3(0.0);
    var going = vec3(true);
    let pixel = 1.0 / params.viewport.zw;
    for (var i = 1; i <= steps; i++) {
        let far = stride * f32(i);
        if far >= above {
            break;
        }
        // All of them a step at a time, so their heights are read together
        // rather than one waiting for another.
        let middle = uv + way * far * pixel;
        let out = side * (0.5 + SUN_WIDTH * far) * pixel;
        let x = middle.x + out.x * across;
        let y = middle.y + out.y * across;
        going = going & (x >= vec3(0.0)) & (x < vec3(1.0)) & (y >= vec3(0.0)) & (y < vec3(1.0));
        let there = vec3(
            raised_at(vec2(x.x, y.x)),
            raised_at(vec2(x.y, y.y)),
            raised_at(vec2(x.z, y.z)),
        );
        let ray = raised + far / along;
        let blocked = vec3(
            blocks_ray(there.x, ray),
            blocks_ray(there.y, ray),
            blocks_ray(there.z, ray),
        );
        hidden = max(hidden, select(vec3(0.0), blocked, going));
        if all((hidden >= vec3(1.0)) | !going) {
            break;
        }
    }
    return 1.0 - dot(hidden, vec3(1.0 / 3.0));
}

/// How much of the sun gets past what stands in the normal map to a pixel of
/// `lit`: `sun_passes`, where the sun gets to a cell round it at all.
var<private> sun_left: f32;

/// Whether any of the sun gets to the cells `upscaled` blends at `g`.
fn sun_near(g: vec2<f32>) -> bool {
    let at = vec2<f32>(round_from(g) + 1) / vec2<f32>(params.size);
    return has(SUNLIT) && any(textureGather(0, sunlit_map, texels, at) > vec4(0.0));
}

/// Takes from `upscaled_wedges` what's in the shadow, at the pixel, of what
/// stands in the height map: of each quadrant's light its own part, and of the
/// sun's its own.
fn take_shadows(uv: vec2<f32>, g: vec2<f32>, raised: f32) {
    // Walls stand higher than anything that casts these.
    let wide = min(2.0 * params.shade2.z, 1.0);
    let wall = saturate((solid_at(g, upscaled_blocks) - 0.5) / wide + 0.5);
    let strength = params.shadow.x * (1.0 - wall);
    if strength <= 0.0 {
        return;
    }
    // Bilinear between `soften_shadows`' pixels at this height: pixel `p` is
    // for the view's `2p + 1`.
    let at = (floor(uv * params.viewport.zw) - 1.0) / 2.0;
    let base = vec2<i32>(floor(at));
    let first = (vec2<f32>(base) * 2.0 + 1.5) / params.viewport.zw;
    let next = 2.0 / params.viewport.zw;
    let weights = bilinear(at - vec2<f32>(base)) * vec4(
        same_shadow(raised_at(first), raised),
        same_shadow(raised_at(first + vec2(next.x, 0.0)), raised),
        same_shadow(raised_at(first + vec2(0.0, next.y)), raised),
        same_shadow(raised_at(first + next), raised),
    );
    let passes = (weights.x * shadow_at(base) + weights.y * shadow_at(base + vec2(1, 0))
        + weights.z * shadow_at(base + vec2(0, 1)) + weights.w * shadow_at(base + vec2(1, 1)))
        / dot(weights, vec4(1.0));
    var sun_hidden = vec3(0.0);
    if upscaled_sun > 0.0 {
        sun_hidden = sun_here() * (1.0 - sun_left);
    }
    let sun = sun_here();
    let shares = sun_shares();
    for (var q = 0; q < 4; q++) {
        let all = upscaled_wedges[q];
        let lamps = max(all - sun * shares[q], vec3(0.0));
        let hidden = lamps * (1.0 - passes[q]) + sun_hidden * shares[q];
        upscaled_wedges[q] = all - strength * min(hidden, all);
    }
}

/// What a pixel's surface is made of, from its colour and the maps.
struct Surface {
    albedo: vec3<f32>,
    /// The way it faces.
    n: vec3<f32>,
    /// How high it stands, in pixels, by its normal map.
    raised: f32,
    /// Blurs its highlights (`curve_blur`).
    blur: f32,
    /// GGX roughness, anisotropic `aniso` along `brush`, a unit vector
    /// across the plane.
    rough: f32,
    metal: f32,
    aniso: f32,
    brush: vec2<f32>,
    /// How much dirt is on it.
    dirt: f32,
}

/// The surface at `uv` (over the viewport), drawn as `colour`.
fn surface(colour: vec3<f32>, uv: vec2<f32>) -> Surface {
    var s = Surface(colour, vec3(0.0, 0.0, 1.0), 0.0, 0.0, 1.0, 0.0, 0.0, vec2(1.0, 0.0), 0.0);
    if has(NORMALS) {
        let texel = surface_at(normals_map, uv);
        s.raised = texel.z * params.shade.z;
        s.n = normal_of(texel);
        s.blur = curve_blur(uv, s.n);
    }
    if has(MATERIAL) {
        let m = surface_at(material_map, uv);
        s.rough = m.r;
        s.metal = m.g;
        // 0 is no brushing; the least there is is 1/255.
        if m.b > 0.002 {
            s.aniso = params.brushing;
            s.brush = vec2(cos(m.b * PI), sin(m.b * PI));
        }
    }
    if has(WEATHER) {
        let w = surface_at(weather_map, uv);
        let wet = w.r;
        s.dirt = w.g;
        s.albedo = mix(s.albedo, params.dirt.rgb, s.dirt);
        s.rough = mix(s.rough, 1.0, s.dirt);
        s.metal *= 1.0 - s.dirt;
        s.aniso *= 1.0 - s.dirt;
        // Water darkens what it soaks into and smooths it to a gloss.
        s.albedo *= 1.0 - params.shade2.w * wet * (1.0 - s.metal);
        s.rough = mix(s.rough, 0.05, wet);
    }
    return s;
}

/// Whether a surface looks the same whichever side its light comes from:
/// flat, and not brushed.
fn even_handed(s: Surface) -> bool {
    return s.n.z == 1.0 && s.aniso == 0.0;
}

/// The surface lit by `light`, from the quadrants as `upscaled` last left
/// them, seen from above: diffuse, and a GGX highlight. Scaled so a flat
/// surface takes all of the light.
///
/// Light comes from as high up whichever quadrant it's from, so what depends
/// only on that is the same for all: the height of the unit vectors towards
/// it (`lz`) and halfway from there to the view (`hz`), and Fresnel's term.
fn shade(s: Surface, light: vec3<f32>) -> vec3<f32> {
    let smoothest = mix(MIN_ALPHA_WEDGE, MIN_ALPHA_LEAN, saturate(params.lean));
    let alpha = max(s.rough * s.rough, smoothest);
    let up = params.shade.x;
    let l_scale = inverseSqrt(WEDGE_SPREAD * WEDGE_SPREAD + up * up);
    let lz = up * l_scale;
    let h_scale = inverseSqrt(2.0 + 2.0 * lz);
    let hz = (lz + 1.0) * h_scale;
    let f0 = mix(vec3(0.04), s.albedo, s.metal);
    let away = 1.0 - hz;
    let fresnel = f0 + (1.0 - f0) * (away * away * away * away * away);
    let shine = fresnel * params.shade.y;
    let matte = (1.0 - s.metal) * s.albedo;
    if even_handed(s) {
        // As below, with every quadrant alike.
        let a2 = alpha * alpha + s.blur;
        let a = sqrt(a2);
        let k = (1.0 - hz * hz) / a2 + hz * hz;
        let vis = 0.5 / (lz + lz * (1.0 - a) + a);
        var left = vec3(1.0);
        if has(SHADOWED) {
            left = upscaled_scale * (upscaled_wedges[0] + upscaled_wedges[1] + upscaled_wedges[2]
                + upscaled_wedges[3]);
        }
        return light * left * (matte + shine * vis / (a2 * k * k));
    }
    let n = s.n;
    let nv = max(n.z, 1e-4);
    // Grooves along the brushing face every way across it and hardly any
    // along it, so highlights stretch across it.
    let along = max(alpha * (1.0 - 0.9 * s.aniso), 0.02);
    let across = max(alpha * (1.0 + s.aniso), smoothest);
    let along2 = along * along + s.blur + upscaled_blurs;
    let across2 = across * across + s.blur + upscaled_blurs;
    // From here on, a vector's four are the quadrants. Towards the light, in
    // the world's frame (`y` up): from `+x`, down, `−x` and up, each turned
    // towards the next by its sine.
    let sines = upscaled_sines;
    let cosines = sqrt(1.0 - sines * sines);
    let lx = vec4(cosines.x, -sines.y, -cosines.z, sines.w) * (WEDGE_SPREAD * l_scale);
    let ly = vec4(-sines.x, -cosines.y, sines.z, cosines.w) * (WEDGE_SPREAD * l_scale);
    let nl = max(n.x * lx + n.y * ly + n.z * lz, vec4(0.0));
    let hx = lx * h_scale;
    let hy = ly * h_scale;
    var t = vec3(s.brush, 0.0);
    t = normalize(t - n * dot(n, t) + vec3(1e-6, 0.0, 0.0));
    let b = cross(n, t);
    let x = t.x * hx + t.y * hy + t.z * hz;
    let y = b.x * hx + b.y * hy + b.z * hz;
    let z = n.x * hx + n.y * hy + n.z * hz;
    let k = x * x / along2 + y * y / across2 + z * z;
    let a2 = sqrt(along2 * across2);
    let a = sqrt(a2);
    let vis = 0.5 / max(nl * (nv * (1.0 - a) + a) + nv * (nl * (1.0 - a) + a), vec4(1e-4));
    let highlights = nl * vis / (a2 * k * k);
    return light * upscaled_scale * (matte * (upscaled_wedges * nl) + shine * (upscaled_wedges * highlights)) / lz;
}

/// The radiance the pixel's cell shows of its own, or the glow image's.
fn glow_of(g: vec2<f32>) -> vec3<f32> {
    if params.glow_image == 1u {
        return glow_image_at(g);
    }
    return glow_at(cell_of(g));
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let colour = textureLoad(colour_map, vec2<i32>(in.position.xy), 0);
    let uv = (in.position.xy - params.viewport.xy) / params.viewport.zw;
    let g = grid_at(uv);
    let inside = all(g >= vec2(0.0)) && all(g < vec2<f32>(params.size));
    var out = vec3(0.0);
    switch params.view {
        case LIGHT: {
            out = params.outside.rgb;
            if inside {
                out = upscaled(g);
            }
            out *= params.exposure;
        }
        case EMISSION: {
            if inside {
                out = glow_of(g);
            }
        }
        case ABSORPTION: {
            if inside {
                out = 1.0 - exp(-textureLoad(absorption_map, cell_of(g), 0).rgb);
            }
        }
        default: {
            out = lit(colour.rgb, uv, g, inside);
        }
    }
    return vec4(out, colour.a) * params.weight;
}

/// `colour` as the light, the surface maps, the mask and open space leave it.
fn lit(colour: vec3<f32>, uv: vec2<f32>, g: vec2<f32>, inside: bool) -> vec3<f32> {
    // How much of the pixel is lit: only what the mask says, and open space
    // (a starfield, say) shows as it was drawn, fading in across the
    // half-open cells at a hull's edge. The rest shows as drawn too.
    var share = 1.0;
    if params.masked == 1u {
        share = mask_at(uv);
    }
    if share > 0.0 && inside && params.outside.w == 1.0 {
        share *= 1.0 - smoothstep(0.25, 0.75, openness(g));
    }
    var out = colour;
    var dirt = 0.0;
    if share > 0.0 {
        sun_left = 1.0;
        // First of all: what else a pixel holds by the end, it would hold
        // through this too, and a GPU keeps room for that in every thread,
        // whether or not there's a sun.
        if has(SHADED) && has(SHADOWED) && inside && sun_near(g) {
            sun_left = sun_passes(uv, raised_at(uv));
        }
        var light = params.outside.rgb;
        var shows: vec3<f32>;
        if has(SHADED) {
            // Before the surface, so as not to hold that meanwhile.
            if inside {
                light = upscaled(g);
            } else {
                upscaled_blocks = blocks_round(round_from(g));
            }
            let s = surface(colour, uv);
            dirt = s.dirt;
            let even = vec3(0.25);
            upscaled_wedges = mat4x3(even, even, even, even);
            upscaled_scale = vec3(1.0);
            upscaled_sines = vec4(0.0);
            if inside {
                var shadowed = has(SHADOWED);
                if shadowed {
                    let near = nearby_at(uv);
                    shadowed = max(near.lamps, near.sun) > 0.0;
                }
                if has(SHARES) && (shadowed || !even_handed(s)) {
                    upscale_shares(g);
                    set_shares();
                }
                if shadowed {
                    take_shadows(uv, g, s.raised);
                }
            }
            shows = shade(s, light) * ambient(uv, g, s.raised);
        } else {
            if inside {
                light = upscaled(g);
            }
            shows = colour * light;
        }
        shows *= params.exposure;
        if inside && params.glow != 0.0 {
            shows += glow_of(g) * params.glow;
        }
        out = mix(colour, shows, share);
    }
    // What the surface shows of itself, whatever lights it. Last, so it
    // shows in what's left unlit too: walls, open space.
    if has(SHADED) && has(EMISSIVE) {
        if share <= 0.0 && has(WEATHER) {
            dirt = surface_at(weather_map, uv).g;
        }
        out += surface_at(emissive_map, uv).rgb * (1.0 - params.dirt.w * dirt);
    }
    return out;
}
