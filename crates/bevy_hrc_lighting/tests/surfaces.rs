//! Per-pixel shading from a camera's `LightSurfaces`, end to end with no
//! window: a white sprite under a lit camera, its surface maps drawn by
//! sprites on their own render layers, rendered to an image and read back.
//! Checks that shading with no maps changes nothing, that normals turn
//! towards the light, that smooth metal shines, that dirt and water change
//! a surface as they should, that emissive maps add unlit, that walls
//! shade the floor beside them, and that low things cast short shadows. Skipped when there is no GPU.

use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(feature = "sprites")]
use bevy::asset::RenderAssetUsages;
#[cfg(feature = "sprites")]
use bevy::render::render_resource::{Extent3d, TextureDimension};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, Viewport};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
#[cfg(feature = "sprites")]
use bevy_hrc_lighting::LitSprite;
use bevy_hrc_lighting::{
    LightCanvas, LightDirection, LightGrid, LightMask, LightSun, LightSurfaces, LightingPlugin,
    Painting, RadianceCascades2d, Shading,
};
use hrc_lighting::gpu::Headless;
use hrc_lighting::{Bounce, EdgeRing, LightMaterial};

const SIZE: u32 = 64;
const NORMALS: usize = 1;
const MATERIAL: usize = 2;
const WEATHER: usize = 3;
const EMISSIVE: usize = 4;
const MASK: usize = 5;

/// Shading with no highlights or ambient occlusion: only what the maps
/// under test do.
fn plain() -> Shading {
    Shading {
        specular: 0.0,
        occlusion: 0.0,
        ..Shading::default()
    }
}

/// Light from the `+x` side only (world right), radiance `r`.
fn from_right(r: f32) -> EdgeRing {
    EdgeRing::from_fn(64, |angle| Vec3::splat(r * angle.cos().max(0.0)))
}

/// A sprite on a surface map's layer, `colour` linear, covering the half
/// of the view on `side` (-1 left, 1 right), or all of it with 0.
fn map_sprite(layer: usize, colour: Vec3, side: f32) -> impl Bundle {
    let s = SIZE as f32;
    let (width, x) = if side == 0.0 {
        (s, 0.0)
    } else {
        (s / 2.0, side * s / 4.0)
    };
    (
        Sprite::from_color(
            Color::linear_rgb(colour.x, colour.y, colour.z),
            Vec2::new(width, s),
        ),
        Transform::from_xyz(x, 0.0, 0.0),
        RenderLayers::layer(layer),
    )
}

/// Renders a white sprite lit from `edge`, shaded by `shading` (or not)
/// with every surface map, a directional grid of `scene` (one cell a pixel)
/// and whatever `spawn` adds. Returns each pixel's linear RGB, row 0 at the
/// top. `None` without a GPU.
fn render(
    scene: Painting,
    edge: EdgeRing,
    shading: Option<Shading>,
    spawn: impl FnOnce(&mut World),
) -> Option<Vec<Vec<Vec3>>> {
    render_with(scene, edge, shading, spawn, |_| {})
}

/// [`render`], with `set_up` run on the camera.
fn render_with(
    scene: Painting,
    edge: EdgeRing,
    shading: Option<Shading>,
    spawn: impl FnOnce(&mut World),
    set_up: impl FnOnce(&mut EntityWorldMut),
) -> Option<Vec<Vec<Vec3>>> {
    // One app at a time: run side by side, these have twice stalled.
    static GPU: Mutex<()> = Mutex::new(());
    let _gpu = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, target) = lit_app()?;
    let world = app.world_mut();
    let mut images = world.resource_mut::<Assets<Image>>();
    let canvas = LightCanvas::from_painting(&scene, scene.size().as_vec2(), &mut images);
    let mut grid = LightGrid::new(scene.size(), 1.0);
    grid.lighting.edge = edge;
    grid.lighting.direction = LightDirection::Mean;
    world.spawn(canvas);
    let grid = world.spawn(grid).id();
    spawn(world);
    world.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(SIZE as f32)));
    let mut camera = world.spawn((
        Camera2d,
        RenderTarget::Image(target.clone().into()),
        Tonemapping::None,
        RadianceCascades2d {
            shading,
            ..RadianceCascades2d::new(grid)
        },
        LightSurfaces {
            normals: Some(RenderLayers::layer(NORMALS)),
            material: Some(RenderLayers::layer(MATERIAL)),
            weather: Some(RenderLayers::layer(WEATHER)),
            emissive: Some(RenderLayers::layer(EMISSIVE)),
        },
    ));
    set_up(&mut camera);
    Some(capture(&mut app, &target))
}

fn open() -> Painting {
    Painting::new(UVec2::splat(SIZE), LightMaterial::EMPTY, 0.0)
}

/// The mean of a block of pixels: columns `xs`, the middle rows.
fn mean(pixels: &[Vec<Vec3>], xs: std::ops::Range<usize>) -> Vec3 {
    let rows = 24..40;
    let n = (xs.len() * rows.len()) as f32;
    rows.flat_map(|y| xs.clone().map(move |x| (x, y)))
        .map(|(x, y)| pixels[y][x])
        .sum::<Vec3>()
        / n
}

/// Shading with no maps drawn and no highlights is the plain lit colour.
#[test]
fn flat_matte_shading_changes_nothing() {
    let edge = EdgeRing::uniform(Vec3::splat(0.5));
    let Some(shaded) = render(open(), edge.clone(), Some(plain()), |_| {}) else {
        return;
    };
    let unshaded = render(open(), edge, None, |_| {}).unwrap();
    for y in 4..60 {
        for x in 4..60 {
            let (a, b) = (shaded[y][x].x, unshaded[y][x].x);
            assert!((a - b).abs() < 0.01, "({x}, {y}): {a} shaded, {b} not");
            assert!((b - 0.5).abs() < 0.03, "({x}, {y}) is {b}");
        }
    }
}

/// Lit from the right, a surface tilted right is brighter than flat, and
/// one tilted left darker, as Lambert has it for light from the right
/// at the light's height.
#[test]
fn normals_turn_towards_the_light() {
    let tilt = |x: f32| Vec3::new(0.5 + 0.5 * x, 0.5, 0.0);
    let Some(pixels) = render(open(), from_right(0.5), Some(plain()), |world| {
        world.spawn(map_sprite(NORMALS, tilt(-0.6), -1.0));
        world.spawn(map_sprite(NORMALS, tilt(0.6), 1.0));
    }) else {
        return;
    };
    let flat = render(open(), from_right(0.5), Some(plain()), |_| {}).unwrap();
    let away = mean(&pixels, 8..28).x;
    let facing = mean(&pixels, 36..56).x;
    let level = mean(&flat, 36..56).x;
    // All from +x, l = (0.9, 0, 1) normalised: facing n·l / l.z = 1.34,
    // away 0.26; but light from the right also comes from up and down a
    // little, where tilting sideways changes less.
    assert!(facing > 1.1 * level, "facing {facing}, flat {level}");
    assert!(away < 0.7 * level, "away {away}, flat {level}");
}

/// A normal map's colour for a surface tilted by `xy` across the plane.
fn tilted(xy: Vec2) -> Vec3 {
    (xy * 0.5 + 0.5).extend(0.0)
}

