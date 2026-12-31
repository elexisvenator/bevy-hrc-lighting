// What the scene drawing passes write: the grid's emission, absorption and
// surface, one cell a pixel. The absorption's alpha is openness (open space
// where it comes to more than ½); the emission's is scattering per cell
// (glowing fog, `prepare.wesl`). The surface is albedo times its weight in
// `.rgb` and the weight in `.a`, added up, so `.rgb / .a` is the mean
// albedo of what covers the cell.

struct Targets {
    @location(0) emission: vec4<f32>,
    @location(1) absorption: vec4<f32>,
    @location(2) surface: vec4<f32>,
}
