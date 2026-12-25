//! The painting: what every canvas cell is, the images made from it, and
//! painting with the mouse.
//!
//! The painting lives on a fine 1024² canvas (2 world units per cell),
//! which the light grid draws as a layer: the GPU averages its emission and
//! absorption per world unit over each grid cell and scales them by the cell
//! size, every frame, so a 1-cell wall stays opaque at every resolution and
//! changing the cell size redraws nothing on the CPU. A stroke rewrites only
//! the canvas cells it touched (Bevy still uploads the images whole). A
//! sprite shows the canvas as albedo; the plugin multiplies it by the light.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::kinds::{self, FLOOR, KIND_COUNT, Kind, per_unit};
use crate::scenes::SceneChoice;
use crate::sky::Sky;
use crate::{FINE, WORLD};

/// The painting, at `FINE` resolution, row 0 at the top, the images made
/// from it, and the state the keys change.
#[derive(Resource)]
pub struct Canvas {
    pub kinds: Vec<Kind>,
    pub images: CanvasImages,
    /// Index into `CELL_SIZES`.
    pub cell_size: usize,
    pub scene: SceneChoice,
    pub sky: Sky,
    /// Towards the sun, in the grid's frame (clockwise on screen).
    pub sun_angle: f32,
    /// Whether sunlit floors light their rooms.
    pub bounce: bool,
    /// Whether light bounces off walls (`G`).
    pub gi: bool,
    /// Whether only what's in view is lit, not the whole grid (`F`).
    pub only_seen: bool,
    /// Whether smoke glows in the light crossing it, with `gi` (`Y`).
    pub fog: bool,
    /// Whether pixels are shaded by their surface maps (`X`).
    pub shading: bool,
    /// Whether light is shaded as coming from where its lamps are, rather
    /// than from its wedge's middle (`E`).
    pub lean: bool,
    /// How much of a screen's glow dirt hides, 0 to 1.
    pub dirt_cover: f32,
    /// Whether the control desk is dirty.
    pub grime: bool,
    /// How far light travels, in metres; `None` across the whole grid.
    pub range: Option<f32>,
    /// The grid lights a band this high for its width (`--oblong`).
    pub oblong: Option<f32>,
    /// Whether the lamps move and flicker.
    pub animate: bool,
    /// Whether the mains are on (`P`).
    pub power: bool,
    /// Canvas cells changed since the images were last written: from `.0`
    /// (inclusive) to `.1` (exclusive).
    pub dirty: Option<(UVec2, UVec2)>,
    /// The scene was switched or reset, so its lamps and labels must be too.
    pub new_scene: bool,
}

impl Canvas {
    /// Marks canvas cells from `min` to `max` (exclusive) as changed.
    pub fn touch(&mut self, min: UVec2, max: UVec2) {
        self.dirty = Some(match self.dirty {
            Some((a, b)) => (a.min(min), b.max(max)),
            None => (min, max),
        });
    }

    pub fn touch_all(&mut self) {
        self.touch(UVec2::ZERO, UVec2::splat(FINE));
    }

    /// Repaints the canvas with `scene`.
    pub fn load(&mut self, scene: SceneChoice) {
        self.scene = scene;
        self.kinds = scene.build().kinds;
        self.touch_all();
        self.new_scene = true;
    }
}

/// The images made from the canvas: the light layer's two, the glow and
/// the albedo the sprite shows.
pub struct CanvasImages {
    pub emission: Handle<Image>,
    pub absorption: Handle<Image>,
    pub glow: Handle<Image>,
    pub albedo: Handle<Image>,
}

/// Four half floats.
fn halves(values: [f32; 4]) -> [u8; 8] {
    let mut bytes = [0; 8];
    for (i, v) in values.into_iter().enumerate() {
        bytes[2 * i..2 * i + 2].copy_from_slice(&half::f16::from_f32(v).to_le_bytes());
    }
    bytes
}

/// A kind's texels in the layer's two images and the glow image.
struct KindTexels {
    emission: [u8; 8],
    absorption: [u8; 8],
    glow: [u8; 8],
}

fn kind_texels(kind: Kind) -> KindTexels {
    let info = kinds::info(kind);
    let m = info.material;
    let unit = per_unit(m);
    let open = f32::from(u8::from(info.open));
    // What a canvas cell shows of itself, as `glow_image` works it out.
    let glow = Vec3::from_array(std::array::from_fn(|i| {
        let (e, a) = (m.emission[i], m.absorption[i]);
        if a > 1e-4 {
            e * (1.0 - (-a).exp()) / a
        } else {
            e
        }
    }));
    KindTexels {
        // Scattering per world unit in alpha: smoke scatters most of what
        // it takes.
        emission: halves(
            unit.emission
                .extend(info.scatter * unit.absorption.min_element())
                .to_array(),
        ),
        absorption: halves(unit.absorption.extend(open).to_array()),
        glow: halves(glow.extend(0.0).to_array()),
    }
}