/// With a lean, bumps are lit from where a lamp is within its quadrant: one
/// 24° up from straight right lights a surface tilted up more than one
/// tilted down. Without, its light comes from straight right, and they
/// match.
#[test]
fn lean_lights_bumps_from_the_lamp() {
    let mut scene = open();
    scene.fill_circle(
        Vec2::new(54.0, 22.0),
        2.0,
        LightMaterial::lamp(Vec3::splat(4.0)),
        0.0,
    );
    let up_over_down = |lean: f32| {
        let lit = |y: f32| {
            let shading = Shading { lean, ..plain() };
            let pixels = render(scene.clone(), EdgeRing::dark(), Some(shading), |world| {
                world.spawn(map_sprite(NORMALS, tilted(Vec2::new(0.0, y)), 0.0));
            })?;
            Some(mean(&pixels, 28..36).x)
        };
        Some(lit(0.5)? / lit(-0.5)?)
    };
    let Some(without) = up_over_down(0.0) else {
        return;
    };
    let with = up_over_down(1.0).unwrap();
    println!("up over down: {without} without a lean, {with} with");
    assert!((without - 1.0).abs() < 0.1, "without a lean: {without}");
    assert!(with > 1.3, "with a lean: {with}");
}

/// A lamp behind a wall doesn't turn the light on this side of it.
#[test]
fn lean_ignores_the_next_room() {
    let mut room = open();
    room.fill_rect(
        IVec2::new(33, 0),
        IVec2::new(35, 64),
        LightMaterial::wall(),
        0.0,
    );
    room.fill_circle(
        Vec2::new(10.0, 14.0),
        2.0,
        LightMaterial::lamp(Vec3::ONE),
        0.0,
    );
    let mut both = room.clone();
    both.fill_circle(
        Vec2::new(42.0, 32.0),
        2.0,
        LightMaterial::lamp(Vec3::splat(50.0)),
        0.0,
    );
    let lit = |scene: Painting| {
        let shading = Shading {
            lean: 1.0,
            ..plain()
        };
        render(scene, EdgeRing::dark(), Some(shading), |world| {
            world.spawn(map_sprite(NORMALS, tilted(Vec2::new(-0.5, 0.3)), 0.0));
        })
    };
    let Some(alone) = lit(room) else {
        return;
    };
    let beside = lit(both).unwrap();
    for y in 4..60 {
        for x in 24..32 {
            let (a, b) = (alone[y][x].x, beside[y][x].x);
            assert!(
                (a - b).abs() <= 0.02 * a + 0.004,
                "({x}, {y}): {a} alone, {b} with a lamp next door"
            );
        }
    }
}

/// Lit red from the right and blue from the left, a surface tilted right
/// is red and one tilted left is blue: each side's light keeps its colour.
#[test]
fn each_side_keeps_its_colour() {
    let edge = EdgeRing::from_fn(64, |angle| {
        let x = angle.cos();
        Vec3::new((x - 0.7).max(0.0), 0.0, (-x - 0.7).max(0.0))
    });
    let Some(pixels) = render(open(), edge, Some(plain()), |world| {
        world.spawn(map_sprite(NORMALS, tilted(Vec2::new(-0.8, 0.0)), -1.0));
        world.spawn(map_sprite(NORMALS, tilted(Vec2::new(0.8, 0.0)), 1.0));
    }) else {
        return;
    };
    let (left, right) = (mean(&pixels, 8..28), mean(&pixels, 36..56));
    println!("tilted left {left}, tilted right {right}");
    assert!(left.z > 4.0 * left.x, "tilted left: {left}");
    assert!(right.x > 4.0 * right.z, "tilted right: {right}");
}

/// The normal that mirrors light from the right into the view, half way
/// between it (0.9, 0, 1) and the view (0, 0, 1), across the plane.
fn mirrors_the_right() -> Vec2 {
    let h = Vec3::new(0.9, 0.0, 1.0).normalize() + Vec3::Z;
    h.normalize().truncate()
}

/// Turned to where light comes from, highlights sharpen down to a
/// roughness of 0.2; from the wedges' middles, only down to about 0.4.
#[test]
fn lean_sharpens_highlights() {
    let smooth_over_rougher = |lean: f32| {
        let shading = Shading {
            occlusion: 0.0,
            lean,
            ..Shading::default()
        };
        let pixels = render(open(), from_right(0.002), Some(shading), |world| {
            world.spawn(map_sprite(NORMALS, tilted(mirrors_the_right()), 0.0));
            world.spawn(map_sprite(MATERIAL, Vec3::new(0.35, 1.0, 0.0), -1.0));
            world.spawn(map_sprite(MATERIAL, Vec3::new(0.2, 1.0, 0.0), 1.0));
        })?;
        Some(mean(&pixels, 36..56).x / mean(&pixels, 8..28).x)
    };
    let Some(without) = smooth_over_rougher(0.0) else {
        return;
    };
    let with = smooth_over_rougher(1.0).unwrap();
    println!("smooth over rougher: {without} without a lean, {with} with");
    assert!((without - 1.0).abs() < 0.05, "without a lean: {without}");
    assert!(with > 3.0, "with a lean: {with}");
}

/// With bounce, light that's dim next to a lamp's counts as coming off
/// walls, and its highlights blur: sharp, each side of a room would shine
/// in metal like a lamp of its own. The brightest side's stay sharp, and
/// without bounce they all do.
#[test]
fn bounce_blurs_dim_highlights() {
    let shine = |bounce: Option<Bounce>| {
        let shading = Shading {
            occlusion: 0.0,
            ..Shading::default()
        };
        // From the right, and 3% as much from the left.
        let edge = EdgeRing::from_fn(64, |angle| {
            let x = angle.cos();
            Vec3::splat(0.002 * if x > 0.0 { x } else { -0.03 * x })
        });
        let pixels = render(open(), edge, Some(shading), |world| {
            let mut grids = world.query::<&mut LightGrid>();
            grids.single_mut(world).unwrap().lighting.bounce = bounce;
            // The left half mirrors the left, the right half the right.
            let left = tilted(-mirrors_the_right());
            world.spawn(map_sprite(NORMALS, left, -1.0));
            world.spawn(map_sprite(NORMALS, tilted(mirrors_the_right()), 1.0));
            world.spawn(map_sprite(MATERIAL, Vec3::new(0.2, 1.0, 0.0), 0.0));
        })?;
        Some((mean(&pixels, 8..28).x, mean(&pixels, 36..56).x))
    };
    let Some((dim, bright)) = shine(None) else {
        return;
    };
    let (dim_bounced, bright_bounced) = shine(Some(Bounce::default())).unwrap();
    println!("dim {dim}, {dim_bounced} with bounce; bright {bright}, {bright_bounced}");
    assert!(dim_bounced < 0.3 * dim, "dim: {dim}, {dim_bounced}");
    assert!(
        (bright_bounced / bright - 1.0).abs() < 0.02,
        "bright: {bright}, {bright_bounced}"
    );
}

/// A bevel two pixels wide blurs its highlight on both of them: sharp, it
/// would flash as the camera moves it between pixels.
#[test]
fn thin_bevels_blur_their_highlights() {
    let shading = Shading {
        occlusion: 0.0,
        ..Shading::default()
    };
    let Some(pixels) = render(open(), from_right(0.002), Some(shading), |world| {
        let mirror = tilted(mirrors_the_right());
        world.spawn(map_sprite(MATERIAL, Vec3::new(0.2, 1.0, 0.0), 0.0));
        world.spawn(map_sprite(NORMALS, mirror, -1.0));
        // Columns 48 and 49.
        world.spawn((
            Sprite::from_color(
                Color::linear_rgb(mirror.x, mirror.y, mirror.z),
                Vec2::new(2.0, SIZE as f32),
            ),
            Transform::from_xyz(17.0, 0.0, 0.0),
            RenderLayers::layer(NORMALS),
        ));
    }) else {
        return;
    };
    let wide = mean(&pixels, 8..24).x;
    let bevel = [48, 49].map(|x| mean(&pixels, x..x + 1).x);
    let flat = mean(&pixels, 54..60).x;
    println!("wide {wide}, bevel {bevel:?}, flat {flat}");
    for b in bevel {
        assert!(b < 0.25 * wide, "bevel {bevel:?}, wide {wide}");
        assert!(b > 2.0 * flat, "bevel {bevel:?}, flat {flat}");
    }
}

/// Grooves scatter light across themselves: turned a little off the angle
/// that mirrors the light, metal still shines if it's turned across its
/// brushing, and doesn't if it's turned along it.
#[test]
fn brushed_highlights_stretch_across_the_brushing() {
    let shading = Shading {
        occlusion: 0.0,
        ..Shading::default()
    };
    let shine = |brush: f32, off: Vec2| {
        let pixels = render(open(), from_right(0.002), Some(shading), |world| {
            let normal = tilted(mirrors_the_right() + off);
            world.spawn(map_sprite(NORMALS, normal, 0.0));
            world.spawn(map_sprite(MATERIAL, Vec3::new(0.35, 1.0, brush), 0.0));
        })?;
        Some(mean(&pixels, 24..40).x)
    };
    let (along_x, along_y) = (1.0, 0.5);
    let off = 0.15;
    let Some(x_across) = shine(along_x, Vec2::Y * off) else {
        return;
    };
    let x_along = shine(along_x, Vec2::X * off).unwrap();
    let y_across = shine(along_y, Vec2::X * off).unwrap();
    let y_along = shine(along_y, Vec2::Y * off).unwrap();
    println!("brushed along x: {x_across} across, {x_along} along; along y: {y_across}, {y_along}");
    assert!(x_across > 4.0 * x_along, "{x_across}, {x_along}");
    assert!(y_across > 4.0 * y_along, "{y_across}, {y_along}");
}