fn canvas_image(bytes_per_texel: usize, format: TextureFormat) -> Image {
    Image::new(
        Extent3d {
            width: FINE,
            height: FINE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; (FINE * FINE) as usize * bytes_per_texel],
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// The canvas's images, written from `kinds`.
pub fn canvas_images(kinds: &[Kind], images: &mut Assets<Image>) -> CanvasImages {
    let mut albedo = canvas_image(4, TextureFormat::Rgba8UnormSrgb);
    albedo.sampler = ImageSampler::nearest();
    let handles = CanvasImages {
        emission: images.add(canvas_image(8, TextureFormat::Rgba16Float)),
        absorption: images.add(canvas_image(8, TextureFormat::Rgba16Float)),
        glow: images.add(canvas_image(8, TextureFormat::Rgba16Float)),
        albedo: images.add(albedo),
    };
    write_canvas(kinds, &handles, images, UVec2::ZERO, UVec2::splat(FINE));
    handles
}

/// Rewrites canvas cells from `min` to `max` (exclusive) in each of the
/// canvas's images, in place. Bevy still uploads each image whole.
pub fn write_canvas(
    kinds: &[Kind],
    handles: &CanvasImages,
    images: &mut Assets<Image>,
    min: UVec2,
    max: UVec2,
) {
    let texels: Vec<KindTexels> = (0..KIND_COUNT as Kind).map(kind_texels).collect();
    let mut write =
        |handle: &Handle<Image>, size: usize, bytes: &dyn Fn(Kind, IVec2) -> [u8; 8]| {
            let Some(mut image) = images.get_mut(handle) else {
                return;
            };
            let Some(data) = image.data.as_mut() else {
                return;
            };
            for y in min.y..max.y {
                for x in min.x..max.x {
                    let i = (y * FINE + x) as usize;
                    let cell = IVec2::new(x as i32, y as i32);
                    data[i * size..(i + 1) * size].copy_from_slice(&bytes(kinds[i], cell)[..size]);
                }
            }
        };
    write(&handles.emission, 8, &|k, _| texels[k as usize].emission);
    write(&handles.absorption, 8, &|k, _| {
        texels[k as usize].absorption
    });
    write(&handles.glow, 8, &|k, _| texels[k as usize].glow);
    write(&handles.albedo, 4, &|k, cell| {
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&kinds::albedo(k, cell));
        bytes
    });
}

/// A canvas cell position (`x` right, `y` down from the top left) in the
/// world.
pub fn canvas_to_world(at: Vec2) -> Vec2 {
    Vec2::new(
        at.x * kinds::CANVAS_CELL - WORLD / 2.0,
        WORLD / 2.0 - at.y * kinds::CANVAS_CELL,
    )
}

/// What the brush paints, and how big it is.
#[derive(Resource)]
pub struct Brush {
    pub kind: Kind,
    /// In canvas cells.
    pub radius: f32,
}

/// Left paints the brush's kind, right erases (paints floor).
pub fn paint(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::MainCamera>>,
    brush: Res<Brush>,
    mut canvas: ResMut<Canvas>,
) {
    let kind = if mouse.pressed(MouseButton::Left) {
        brush.kind
    } else if mouse.pressed(MouseButton::Right) {
        FLOOR
    } else {
        return;
    };
    let (Ok(window), Ok((camera, transform))) = (windows.single(), cameras.single()) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(world) = camera.viewport_to_world_2d(transform, cursor) else {
        return;
    };
    // Canvas cells: x right, y down from the top left.
    let centre = Vec2::new(world.x + WORLD / 2.0, WORLD / 2.0 - world.y) / kinds::CANVAS_CELL;
    let r = brush.radius;
    let min = (centre - r).floor().max(Vec2::ZERO).as_uvec2();
    let max = (centre + r).ceil().min(Vec2::splat(FINE as f32)).as_uvec2();
    for y in min.y..max.y {
        for x in min.x..max.x {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            if p.distance_squared(centre) <= r * r {
                canvas.kinds[(y * FINE + x) as usize] = kind;
            }
        }
    }
    canvas.touch(min, max);
}