/// Brushing a hair either side of `x` is nearly one direction, stored as
/// nearly 0 and nearly 1: a lit sprite's texels blend to `x` between them,
/// not to the `y` half way between the numbers.
#[cfg(feature = "sprites")]
#[test]
fn brushing_blends_round_the_half_turn() {
    let shading = Shading {
        occlusion: 0.0,
        ..Shading::default()
    };
    let shine = |texels: [u8; 2]| {
        let pixels = render(open(), from_right(0.002), Some(shading), |world| {
            // Off the mirroring angle along `y`, so only brushing along `x`
            // shines.
            let normal = tilted(mirrors_the_right() + Vec2::Y * 0.15);
            world.spawn(map_sprite(NORMALS, normal, 0.0));
            let mut images = world.resource_mut::<Assets<Image>>();
            let [a, b] = texels;
            let mut material = Image::new(
                Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                vec![89, 255, a, 255, 89, 255, b, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            );
            material.sampler = bevy::image::ImageSampler::linear();
            let material = images.add(material);
            world.spawn(LitSprite {
                size: Some(Vec2::splat(SIZE as f32)),
                material: Some(material),
                ..default()
            });
        })?;
        Some((8..56).map(|x| pixels[32][x].x).collect::<Vec<_>>())
    };
    let Some(even) = shine([255, 255]) else {
        return;
    };
    // 0.7° either side: passing slowly through 0, which rounded to 8 bits
    // must not come out as no brushing.
    let blended = shine([1, 254]).unwrap();
    let worst = even.iter().zip(&blended).map(|(a, b)| b / a);
    let worst = worst.fold(f32::MAX, f32::min);
    println!("dimmest across the blend: {worst} of brushing along x");
    assert!(worst > 0.8, "{worst}");
}

/// Metal turned halfway towards the light mirrors it into the view: smooth,
/// it shines far brighter than rough.
#[test]
fn smooth_metal_shines() {
    // Half way between the light (0.9, 0, 1) and the view (0, 0, 1).
    let h = Vec3::new(0.9, 0.0, 1.0).normalize() + Vec3::Z;
    let h = h.normalize();
    let shading = Shading {
        occlusion: 0.0,
        ..Shading::default()
    };
    let Some(pixels) = render(open(), from_right(0.05), Some(shading), |world| {
        world.spawn(map_sprite(
            NORMALS,
            Vec3::new(0.5 + 0.5 * h.x, 0.5, 0.0),
            0.0,
        ));
        world.spawn(map_sprite(MATERIAL, Vec3::new(1.0, 1.0, 0.0), -1.0));
        world.spawn(map_sprite(MATERIAL, Vec3::new(0.0, 1.0, 0.0), 1.0));
    }) else {
        return;
    };
    let rough = mean(&pixels, 8..28).x;
    let smooth = mean(&pixels, 36..56).x;
    assert!(smooth > 4.0 * rough, "smooth {smooth}, rough {rough}");
}

/// Caked dirt shows the dirt's colour; soaking darkens a dielectric.
#[test]
fn dirt_and_water_change_the_surface() {
    let shading = plain();
    let Some(pixels) = render(
        open(),
        EdgeRing::uniform(Vec3::splat(0.8)),
        Some(shading),
        |world| {
            world.spawn(map_sprite(WEATHER, Vec3::new(0.0, 1.0, 0.0), -1.0));
            world.spawn(map_sprite(WEATHER, Vec3::new(1.0, 0.0, 0.0), 1.0));
        },
    ) else {
        return;
    };
    let dirty = mean(&pixels, 8..28);
    let wet = mean(&pixels, 36..56).x;
    let expect = shading.dirt * 0.8;
    assert!(
        (dirty - expect).abs().max_element() < 0.02,
        "dirty {dirty}, {expect} expected"
    );
    let expect = 0.8 * (1.0 - shading.wet_darkening);
    assert!((wet - expect).abs() < 0.03, "wet {wet}, {expect} expected");
}

/// An emissive map shows in the dark, as drawn.
#[test]
fn emissive_maps_glow_unlit() {
    let Some(pixels) = render(open(), EdgeRing::dark(), Some(plain()), |world| {
        world.spawn(map_sprite(EMISSIVE, Vec3::new(0.5, 0.0, 0.0), 1.0));
    }) else {
        return;
    };
    assert!(mean(&pixels, 8..28).x < 0.01);
    let glow = mean(&pixels, 36..56).x;
    assert!((glow - 0.5).abs() < 0.01, "glow {glow}");
}

/// Dirt hides as much of an emissive map as `dirt_cover` says, in
/// proportion to how thick it is.
#[test]
fn dirt_covers_emissive_maps() {
    for cover in [0.0, 0.8, 1.0] {
        let shading = Shading {
            dirt_cover: cover,
            ..plain()
        };
        let Some(pixels) = render(open(), EdgeRing::dark(), Some(shading), |world| {
            world.spawn(map_sprite(EMISSIVE, Vec3::new(0.5, 0.0, 0.0), 0.0));
            world.spawn(map_sprite(WEATHER, Vec3::new(0.0, 1.0, 0.0), -1.0));
            world.spawn(map_sprite(WEATHER, Vec3::new(0.0, 0.5, 0.0), 1.0));
        }) else {
            return;
        };
        let (caked, half) = (mean(&pixels, 8..28).x, mean(&pixels, 36..56).x);
        let expect = (0.5 * (1.0 - cover), 0.5 * (1.0 - 0.5 * cover));
        assert!((caked - expect.0).abs() < 0.01, "{cover}: caked {caked}");
        assert!((half - expect.1).abs() < 0.01, "{cover}: half {half}");
    }
}

/// Black art over the whole view, glowing red at 0.5.
fn glowing_black(world: &mut World) {
    world.spawn((
        Sprite::from_color(Color::BLACK, Vec2::splat(SIZE as f32)),
        Transform::from_xyz(0.0, 0.0, 1.0),
    ));
    world.spawn(map_sprite(EMISSIVE, Vec3::new(0.5, 0.0, 0.0), 0.0));
}

/// Checks that [`glowing_black`] glows the same in both halves of the view.
fn glows_all_over(pixels: &[Vec<Vec3>]) {
    for xs in [8..28, 36..56] {
        let glow = mean(pixels, xs.clone()).x;
        assert!((glow - 0.5).abs() < 0.01, "columns {xs:?} glow {glow}");
    }
}

/// What a light mask leaves unlit (a wall, say) still shows its own glow.
#[test]
fn emissive_maps_glow_where_the_mask_leaves_unlit() {
    let Some(pixels) = render_with(
        open(),
        EdgeRing::dark(),
        Some(plain()),
        |world| {
            glowing_black(world);
            world.spawn(map_sprite(MASK, Vec3::ONE, -1.0));
        },
        |camera| {
            camera.insert(LightMask {
                layers: RenderLayers::layer(MASK),
            });
        },
    ) else {
        return;
    };
    glows_all_over(&pixels);
}

/// So does what stands in unlit open space.
#[test]
fn emissive_maps_glow_in_unlit_space() {
    let mut scene = open();
    for y in 0..SIZE as i32 {
        for x in 32..SIZE as i32 {
            scene.set(IVec2::new(x, y), LightMaterial::EMPTY, 1.0);
        }
    }
    let Some(pixels) = render_with(
        scene,
        EdgeRing::dark(),
        Some(plain()),
        glowing_black,
        |camera| {
            let mut cascades = camera.get_mut::<RadianceCascades2d>().unwrap();
            cascades.unlit_space = true;
        },
    ) else {
        return;
    };
    glows_all_over(&pixels);
}

/// On a screen scaled to 200%, maps and masks still land on what they're
/// for: here a glow and the only unlit part, each away from the middle.
#[test]
fn maps_and_masks_line_up_on_scaled_screens() {
    let at = |layer: usize, colour: Vec3, x: f32, width: f32| {
        (
            Sprite::from_color(
                Color::linear_rgb(colour.x, colour.y, colour.z),
                Vec2::new(width, SIZE as f32),
            ),
            Transform::from_xyz(x, 0.0, 0.0),
            RenderLayers::layer(layer),
        )
    };
    let Some(pixels) = render_with(
        open(),
        EdgeRing::dark(),
        Some(plain()),
        |world| {
            // The view is 32 units across. The glow is 4 to 12 right of the
            // middle, and all but the leftmost 4 is lit, by no light.
            world.spawn(at(EMISSIVE, Vec3::new(0.5, 0.0, 0.0), 8.0, 8.0));
            world.spawn(at(MASK, Vec3::ONE, 2.0, 28.0));
        },
        |camera| {
            camera.insert(LightMask {
                layers: RenderLayers::layer(MASK),
            });
            let mut target = camera.get_mut::<RenderTarget>().unwrap();
            let RenderTarget::Image(image) = &mut *target else {
                unreachable!()
            };
            image.scale_factor = 2.0;
        },
    ) else {
        return;
    };
    let columns = [
        ("unlit", 1..7, 1.0),
        ("dark", 9..39, 0.0),
        ("glow", 41..55, 0.5),
        ("dark", 57..63, 0.0),
    ];
    for (name, xs, expect) in columns {
        let red = mean(&pixels, xs.clone()).x;
        assert!((red - expect).abs() < 0.01, "{name} at {xs:?} is {red}");
    }
}

/// A wall down the middle shades the floor right beside it, and not far
/// from it.
#[test]
fn walls_shade_the_floor_beside_them() {
    let wall = || {
        let mut scene = open();
        for y in 0..SIZE as i32 {
            for x in 30..34 {
                scene.set(IVec2::new(x, y), LightMaterial::wall(), 0.0);
            }
        }
        scene
    };
    let shading = |occlusion| Shading {
        specular: 0.0,
        occlusion,
        ..Shading::default()
    };
    let edge = EdgeRing::uniform(Vec3::splat(0.5));
    let Some(occluded) = render(wall(), edge.clone(), Some(shading(0.6)), |_| {}) else {
        return;
    };
    let open_sky = render(wall(), edge, Some(shading(0.0)), |_| {}).unwrap();
    let ratio = |x: usize| mean(&occluded, x..x + 1).x / mean(&open_sky, x..x + 1).x;
    assert!(ratio(28) < 0.9, "beside the wall: {}", ratio(28));
    assert!(ratio(4) > 0.99, "far from it: {}", ratio(4));
}

/// A raised block (a crate in the height map) shades the floor beside it.
#[test]
fn raised_surfaces_shade_the_floor_beside_them() {
    let shading = |occlusion| Shading {
        specular: 0.0,
        occlusion,
        wall_height: 0.0,
        ..Shading::default()
    };
    let edge = EdgeRing::uniform(Vec3::splat(0.5));
    let block = |world: &mut World| {
        world.spawn(map_sprite(NORMALS, Vec3::new(0.5, 0.5, 1.0), 1.0));
    };
    let Some(occluded) = render(open(), edge.clone(), Some(shading(0.6)), block) else {
        return;
    };
    let open_sky = render(open(), edge, Some(shading(0.0)), block).unwrap();
    let ratio = |x: usize| mean(&occluded, x..x + 1).x / mean(&open_sky, x..x + 1).x;
    assert!(ratio(30) < 0.9, "beside the block: {}", ratio(30));
    assert!(ratio(40) > 0.99, "on top of it: {}", ratio(40));
    assert!(ratio(2) > 0.99, "far from it: {}", ratio(2));
}

/// How much light occlusion leaves each column of `scene` in even light,
/// with `spawn`'s maps and `set_up` run on the camera.
fn left_by_occlusion(
    scene: &Painting,
    spawn: impl Fn(&mut World),
    set_up: impl Fn(&mut EntityWorldMut),
) -> Option<Vec<f32>> {
    let lit = |occlusion| {
        let shading = Shading {
            occlusion,
            ..plain()
        };
        let edge = EdgeRing::uniform(Vec3::splat(0.5));
        render_with(scene.clone(), edge, Some(shading), &spawn, &set_up)
    };
    let (occluded, open_sky) = (lit(1.0)?, lit(0.0)?);
    let column = |x: usize| mean(&occluded, x..x + 1).x / mean(&open_sky, x..x + 1).x;
    Some((0..SIZE as usize).map(column).collect())
}

/// A wall down the middle, four cells thick.
fn wall_down_the_middle() -> Painting {
    let mut scene = open();
    for y in 0..SIZE as i32 {
        for x in 30..34 {
            scene.set(IVec2::new(x, y), LightMaterial::wall(), 0.0);
        }
    }
    scene
}

/// Lamps are as dense as walls, but don't darken the floor they light.
#[test]
fn lamps_dont_shade_the_floor_beside_them() {
    let mut scene = open();
    scene.fill_circle(
        Vec2::splat(32.0),
        4.0,
        LightMaterial::lamp(Vec3::splat(0.2)),
        0.0,
    );
    let Some(left) = left_by_occlusion(&scene, |_| {}, |_| {}) else {
        return;
    };
    for x in (8..27).chain(37..56) {
        assert!(left[x] > 0.99, "beside the lamp, column {x}: {}", left[x]);
    }
}

/// Occlusion fades smoothly away from what casts it, with no steps.
#[test]
fn occlusion_fades_smoothly() {
    let block = |world: &mut World| {
        world.spawn(map_sprite(NORMALS, Vec3::new(0.5, 0.5, 1.0), 1.0));
    };
    let Some(left) = left_by_occlusion(&open(), block, |_| {}) else {
        return;
    };
    // The block starts at column 32; the radius is 24.
    println!("{:.3?}", &left[4..34]);
    for x in 6..31 {
        let step = left[x - 1] - left[x];
        assert!(step > -0.01, "lighter nearer the block at {x}: {step}");
        assert!(step < 0.05, "a step at {x}: {step}");
    }
    assert!(left[31] < 0.75, "beside the block: {}", left[31]);
}

/// Either side of a wall is as dark, whatever the viewport's place and
/// size: half-resolution occlusion lines up with the view. Each side has a
/// little noise of its own from its samples, but out of line, one side
/// would be darker all the way along.
#[test]
fn occlusion_lines_up_with_the_view() {
    for (x, width) in [(0, 64), (11, 46), (9, 44)] {
        let viewport = |camera: &mut EntityWorldMut| {
            camera.get_mut::<Camera>().unwrap().viewport = Some(Viewport {
                physical_position: UVec2::new(x, 4),
                physical_size: UVec2::new(width, 53),
                ..default()
            });
        };
        let Some(left) = left_by_occlusion(&wall_down_the_middle(), |_| {}, viewport) else {
            return;
        };
        // The wall is two columns either side of the viewport's middle.
        let middle = (x + width / 2) as usize;
        let apart: Vec<f32> = (3..19)
            .map(|away| left[middle - 1 - away] - left[middle + away])
            .collect();
        let lean = apart.iter().sum::<f32>() / apart.len() as f32;
        println!("{width} wide at {x}: {lean:.4} on average, {apart:.3?}");
        assert!(lean.abs() < 0.02, "{width} wide at {x}: {lean} on average");
        assert!(apart.iter().all(|a| a.abs() < 0.06), "{apart:?}");
    }
}

/// Floor drawn inside the edge of a wall's cell isn't as light as the top
/// of the wall, which would be a bright rim round walls: light climbs from
/// one to the other across the cell's edge.
#[test]
fn walls_have_no_bright_rim() {
    // Cells of four pixels: the wall fills two of them, columns 28 to 35.
    let mut scene = open();
    for y in 0..SIZE as i32 {
        for x in 28..36 {
            scene.set(IVec2::new(x, y), LightMaterial::wall(), 0.0);
        }
    }
    let coarse = |camera: &mut EntityWorldMut| {
        let grid = camera.world_scope(|world| {
            let mut grid = LightGrid::new(UVec2::splat(SIZE / 4), 4.0);
            grid.lighting.edge = EdgeRing::uniform(Vec3::splat(0.5));
            grid.lighting.direction = LightDirection::Mean;
            world.spawn(grid).id()
        });
        camera.get_mut::<RadianceCascades2d>().unwrap().grid = grid;
    };
    let Some(left) = left_by_occlusion(&scene, |_| {}, coarse) else {
        return;
    };
    println!("{:.3?}", &left[22..32]);
    let (beside, inside, on_top) = (left[27], left[28], left[31]);
    assert!(
        inside < beside + 0.7 * (on_top - beside),
        "{inside} just inside the wall's cell, {beside} beside it, {on_top} on top"
    );
}

/// A camera's light from a grid of cells `cell` pixels wide, lit evenly from
/// all round.
fn cells_of(camera: &mut EntityWorldMut, cell: u32) {
    let grid = camera.world_scope(|world| {
        let mut grid = LightGrid::new(UVec2::splat(SIZE / cell), cell as f32);
        grid.lighting.edge = EdgeRing::uniform(Vec3::splat(0.5));
        grid.lighting.direction = LightDirection::Mean;
        world.spawn(grid).id()
    });
    camera.get_mut::<RadianceCascades2d>().unwrap().grid = grid;
}

/// Walls' shade is darkest right beside where they're drawn, whatever the
/// size of the cells and wherever in one the wall's edge is: within three
/// pixels, since occlusion is worked out for every other one.
#[test]
fn walls_shade_from_their_edge_at_any_cell_size() {
    let mut scene = open();
    scene.fill_rect(
        IVec2::new(22, 0),
        IVec2::new(48, 64),
        LightMaterial::wall(),
        0.0,
    );
    for cell in [1, 2, 4, 8] {
        let Some(left) = left_by_occlusion(&scene, |_| {}, |camera| cells_of(camera, cell)) else {
            return;
        };
        println!("cells of {cell}: {:.3?}", &left[10..26]);
        // Deep in the wall there's no light to take any of (0 / 0).
        let darkest = (0..30)
            .filter(|&x| left[x].is_finite())
            .min_by(|&a, &b| left[a].total_cmp(&left[b]))
            .unwrap();
        assert!(
            (19..=22).contains(&darkest),
            "cells of {cell}: darkest at column {darkest}, and the wall starts at 22"
        );
    }
}

/// Light on a thick wall fades from its face inwards, with no dark lines or
/// patches on the way, and its corners are lit like its faces.
#[test]
fn thick_walls_fade_inwards_evenly() {
    let mut scene = open();
    scene.fill_rect(
        IVec2::new(16, 16),
        IVec2::new(48, 48),
        LightMaterial::wall(),
        0.0,
    );
    for cell in [2, 4, 8] {
        let edge = EdgeRing::uniform(Vec3::splat(0.5));
        let set_up = |camera: &mut EntityWorldMut| cells_of(camera, cell);
        let Some(pixels) = render_with(scene.clone(), edge, Some(plain()), |_| {}, set_up) else {
            return;
        };
        let face: Vec<f32> = (16..32).map(|x| pixels[32][x].x).collect();
        let corner: Vec<f32> = (16..32).map(|i| pixels[i][i].x).collect();
        println!("cells of {cell}: face {face:.3?}, corner {corner:.3?}");
        for (name, line) in [("face", &face), ("corner", &corner)] {
            assert!(
                line.windows(2).all(|two| two[1] <= two[0] + 0.02 * face[0]),
                "cells of {cell}: light rises going in from the {name}: {line:.3?}"
            );
        }
        assert!(
            corner[0] > 0.5 * face[0],
            "cells of {cell}: a dark corner, {} next to {}",
            corner[0],
            face[0]
        );
    }
}

/// Halfway between two grids of the same scene, occlusion is as with one.
#[test]
fn crossfades_keep_occlusion() {
    let scene = wall_down_the_middle();
    let to_another = |camera: &mut EntityWorldMut| {
        let other = camera.world_scope(|world| {
            let mut grid = LightGrid::new(UVec2::splat(SIZE), 1.0);
            grid.lighting.edge = EdgeRing::uniform(Vec3::splat(0.5));
            grid.lighting.direction = LightDirection::Mean;
            world.spawn(grid).id()
        });
        camera.get_mut::<RadianceCascades2d>().unwrap().crossfade = Some((other, 0.5));
    };
    let Some(one) = left_by_occlusion(&scene, |_| {}, |_| {}) else {
        return;
    };
    let two = left_by_occlusion(&scene, |_| {}, to_another).unwrap();
    for x in (4..29).chain(35..60) {
        assert!(
            (one[x] - two[x]).abs() < 0.01,
            "column {x}: {}, {}",
            one[x],
            two[x]
        );
    }
}

/// Something standing `height` (1 is [`Shading::height`]) in the height map,
/// over columns `xs` and rows `ys` of the view.
fn thing(xs: std::ops::Range<u32>, ys: std::ops::Range<u32>, height: f32) -> impl Bundle {
    let (min, max) = (
        Vec2::new(xs.start as f32, ys.start as f32),
        Vec2::new(xs.end as f32, ys.end as f32),
    );
    let centre = (min + max) / 2.0 - SIZE as f32 / 2.0;
    (
        Sprite::from_color(Color::linear_rgb(0.5, 0.5, height), max - min),
        Transform::from_xyz(centre.x, -centre.y, height),
        RenderLayers::layer(NORMALS),
    )
}

/// How much of `scene`'s light, and `sun`'s, the shadows of `spawn`'s things
/// leave each pixel. Shadows are as long as what casts them is high, 16
/// pixels at most, and the sun's twice that.
fn left_by_shadows(
    scene: &Painting,
    sun: Option<LightSun>,
    spawn: impl Fn(&mut World),
    set_up: impl Fn(&mut EntityWorldMut),
) -> Option<Vec<Vec<f32>>> {
    let lit = |shadows| {
        let shading = Shading { shadows, ..plain() };
        let spawn = |world: &mut World| {
            let mut grids = world.query::<&mut LightGrid>();
            grids.single_mut(world).unwrap().lighting.sun = sun;
            spawn(world);
        };
        render_with(
            scene.clone(),
            EdgeRing::dark(),
            Some(shading),
            spawn,
            &set_up,
        )
    };
    let (shadowed, bare) = (lit(1.0)?, lit(0.0)?);
    let ratio = |(a, b): (&Vec<Vec3>, &Vec<Vec3>)| {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.element_sum() / b.element_sum())
            .collect()
    };
    Some(shadowed.iter().zip(&bare).map(ratio).collect())
}

/// A room with a lamp in the middle of its right side.
fn lamp_at_right() -> Painting {
    let mut scene = open();
    scene.fill_circle(
        Vec2::new(60.0, 32.0),
        2.0,
        LightMaterial::lamp(Vec3::splat(8.0)),
        0.0,
    );
    scene
}

/// How many pixels in a row left of column `x` are more than half in shadow.
fn shadow_length(row: &[f32], x: usize) -> usize {
    row[..x]
        .iter()
        .rev()
        .take_while(|&&left| left < 0.5)
        .count()
}

/// Shadows fall away from the lamp, as long as what casts them is high.
#[test]
fn shadows_are_as_long_as_things_are_high() {
    for (height, expect) in [(0.25, 4), (0.5, 8), (1.0, 16)] {
        let block = |world: &mut World| {
            world.spawn(thing(36..40, 20..44, height));
        };
        let Some(left) = left_by_shadows(&lamp_at_right(), None, block, |_| {}) else {
            return;
        };
        let row = &left[32];
        let length = shadow_length(row, 36);
        println!("{height} high: {length} long: {:.2?}", &row[10..48]);
        assert!(length.abs_diff(expect) <= 2, "{height} high: {length} long");
        assert!(row[42..56].iter().all(|&l| l > 0.98), "towards the lamp");
        assert!(row[37..39].iter().all(|&l| l > 0.95), "on top of it");
        assert!(left[8][30] > 0.98, "off to one side");
    }
}

/// A shadow falls in part on something lower, and not on what's as high or
/// higher, or on a wall.
#[test]
fn shadows_leave_higher_things_and_walls() {
    let on = |height: f32| {
        let block = |world: &mut World| {
            world.spawn(thing(40..44, 16..48, 0.5));
            world.spawn(thing(24..40, 16..48, height));
        };
        let left = left_by_shadows(&lamp_at_right(), None, block, |_| {})?;
        Some(shadow_length(&left[32], 40))
    };
    let Some(floor) = on(0.0) else {
        return;
    };
    let (lower, level, higher) = (on(0.25).unwrap(), on(0.5).unwrap(), on(0.75).unwrap());
    println!("{floor} on the floor, {lower} on lower, {level} level, {higher} higher");
    assert!(floor.abs_diff(8) <= 2, "on the floor: {floor}");
    assert!(lower.abs_diff(4) <= 2, "on something lower: {lower}");
    assert_eq!((level, higher), (0, 0));

    let mut scene = lamp_at_right();
    scene.fill_rect(
        IVec2::new(28, 0),
        IVec2::new(34, 64),
        LightMaterial::wall(),
        0.0,
    );
    let block = |world: &mut World| {
        world.spawn(thing(37..41, 16..48, 1.0));
    };
    let left = left_by_shadows(&scene, None, block, |_| {}).unwrap();
    println!("by a wall: {:.2?}", &left[32][28..44]);
    assert!(left[32][35] < 0.5, "on the floor before the wall");
    // The wall's lit edge: further in there's no light to take any of.
    assert!(left[32][33] > 0.98, "on the wall");
}

/// Between a red lamp and a blue one, each side's shadow takes only the
/// light of the lamp that casts it.
#[test]
fn each_lamp_casts_its_own_shadow() {
    let mut scene = open();
    scene.fill_circle(
        Vec2::new(60.0, 32.0),
        2.0,
        LightMaterial::lamp(Vec3::X * 8.0),
        0.0,
    );
    scene.fill_circle(
        Vec2::new(4.0, 32.0),
        2.0,
        LightMaterial::lamp(Vec3::Z * 8.0),
        0.0,
    );
    let shading = Shading {
        shadows: 1.0,
        ..plain()
    };
    let Some(pixels) = render(scene, EdgeRing::dark(), Some(shading), |world| {
        world.spawn(thing(30..34, 20..44, 0.5));
    }) else {
        return;
    };
    let (left, right) = (pixels[32][27], pixels[32][36]);
    println!("left {left}, right {right}");
    assert!(left.x < 0.1 * left.z, "red's shadow: {left}");
    assert!(right.z < 0.1 * right.x, "blue's shadow: {right}");
}

/// A lamp of one colour casts the shadow a white one does: the channels it
/// has no light in don't count as light from all over.
#[test]
fn shadows_fall_the_same_whatever_the_colour() {
    let by = |light: Vec3| {
        let mut scene = open();
        // Well off the middle of the quadrant it shines from.
        scene.fill_circle(Vec2::new(58.0, 17.0), 2.0, LightMaterial::lamp(light), 0.0);
        let block = |world: &mut World| {
            world.spawn(thing(30..34, 30..34, 1.0));
        };
        left_by_shadows(&scene, None, block, |_| {})
    };
    let Some(white) = by(Vec3::splat(8.0)) else {
        return;
    };
    let deepest = white.iter().flatten().fold(1.0f32, |a, &b| a.min(b));
    assert!(deepest < 0.3, "there's a shadow: {deepest}");
    for colour in [Vec3::X, Vec3::Y, Vec3::Z] {
        let one = by(colour * 8.0).unwrap();
        let most = white
            .iter()
            .flatten()
            .zip(one.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        println!("{colour}: {most:.3} from white's at most");
        assert!(most < 0.05, "{colour}: {most}");
    }
}

/// With `LightDirection::MeanAndSpread`, a long lamp's shadows are softer than a small
/// one's as far away, whatever `shadow_softness` says; without, they're alike.
#[test]
fn shadows_are_as_soft_as_lamps_are_wide() {
    // How many rows the shadow's edge fades over, away from what casts it.
    let edge = |half: i32, spread: bool| {
        let mut scene = open();
        let (min, max) = (IVec2::new(58, 32 - half), IVec2::new(62, 32 + half));
        scene.fill_rect(min, max, LightMaterial::lamp(Vec3::splat(8.0)), 0.0);
        let block = |world: &mut World| {
            let mut grids = world.query::<&mut LightGrid>();
            if spread {
                let settings = &mut grids.single_mut(world).unwrap().lighting;
                settings.direction = LightDirection::MeanAndSpread;
            }
            world.spawn(thing(26..30, 22..42, 1.0));
        };
        let left = left_by_shadows(&scene, None, block, |_| {})?;
        let column: Vec<f32> = left.iter().map(|row| row[19]).collect();
        println!("lamp {half}, spread {spread}: {:.2?}", &column[10..54]);
        assert!(column[32] < 0.2, "in the middle: {}", column[32]);
        Some(column.iter().filter(|l| (0.1..0.9).contains(*l)).count())
    };
    let Some(small) = edge(2, true) else {
        return;
    };
    let long = edge(14, true).unwrap();
    let (small_guess, long_guess) = (edge(2, false).unwrap(), edge(14, false).unwrap());
    println!("{small} and {long} rows, guessed {small_guess} and {long_guess}");
    assert!(long >= small + 4, "{small} and {long}");
    assert!(small_guess.abs_diff(long_guess) <= 2);
}

/// The sun's shadows have their own length and are crisp, whatever the
/// lamps are doing, and turn with the camera.
#[test]
fn the_sun_casts_crisp_shadows() {
    let mut scene = open();
    scene.fill_circle(
        Vec2::new(4.0, 32.0),
        2.0,
        LightMaterial::lamp(Vec3::splat(0.5)),
        0.0,
    );
    for y in 0..SIZE as i32 {
        for x in 0..SIZE as i32 {
            if x > 56 {
                scene.set(IVec2::new(x, y), LightMaterial::EMPTY, 1.0);
            }
        }
    }
    // From the right.
    let sun = Some(LightSun::new(Dir2::X, Vec3::splat(4.0)));
    let block = |world: &mut World| {
        world.spawn(thing(40..44, 20..44, 0.5));
    };
    let Some(left) = left_by_shadows(&scene, sun, block, |_| {}) else {
        return;
    };
    let row = &left[32];
    println!("{:.2?}", &row[16..46]);
    assert!(shadow_length(row, 40).abs_diff(16) <= 1, "{row:.2?}");
    let part = |l: &&f32| **l > 0.55 && **l < 0.95;
    assert!(row[12..40].iter().filter(part).count() <= 2, "{row:.2?}");
    // Turned a quarter anticlockwise, the camera sees the sun at the bottom.
    let turned = left_by_shadows(&scene, sun, block, |camera| {
        camera.insert(Transform::from_rotation(Quat::from_rotation_z(FRAC_PI_2)));
    })
    .unwrap();
    for i in 8..56 {
        // Pixels of one are between those of the other.
        let near = (31..33).any(|x| (turned[i][x] - row[i]).abs() < 0.3);
        assert!(near, "{i}: {} turned, {} not", turned[i][31], row[i]);
    }
}

/// Shadows are only looked for in tiles that something's could reach. Those
/// of something small reach all the way whichever way they fall, and across
/// however many tiles.
#[test]
fn small_things_cast_whole_shadows() {
    let mut scene = open();
    let last = SIZE as i32 - 1;
    for i in 0..=last {
        for cell in [(i, 0), (i, last), (0, i), (last, i)] {
            scene.set(cell.into(), LightMaterial::EMPTY, 1.0);
        }
    }
    // Each in the corner towards the sun, and just off a tile's edge.
    for (angle, x, y) in [(-0.6, 49, 47), (-2.3, 15, 47), (2.5, 17, 15), (0.8, 47, 15)] {
        let sun = Dir2::from_angle(angle);
        // In pixels, whose rows count down.
        let toward = Vec2::new(sun.x, -sun.y);
        let sun = Some(LightSun::new(sun, Vec3::splat(4.0)));
        let block = |world: &mut World| {
            world.spawn(thing(x..x + 3, y..y + 3, 1.0));
        };
        let Some(left) = left_by_shadows(&scene, sun, block, |_| {}) else {
            return;
        };
        // How much is left this far along its middle.
        let along = |distance: f32| {
            let at = Vec2::new(x as f32, y as f32) + 1.0 - toward * distance;
            left[at.y.round() as usize][at.x.round() as usize]
        };
        let lefts: Vec<f32> = (0..38).map(|d| along(d as f32)).collect();
        println!("{angle}: {lefts:.2?}");
        // 32 pixels, from somewhere on it.
        assert!(
            lefts[4..30].iter().all(|&l| l < 0.5),
            "{angle}: {lefts:.2?}"
        );
        assert!(
            lefts[36..].iter().all(|&l| l > 0.95),
            "{angle}: {lefts:.2?}"
        );
    }
}

/// A lit sprite's normal map turns with it: tilted towards its own `+x`
/// and turned a quarter anticlockwise, it faces up, towards light from
/// above, and is brighter than flat; unturned, it faces sideways, and is
/// darker.
#[cfg(feature = "sprites")]
#[test]
fn lit_sprites_turn_their_normals() {
    let from_above = || EdgeRing::from_fn(64, |a| Vec3::splat(0.5 * a.sin().max(0.0)));
    let lit = |turn: f32| {
        move |world: &mut World| {
            let mut images = world.resource_mut::<Assets<Image>>();
            let normals = images.add(Image::new(
                Extent3d::default(),
                TextureDimension::D2,
                vec![204, 128, 0, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            ));
            world.spawn((
                LitSprite {
                    size: Some(Vec2::splat(SIZE as f32)),
                    normals: Some(normals),
                    ..default()
                },
                Transform::from_rotation(Quat::from_rotation_z(turn)),
            ));
        }
    };
    let Some(turned) = render(open(), from_above(), Some(plain()), lit(FRAC_PI_2)) else {
        return;
    };
    let unturned = render(open(), from_above(), Some(plain()), lit(0.0)).unwrap();
    let flat = render(open(), from_above(), Some(plain()), |_| {}).unwrap();
    let (turned, unturned, flat) = (
        mean(&turned, 24..40).x,
        mean(&unturned, 24..40).x,
        mean(&flat, 24..40).x,
    );
    assert!(turned > 1.1 * flat, "turned {turned}, flat {flat}");
    assert!(unturned < 0.95 * flat, "unturned {unturned}, flat {flat}");
}

/// How bright a sprite covering the view is with light from the right, its
/// normals tilted by each of `texels` in turn from its left: `sprite` is
/// what else it has.
#[cfg(feature = "sprites")]
fn lit_from_right(texels: &[Vec2], sprite: impl Bundle) -> Option<Vec<Vec<Vec3>>> {
    render(open(), from_right(0.5), Some(plain()), |world| {
        let data = texels.iter().flat_map(|&xy| {
            let n = tilted(xy) * 255.0;
            [n.x.round() as u8, n.y.round() as u8, 0, 255]
        });
        let mut normals = Image::new(
            Extent3d {
                width: texels.len() as u32,
                ..default()
            },
            TextureDimension::D2,
            data.collect(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        // Blends neighbours, where it's let.
        normals.sampler = bevy::image::ImageSampler::linear();
        let normals = world.resource_mut::<Assets<Image>>().add(normals);
        world.spawn((
            LitSprite {
                size: Some(Vec2::splat(SIZE as f32)),
                normals: Some(normals),
                ..default()
            },
            sprite,
        ));
    })
}

/// Mirrored, a sprite's sides face the other way: however it's mirrored,
/// it's as bright as one drawn that way round.
#[cfg(feature = "sprites")]
#[test]
fn lit_sprites_mirror_their_normals() {
    let tilt = Vec2::new(0.6, 0.0);
    let bright = |tilt: Vec2, flip_x: bool, flip_y: bool, scale: Vec3| {
        let sprite = Sprite {
            flip_x,
            flip_y,
            custom_size: Some(Vec2::splat(SIZE as f32)),
            ..default()
        };
        let pixels = lit_from_right(&[tilt], (sprite, Transform::from_scale(scale)))?;
        Some(mean(&pixels, 24..40).x)
    };
    let Some(towards) = bright(tilt, false, false, Vec3::ONE) else {
        return;
    };
    let away = bright(-tilt, false, false, Vec3::ONE).unwrap();
    assert!(towards > 2.0 * away, "towards {towards}, away {away}");
    let left = Vec3::new(-1.0, 1.0, 1.0);
    let down = Vec3::new(1.0, -1.0, 1.0);
    for (name, got, want) in [
        ("flip_x", bright(tilt, true, false, Vec3::ONE), away),
        ("flip_y", bright(tilt, false, true, Vec3::ONE), towards),
        ("scale x", bright(tilt, false, false, left), away),
        ("scale y", bright(tilt, false, false, down), towards),
        (
            "flip_x and scale x",
            bright(tilt, true, false, left),
            towards,
        ),
    ] {
        let got = got.unwrap();
        assert!((got / want - 1.0).abs() < 0.05, "{name}: {got}, not {want}");
    }
}

/// Showing part of its image, a sprite shows the same part of its maps, and
/// none of what's beside it, even right at its edges.
#[cfg(feature = "sprites")]
#[test]
fn lit_sprites_show_part_of_their_maps() {
    let (right, left) = (Vec2::new(0.6, 0.0), Vec2::new(-0.6, 0.0));
    let Some(want) = lit_from_right(&[left], ()) else {
        return;
    };
    let sprite = Sprite {
        rect: Some(Rect::new(1.0, 0.0, 2.0, 1.0)),
        custom_size: Some(Vec2::splat(SIZE as f32)),
        ..default()
    };
    let got = lit_from_right(&[right, left, right], sprite).unwrap();
    for (y, (got, want)) in got.iter().zip(&want).enumerate() {
        for (x, (got, want)) in got.iter().zip(want).enumerate() {
            let off = (got.x - want.x).abs();
            assert!(off < 0.01, "({x}, {y}): {}, not {}", got.x, want.x);
        }
    }
}

/// An app with the plugin and no window, and a `SIZE` × `SIZE` image to
/// render into. `None` without a GPU.
fn lit_app() -> Option<(App, Handle<Image>)> {
    Headless::new()?;
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>(),
        LightingPlugin,
    ))
    .insert_resource(ClearColor(Color::BLACK));
    app.finish();
    app.cleanup();
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            SIZE,
            SIZE,
            TextureFormat::Rgba16Float,
            None,
        ));
    Some((app, target))
}

/// Steps `app` until a screenshot of `target` comes back, and returns each
/// pixel's linear RGB, row 0 at the top.
fn capture(app: &mut App, target: &Handle<Image>) -> Vec<Vec<Vec3>> {
    let captured: Arc<Mutex<Option<Image>>> = Arc::default();
    // By the clock, not by frames: the picture comes back in the GPU's own
    // time, however quick frames are.
    let started = Instant::now();
    for frame in 0.. {
        app.update();
        if frame == 20 {
            let captured = captured.clone();
            let world = app.world_mut();
            // As the camera has it: at another scale it's another target.
            let target = world
                .query::<&RenderTarget>()
                .iter(world)
                .find(|t| t.as_image() == Some(target))
                .expect("no camera draws the target")
                .clone();
            world
                .spawn(Screenshot(target))
                .observe(move |shot: On<ScreenshotCaptured>| {
                    *captured.lock().unwrap() = Some(shot.image.clone());
                });
        }
        if captured.lock().unwrap().is_some() || started.elapsed() > Duration::from_secs(20) {
            break;
        }
    }
    let image = captured
        .lock()
        .unwrap()
        .take()
        .expect("no screenshot captured");
    (0..SIZE)
        .map(|y| {
            (0..SIZE)
                .map(|x| {
                    let c = image.get_color_at(x, y).unwrap().to_linear();
                    Vec3::new(c.red, c.green, c.blue)
                })
                .collect()
        })
        .collect()
}
