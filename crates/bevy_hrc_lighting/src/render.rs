//! The render world: each [`LightGrid`]'s inputs drawn from the world's
//! shapes and canvases and lit by its [`HrcEngine`], before the cameras, and
//! the composite after each lit camera's main pass.

use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::Core2dSystems;
use bevy::core_pipeline::schedule::{Core2d, camera_driver};
use bevy::math::Affine2;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{
    RenderAdapter, RenderContext, RenderDevice, RenderGraph, RenderQueue, ViewQuery,
};
use bevy::render::texture::{CachedTexture, GpuImage, TextureCache};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderSystems};
use hrc_lighting::gpu::wgpu::{self, util::BufferInitDescriptor};

use super::{
    Background, LightCanvas, LightCanvasAlbedo, LightGrid, LightMaskImage, LightShape, LightShapes,
    LightSurfaceImages, LightView, LightingSystems, RadianceCascades2d, Upscale,
};
use hrc_lighting::gpu::textures::output_texture;
use hrc_lighting::gpu::{GpuLayer, HrcEngine, Outputs, Painter, Storage, filled_buffer, shaders};
use hrc_lighting::reference::hrc::{GridSettings, Quadrant};
use hrc_lighting::scene::{SIDE_STEP, valid_side};
use hrc_lighting::shapes::{GridShape, Placement, Shape};
use hrc_lighting::{Bounce, EdgeRing, Lobes, Sun};

pub(super) fn build(render_app: &mut SubApp) {
    render_app
        .init_resource::<ExtractedGrids>()
        .init_resource::<ExtractedShapes>()
        .init_resource::<ExtractedCanvases>()
        .init_resource::<ImageChanges>()
        // Made anew if the GPU is lost, with whatever device comes next.
        .init_gpu_resource::<GridEngines>()
        .init_gpu_resource::<CompositePipelines>()
        .add_systems(
            ExtractSchedule,
            (
                extract_grids,
                extract_shapes,
                extract_canvases,
                extract_changes,
            ),
        )
        .add_systems(
            Render,
            (prepare_engines, prepare_pipelines).in_set(RenderSystems::Prepare),
        )
        .add_systems(
            RenderGraph,
            run_engines
                .in_set(LightingSystems::Light)
                .before(camera_driver),
        )
        .add_systems(
            Core2d,
            composite
                .in_set(LightingSystems::Composite)
                .in_set(Core2dSystems::EarlyPostProcess)
                .after(Core2dSystems::MainPass)
                .before(Core2dSystems::PostProcess),
        );
}

/// A grid as the render world sees it, keyed by its main-world entity.
struct ExtractedGrid {
    size: UVec2,
    cell_size: f32,
    centre: Vec2,
    background: Background,
    /// The glow image and its world rectangle.
    glow: Option<(AssetId<Image>, Vec2, Vec2)>,
    settings: GridSettings,
    /// In the grid's frame, `+y` down, as is the sun.
    edge: EdgeRing,
    sun: Option<Sun>,
    bounce: Option<Bounce>,
    only_seen: bool,
    only_quadrant: Option<Quadrant>,
    /// Those whose shapes and canvases it draws.
    layers: RenderLayers,
}

impl ExtractedGrid {
    fn placement(&self) -> Placement {
        Placement::centred(self.centre, self.size, self.cell_size)
    }
}

#[derive(Resource, Default)]
struct ExtractedGrids(HashMap<Entity, ExtractedGrid>);

fn extract_grids(
    mut extracted: ResMut<ExtractedGrids>,
    grids: Extract<Query<(Entity, &LightGrid, &GlobalTransform, Option<&RenderLayers>)>>,
) {
    extracted.0.clear();
    for (entity, grid, transform, layers) in &grids {
        let lighting = &grid.lighting;
        extracted.0.insert(
            entity,
            ExtractedGrid {
                size: grid.size,
                cell_size: grid.cell_size,
                centre: transform.translation().truncate(),
                background: lighting.background,
                glow: lighting
                    .glow_image
                    .as_ref()
                    .map(|g| (g.image.id(), g.min, g.max)),
                settings: lighting.settings(grid.cell_size),
                edge: lighting.edge.mirrored(),
                sun: lighting.sun.map(|sun| sun.in_grid(grid.cell_size)),
                bounce: lighting.bounce,
                only_seen: lighting.only_seen,
                only_quadrant: lighting.only_quadrant,
                layers: layers.cloned().unwrap_or_default(),
            },
        );
    }
}

/// `transform` seen from above.
fn into_world(transform: &GlobalTransform) -> Affine2 {
    let affine = transform.affine();
    Affine2::from_cols(
        affine.matrix3.x_axis.truncate(),
        affine.matrix3.y_axis.truncate(),
        affine.translation.truncate(),
    )
}

/// Every visible shape, in world units.
#[derive(Resource, Default)]
struct ExtractedShapes {
    shapes: Vec<Shape>,
    /// Runs of them on the same layers, and where in `shapes` each ends.
    runs: Vec<(RenderLayers, usize)>,
}

impl ExtractedShapes {
    /// Those with any layer in common with `layers`, in order.
    fn on(&self, layers: &RenderLayers) -> impl Iterator<Item = &Shape> {
        let starts = std::iter::once(0).chain(self.runs.iter().map(|&(_, end)| end));
        let runs = starts.zip(&self.runs);
        runs.filter(|(_, (on, _))| on.intersects(layers))
            .flat_map(|(start, &(_, end))| &self.shapes[start..end])
    }
}

fn extract_shapes(
    mut extracted: ResMut<ExtractedShapes>,
    shapes: Extract<
        Query<
            (
                Option<&LightShape>,
                Option<&LightShapes>,
                &GlobalTransform,
                &InheritedVisibility,
                Option<&RenderLayers>,
            ),
            Or<(With<LightShape>, With<LightShapes>)>,
        >,
    >,
) {
    let ExtractedShapes {
        shapes: extracted,
        runs,
    } = &mut *extracted;
    extracted.clear();
    runs.clear();
    let usual = RenderLayers::default();
    for (one, several, transform, visible, layers) in &shapes {
        if visible.get() {
            let into_world = into_world(transform);
            let one = one.map(|shape| &shape.0);
            let several = several.map_or(&[][..], |shapes| &shapes.0);
            let all = one.into_iter().chain(several);
            extracted.extend(all.map(|s| s.transformed(into_world)));
            let layers = layers.unwrap_or(&usual);
            match runs.last_mut() {
                Some((on, end)) if on == layers => *end = extracted.len(),
                _ => runs.push((layers.clone(), extracted.len())),
            }
        }
    }
}

/// A visible canvas: its images and where it is (`Layer::over`).
struct ExtractedCanvas {
    emission: AssetId<Image>,
    absorption: AssetId<Image>,
    surface: Option<AssetId<Image>>,
    over: Affine2,
    layers: RenderLayers,
}

#[derive(Resource, Default)]
struct ExtractedCanvases(Vec<ExtractedCanvas>);

fn extract_canvases(
    mut extracted: ResMut<ExtractedCanvases>,
    canvases: Extract<
        Query<(
            &LightCanvas,
            Option<&LightCanvasAlbedo>,
            &GlobalTransform,
            &InheritedVisibility,
            Option<&RenderLayers>,
        )>,
    >,
) {
    extracted.0.clear();
    for (canvas, surface, transform, visible, on) in &canvases {
        if visible.get() {
            extracted.0.push(ExtractedCanvas {
                emission: canvas.emission.id(),
                absorption: canvas.absorption.id(),
                surface: surface.map(|s| s.0.id()),
                over: into_world(transform) * Affine2::from_scale(canvas.size),
                layers: on.cloned().unwrap_or_default(),
            });
        }
    }
}

/// When each image last changed, in frames, to tell whether canvases have.
#[derive(Resource, Default)]
struct ImageChanges {
    frame: u64,
    last: HashMap<AssetId<Image>, u64>,
}

fn extract_changes(
    mut changes: ResMut<ImageChanges>,
    mut events: Extract<MessageReader<AssetEvent<Image>>>,
) {
    changes.frame += 1;
    let frame = changes.frame;
    for event in events.read() {
        match *event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } => {
                changes.last.insert(id, frame);
            }
            AssetEvent::Removed { id } | AssetEvent::Unused { id } => {
                changes.last.remove(&id);
            }
            AssetEvent::LoadedWithDependencies { .. } => {}
        }
    }
}

/// All that a grid's light depends on, besides its size, settings and
/// edge: while it stays the same, so does the light, once settled.
#[derive(PartialEq)]
struct LitFrom {
    placement: Placement,
    background: Background,
    shapes: Vec<GridShape>,
    /// How those of them that shine one way spread.
    lobes: Lobes,
    /// Each canvas's images and when they last changed, and where it is.
    canvases: Vec<([Option<(AssetId<Image>, u64)>; 3], Affine2)>,
    sun: Option<Sun>,
    bounce: Option<Bounce>,
    only_quadrant: Option<Quadrant>,
}

/// Frames a grid is lit for after its last change: a changed image can
/// reach the GPU a frame or so after the news of it.
const SETTLES: u32 = 3;
/// The same with bounce light, which each frame adds a bounce to: walls that
/// reflect nine tenths are down to a thousandth of the light by then.
const BOUNCE_SETTLES: u32 = 64;
/// The same where walls out of view are lit in four turns.
const TURNS_SETTLE: u32 = 4 * BOUNCE_SETTLES;

/// Cells the light is read from past those a camera shows: the composite
/// takes a pixel's from up to two cells away, ambient occlusion
/// ([`occludes_from`]) aside.
const READ_PAST: i32 = 3;
/// Seen cells are rounded out to tiles of this many, so panning over a still
/// scene doesn't light it again every cell.
const SEEN_TILE: i32 = 16;

/// A grid's painter, its engine and the texture it lights.
struct GridGpu {
    painter: Painter,
    engine: HrcEngine,
    size: UVec2,
    settings: GridSettings,
    edge: EdgeRing,
    /// The lobes the engine has, with [`GridSettings::aimed`].
    lobes: Lobes,
    output: wgpu::TextureView,
    /// Whether `output` holds light yet.
    lit: bool,
    /// Where the grid was when `output` was lit, for bounce light.
    lit_at: Option<Placement>,
    /// What `output` was lit from, and for how many frames.
    lit_from: Option<(LitFrom, u32)>,
    /// The cells of `output` that are up to date.
    lit_cells: (IVec2, IVec2),
}

/// Each grid's GPU side, and spares from grids that are gone or changed
/// size or settings, newest last, for grids that come to need them: a new
/// engine compiles its shaders.
#[derive(Resource, Default)]
struct GridEngines {
    grids: HashMap<Entity, GridGpu>,
    spares: Vec<GridGpu>,
}

/// Spare engines kept.
const SPARES: usize = 4;

impl GridEngines {
    fn retire(&mut self, gpu: GridGpu) {
        self.spares.push(gpu);
        if self.spares.len() > SPARES {
            self.spares.remove(0);
        }
    }

    /// An engine for a grid of `size` with `settings`, in use or spare.
    fn alike(&self, size: UVec2, settings: GridSettings) -> Option<&HrcEngine> {
        self.grids
            .values()
            .chain(&self.spares)
            .find(|gpu| gpu.size == size && gpu.settings == settings)
            .map(|gpu| &gpu.engine)
    }

    /// Takes away the engine of `entity`'s grid, if it has one.
    fn drop_grid(&mut self, entity: Entity) {
        if let Some(gpu) = self.grids.remove(&entity) {
            self.retire(gpu);
        }
    }

    fn spare(&mut self, size: UVec2, settings: GridSettings) -> Option<GridGpu> {
        let index = self
            .spares
            .iter()
            .rposition(|gpu| gpu.size == size && gpu.settings == settings)?;
        Some(self.spares.remove(index))
    }
}

/// Builds engines for new grids (or ones whose size or settings changed),
/// drops those of grids that are gone, and passes on edge light and sun
/// changes.
fn prepare_engines(
    grids: Res<ExtractedGrids>,
    mut engines: ResMut<GridEngines>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    adapter: Res<RenderAdapter>,
) {
    let gone: Vec<Entity> = engines
        .grids
        .keys()
        .filter(|&&entity| !grids.0.contains_key(&entity))
        .copied()
        .collect();
    for entity in gone {
        engines.drop_grid(entity);
    }
    for (entity, grid) in &grids.0 {
        if !valid_side(grid.size.x) || !valid_side(grid.size.y) {
            warn_once!(
                "LightGrid sides must be powers of two (at least 4) or multiples of {SIDE_STEP}, not {}",
                grid.size
            );
            engines.drop_grid(*entity);
            continue;
        }
        let storage = Storage::best(&adapter);
        if !HrcEngine::fits(grid.size, grid.settings, storage, &device.limits()) {
            warn_once!(
                "a LightGrid of {} cells is more than this GPU can make, so what it lights shows unlit. Give it fewer, bigger cells",
                grid.size
            );
            engines.drop_grid(*entity);
            continue;
        }
        let stale = engines
            .grids
            .get(entity)
            .is_none_or(|gpu| gpu.size != grid.size || gpu.settings != grid.settings);
        if stale {
            engines.drop_grid(*entity);
        }
        if stale && let Some(mut gpu) = engines.spare(grid.size, grid.settings) {
            gpu.lit = false;
            gpu.lit_at = None;
            gpu.lit_from = None;
            engines.grids.insert(*entity, gpu);
        } else if stale {
            let device = device.wgpu_device();
            // Grids alike, as `LightFollow`'s pairs are, share what they
            // work in: they're lit one after the other.
            let engine = match engines.alike(grid.size, grid.settings) {
                Some(other) => other.sharing(),
                None => HrcEngine::new(device, grid.size, grid.settings, storage),
            };
            engine.set_edge(&queue, &grid.edge);
            let output =
                output_texture(device, grid.size, storage).create_view(&Default::default());
            engines.grids.insert(
                *entity,
                GridGpu {
                    painter: Painter::new(device, grid.size),
                    engine,
                    size: grid.size,
                    settings: grid.settings,
                    edge: grid.edge.clone(),
                    lobes: Lobes::default(),
                    output,
                    lit: false,
                    lit_at: None,
                    lit_from: None,
                    lit_cells: (IVec2::ZERO, IVec2::ZERO),
                },
            );
        }
        let gpu = engines.grids.get_mut(entity).expect("built above");
        if gpu.edge != grid.edge {
            gpu.engine.set_edge(&queue, &grid.edge);
            gpu.edge = grid.edge.clone();
            gpu.lit_from = None;
        }
        if gpu.engine.sun() != grid.sun {
            gpu.engine.set_sun(&queue, grid.sun);
        }
        if gpu.engine.bounce() != grid.bounce {
            gpu.engine.set_bounce(&queue, grid.bounce);
        }
        gpu.painter
            .set_surface(device.wgpu_device(), grid.bounce.is_some());
        gpu.painter
            .set_aimed(device.wgpu_device(), grid.settings.aimed);
    }
}

/// For bounce light: the offset from a cell of the grid at `now` to the
/// same place in the grid at `then`, or `None` if the cells differ in size.
fn moved(then: Placement, now: Placement) -> Option<IVec2> {
    if then.cell_size != now.cell_size {
        return None;
    }
    Some(then.to_grid(now.top_left).round().as_ivec2())
}

fn clip_from_world(view: &ExtractedView) -> Mat4 {
    view.clip_from_world
        .unwrap_or_else(|| view.clip_from_view * view.world_from_view.to_matrix().inverse())
}

/// How far past what `camera` shows it looks for walls that darken the floor
/// in view, in world units.
fn occludes_from(camera: &RadianceCascades2d) -> f32 {
    camera
        .shading
        .filter(|s| camera.view == LightView::Lit && s.occlusion > 0.0 && s.wall_height > 0.0)
        .map_or(0.0, |s| s.occlusion_radius.max(0.0))
}

/// The world rectangle `view` shows, its smallest corner and largest.
fn shown_by(view: &ExtractedView) -> (Vec2, Vec2) {
    let world_from_clip = clip_from_world(view).inverse();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
        world_from_clip
            .project_point3(Vec3::new(x, y, 0.5))
            .truncate()
    });
    let (min, max) = (corners[0], corners[0]);
    corners
        .into_iter()
        .fold((min, max), |(min, max), c| (min.min(c), max.max(c)))
}

/// The cells of a grid at `placement`, `size` cells, that showing the world
/// rectangles `shown` reads light from, rounded out to tiles: from the first
/// up to but not including the second.
fn seen_cells(shown: &[(Vec2, Vec2)], placement: Placement, size: IVec2) -> (IVec2, IVec2) {
    let mut seen = (IVec2::MAX, IVec2::MIN);
    for &(min, max) in shown {
        let (a, b) = (placement.to_grid(min), placement.to_grid(max));
        let first = a.min(b).floor().as_ivec2() - READ_PAST;
        let last = a.max(b).floor().as_ivec2() + READ_PAST;
        // A camera off the grid reads the cells at its edge.
        let on_grid = |cell: IVec2| cell.clamp(IVec2::ZERO, size - 1);
        seen.0 = seen.0.min(on_grid(first));
        seen.1 = seen.1.max(on_grid(last) + 1);
    }
    let tile = IVec2::splat(SEEN_TILE);
    (
        seen.0 / tile * tile,
        ((seen.1 + tile - 1) / tile * tile).min(size),
    )
}

/// Draws the inputs of every grid a camera shows and lights it, unless
/// nothing it depends on has changed.
#[allow(clippy::too_many_arguments)]
fn run_engines(
    mut ctx: RenderContext,
    cameras: Query<(&RadianceCascades2d, &ExtractedView), With<ExtractedCamera>>,
    grids: Res<ExtractedGrids>,
    shapes: Res<ExtractedShapes>,
    canvases: Res<ExtractedCanvases>,
    changes: Res<ImageChanges>,
    mut engines: ResMut<GridEngines>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    // What cameras show of each grid.
    let mut shown: HashMap<Entity, Vec<(Vec2, Vec2)>> = HashMap::default();
    for (camera, view) in &cameras {
        if camera.view == LightView::Unlit {
            continue;
        }
        let (min, max) = shown_by(view);
        let past = Vec2::splat(occludes_from(camera));
        let other = camera.crossfade.map(|(grid, _)| grid);
        for grid in [Some(camera.grid), other].into_iter().flatten() {
            shown
                .entry(grid)
                .or_default()
                .push((min - past, max + past));
        }
    }
    // GPU time, when anything is lit, as `render/hrc light/elapsed_gpu`.
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut span = None;
    for (entity, grid) in &grids.0 {
        let Some(shown) = shown.get(entity) else {
            continue;
        };
        let Some(gpu) = engines.grids.get_mut(entity) else {
            continue;
        };
        let placement = grid.placement();
        let size = grid.size.as_ivec2();
        let mut lobes = Lobes::default();
        let in_grid: Vec<_> = shapes
            .on(&grid.layers)
            .filter_map(|shape| shape.on_grid(&placement, grid.size, &mut lobes))
            .collect();
        let mut from = LitFrom {
            placement,
            background: grid.background,
            shapes: in_grid,
            lobes,
            canvases: Vec::new(),
            sun: grid.sun,
            bounce: grid.bounce,
            only_quadrant: grid.only_quadrant,
        };
        // Whether the GPU draws any of the canvases, so nobody says when they
        // change.
        let mut drawn = false;
        // Canvases whose images aren't on the GPU yet are left out.
        let gpu_layers: Vec<_> = canvases
            .0
            .iter()
            .filter(|canvas| canvas.layers.intersects(&grid.layers))
            .filter_map(|canvas| {
                let emission = images.get(canvas.emission)?;
                let absorption = images.get(canvas.absorption)?;
                let extent = emission.texture_descriptor.size;
                let surface = canvas
                    .surface
                    .and_then(|s| images.get(s))
                    .filter(|s| s.texture_descriptor.size == extent);
                let written =
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::STORAGE_BINDING;
                drawn |= [Some(emission), Some(absorption), surface]
                    .into_iter()
                    .flatten()
                    .any(|image| image.texture_descriptor.usage.intersects(written));
                let dated =
                    |id: AssetId<Image>| (id, changes.last.get(&id).copied().unwrap_or_default());
                from.canvases.push((
                    [
                        Some(dated(canvas.emission)),
                        Some(dated(canvas.absorption)),
                        surface.and(canvas.surface).map(dated),
                    ],
                    canvas.over,
                ));
                Some(GpuLayer {
                    emission: &emission.texture_view,
                    absorption: &absorption.texture_view,
                    surface: surface.map(|s| &*s.texture_view),
                    size: UVec2::new(extent.width, extent.height),
                    over: canvas.over,
                })
            })
            .collect();
        // The cells to light, if not all, and whether to light the rest in
        // turns: bounce light comes from there too. The engine keeps its
        // light by quadrant, and in place, to the cell, when the grid moves.
        let everything = (IVec2::ZERO, size);
        let turns = grid.bounce.is_some();
        let some = grid.only_seen
            && grid.only_quadrant.is_none()
            && (!turns || grid.settings.directional());
        let seen = some.then(|| seen_cells(shown, placement, size));
        let moved = gpu.lit_at.and_then(|then| moved(then, placement));
        let view = seen.filter(|_| !turns || moved.is_some());
        let rest = turns.then(|| moved.unwrap_or_default());
        let cells = seen.filter(|_| !turns).unwrap_or(everything);
        let up_to_date =
            cells.0.cmpge(gpu.lit_cells.0).all() && cells.1.cmple(gpu.lit_cells.1).all();
        let frames = match &gpu.lit_from {
            Some((last, frames)) if *last == from && !drawn && up_to_date => frames + 1,
            _ => 1,
        };
        let settles = match (turns, some) {
            (true, true) => TURNS_SETTLE,
            (true, false) => BOUNCE_SETTLES,
            (false, _) => SETTLES,
        };
        if frames > settles {
            continue;
        }
        if grid.settings.aimed && gpu.lobes != from.lobes {
            gpu.engine.set_lobes(&queue, from.lobes.as_slice());
            gpu.lobes.clone_from(&from.lobes);
        }
        gpu.engine.set_view(&queue, view, rest);
        gpu.lit_cells = cells;
        let encoder = ctx.command_encoder();
        if span.is_none() {
            span = Some(diagnostics.time_span(encoder, "hrc light"));
        }
        gpu.painter.paint(
            device.wgpu_device(),
            &queue,
            encoder,
            &placement,
            grid.background,
            &gpu_layers,
            &from.shapes,
        );
        let inputs = gpu.painter.inputs();
        match grid.only_quadrant {
            Some(q) => gpu.engine.encode_only(encoder, &inputs, &gpu.output, q),
            None => {
                let outputs = Outputs {
                    light: &gpu.output,
                    direction: None,
                    previous: moved,
                };
                gpu.engine.encode_to(encoder, &inputs, &outputs);
            }
        }
        gpu.lit = true;
        gpu.lit_at = Some(placement);
        gpu.lit_from = Some((from, frames));
    }
    if let Some(span) = span {
        span.end(ctx.command_encoder());
    }
}

/// Ambient occlusion's textures: how much is hidden, and the height it's
/// for.
const OCCLUSION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The format of the heights ambient occlusion and shadows are found from:
/// with walls and without.
const HEIGHTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The format of how high the highest thing in each tile stands: with walls
/// and without.
const TALLEST_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The format of what may be near each tile: `Nearby` in `composite.wesl`.
const NEARBY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The shadows' textures: how much of each quadrant's light gets past.
const SHADOWS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// What's found from the heights of things for one grid, before the
/// composite. `tallest` and `nearby` have a texel per tile ([`nearby_tile`]),
/// and the rest are at half the viewport's resolution. Each pair is what's
/// first found, then that softened.
struct FromHeights {
    heights: CachedTexture,
    tallest: CachedTexture,
    nearby: CachedTexture,
    occlusion: Option<[CachedTexture; 2]>,
    shadows: Option<[CachedTexture; 2]>,
}

/// The pipelines that fill [`FromHeights`].
struct FromHeightsPipelines {
    heights: wgpu::RenderPipeline,
    tallest: wgpu::RenderPipeline,
    nearby: wgpu::RenderPipeline,
    occlusion: [wgpu::RenderPipeline; 2],
    shadows: [wgpu::RenderPipeline; 2],
}

/// The composite pipelines per target format (HDR or not): one that
/// replaces the target, and one that adds to it, for the second grid of a
/// crossfade.
#[derive(Resource, Default)]
struct CompositePipelines {
    shader: Option<wgpu::ShaderModule>,
    by_format: HashMap<wgpu::TextureFormat, [wgpu::RenderPipeline; 2]>,
    /// The passes before it, for ambient occlusion and shadows.
    from_heights: Option<FromHeightsPipelines>,
    /// `texels` in `composite.wesl`.
    texels: Option<wgpu::Sampler>,
}

/// The composite shader's uniform, its map of light's directions (the only
/// one of integers), and its sampler. Every other binding is a texture of
/// floats.
const UNIFORM: u32 = 0;
const DIRECTIONS: u32 = 7;
const TEXELS: u32 = 19;

/// The textures that each of the composite shader's passes reads. The rest of
/// a pass's bindings are the same for all: the uniform and the sampler.
const FRAGMENT_READS: &[u32] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 18];
const HEIGHTS_READS: &[u32] = &[2, 8];
const TALLEST_READS: &[u32] = &[8, 14];
const NEARBY_READS: &[u32] = &[18];
const OCCLUDE_READS: &[u32] = &[2, 8, 14, 18];
const SOFTEN_READS: &[u32] = &[2, 8, 13, 18];
const CAST_SHADOWS_READS: &[u32] = &[2, 7, 8, 12, 14, 15, 17, 18];
const SOFTEN_SHADOWS_READS: &[u32] = &[8, 16, 18];

/// The layout of a pass that reads the textures at `reads`. None of them need
/// be filterable, which 32-bit floats often aren't ([`Storage::F32`]): a
/// layout made from the shader would ask for it, for `texels`' sake.
fn pass_layout(device: &wgpu::Device, reads: &[u32]) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let mut entries = vec![
        entry(
            UNIFORM,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
        ),
        entry(
            TEXELS,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
        ),
    ];
    entries.extend(reads.iter().map(|&binding| {
        let sample_type = if binding == DIRECTIONS {
            wgpu::TextureSampleType::Uint
        } else {
            wgpu::TextureSampleType::Float { filterable: false }
        };
        entry(
            binding,
            wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        )
    }));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hrc composite"),
        entries: &entries,
    })
}

/// A full-screen pass running the composite shader's `entry`, which reads the
/// textures at `reads`.
fn full_screen(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry: &str,
    reads: &[u32],
    target: wgpu::ColorTargetState,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hrc composite"),
        bind_group_layouts: &[Some(&pass_layout(device, reads))],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("hrc composite"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(target)],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn prepare_pipelines(
    mut pipelines: ResMut<CompositePipelines>,
    views: Query<&ViewTarget, With<RadianceCascades2d>>,
    device: Res<RenderDevice>,
) {
    let device = device.wgpu_device();
    for target in &views {
        let format = target.main_texture_format();
        if pipelines.by_format.contains_key(&format) {
            continue;
        }
        let shader = pipelines
            .shader
            .get_or_insert_with(|| shaders::module(device, "hrc composite", shaders::COMPOSITE))
            .clone();
        pipelines.from_heights.get_or_insert_with(|| {
            let pass = |entry, reads, format: wgpu::TextureFormat| {
                full_screen(device, &shader, entry, reads, format.into())
            };
            FromHeightsPipelines {
                heights: pass("heights", HEIGHTS_READS, HEIGHTS_FORMAT),
                tallest: pass("tallest", TALLEST_READS, TALLEST_FORMAT),
                nearby: pass("nearby", NEARBY_READS, NEARBY_FORMAT),
                occlusion: [
                    pass("occlude", OCCLUDE_READS, OCCLUSION_FORMAT),
                    pass("soften", SOFTEN_READS, OCCLUSION_FORMAT),
                ],
                shadows: [
                    pass("cast_shadows", CAST_SHADOWS_READS, SHADOWS_FORMAT),
                    pass("soften_shadows", SOFTEN_SHADOWS_READS, SHADOWS_FORMAT),
                ],
            }
        });
        pipelines
            .texels
            .get_or_insert_with(|| device.create_sampler(&wgpu::SamplerDescriptor::default()));
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = |blend: Option<wgpu::BlendState>| {
            let target = wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            };
            full_screen(device, &shader, "fragment", FRAGMENT_READS, target)
        };
        let pipelines_for_format = [
            pipeline(None),
            pipeline(Some(wgpu::BlendState {
                color: add,
                alpha: add,
            })),
        ];
        pipelines.by_format.insert(format, pipelines_for_format);
    }
}

/// Lights one camera's view with its grid, or crossfades between two.
#[allow(clippy::too_many_arguments)]
fn composite(
    view: ViewQuery<(
        &ViewTarget,
        &ExtractedView,
        &RadianceCascades2d,
        Option<&LightMaskImage>,
        Option<&LightSurfaceImages>,
    )>,
    grids: Res<ExtractedGrids>,
    engines: Res<GridEngines>,
    images: Res<RenderAssets<GpuImage>>,
    pipelines: Res<CompositePipelines>,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, extracted, settings, mask, surfaces) = view.into_inner();
    if settings.view == LightView::Unlit {
        return;
    }
    let (Some(from_heights_pipelines), Some(texels), Some(pipelines)) = (
        &pipelines.from_heights,
        &pipelines.texels,
        pipelines.by_format.get(&target.main_texture_format()),
    ) else {
        return;
    };
    let lit = |entity: Entity| {
        let grid = grids.0.get(&entity)?;
        let gpu = engines.grids.get(&entity).filter(|gpu| gpu.lit)?;
        Some((grid, gpu))
    };
    let Some(shown) = lit(settings.grid) else {
        return;
    };
    // Each grid's share: the crossfade's only if its grid is lit too.
    let mut passes = vec![(shown, 1.0)];
    if let Some((other, weight)) = settings.crossfade
        && let Some(other) = lit(other)
    {
        let weight = weight.clamp(0.0, 1.0);
        passes = vec![(shown, 1.0 - weight), (other, weight)];
    }
    // Without a mask (or before its image is on the GPU), every pixel is lit.
    let mask = mask.and_then(|LightMaskImage(image)| images.get(image));
    // Each surface map on the GPU, in `SurfaceMap` order; only with shading.
    let maps: [Option<&GpuImage>; 4] = std::array::from_fn(|i| {
        let image = surfaces?.0[i].as_ref()?;
        settings.shading.and_then(|_| images.get(image))
    });
    // Ambient occlusion's textures for each grid, whose walls differ, if
    // it shows and there's anything to cast it.
    let occludes = settings.view == LightView::Lit
        && settings.shading.is_some_and(|s| {
            s.occlusion > 0.0
                && s.occlusion_radius > 0.0
                && (maps[0].is_some() || s.wall_height > 0.0)
        });
    // Shadows need something to cast them, and to know where light is from.
    let casts = settings.view == LightView::Lit
        && maps[0].is_some()
        && settings
            .shading
            .is_some_and(|s| s.shadows > 0.0 && s.height > 0.0 && s.shadow_length > 0.0);
    let from_heights: Vec<Option<FromHeights>> = passes
        .iter()
        .map(|&((grid, gpu), _)| {
            let casts = casts && gpu.settings.directional();
            let mut texture = |across, format| {
                let size = extracted.viewport.zw();
                textures.get(&device, texture_across(size, across, format))
            };
            let tile = nearby_tile(extracted, settings, grid.sun.is_some());
            (occludes || casts).then(|| FromHeights {
                tallest: texture(tile, TALLEST_FORMAT),
                nearby: texture(tile, NEARBY_FORMAT),
                heights: texture(2, HEIGHTS_FORMAT),
                occlusion: occludes.then(|| [OCCLUSION_FORMAT; 2].map(|format| texture(2, format))),
                shadows: casts.then(|| [SHADOWS_FORMAT; 2].map(|format| texture(2, format))),
            })
        })
        .collect();
    let device = device.wgpu_device();
    let post = target.post_process_write();
    let (uniforms, groups): (Vec<_>, Vec<_>) = passes
        .iter()
        .zip(pipelines)
        .zip(&from_heights)
        .map(|((&((grid, gpu), weight), pipeline), from_heights)| {
            let inputs = gpu.painter.inputs();
            // The softened of each pair.
            let softened = |pair: fn(&FromHeights) -> &Option<[CachedTexture; 2]>| {
                let [_, softened] = pair(from_heights.as_ref()?).as_ref()?;
                Some(&softened.default_view)
            };
            let occlusion = softened(|f| &f.occlusion);
            let shadows = softened(|f| &f.shadows);
            let nearby = from_heights.as_ref().map(|f| &f.nearby.default_view);
            // Without a glow image (or before it's on the GPU), any texture
            // fills the binding and the shader ignores it.
            let glow = grid
                .glow
                .and_then(|(id, min, max)| Some((images.get(id)?, min, max)));
            let uniform = filled_buffer(
                device,
                &BufferInitDescriptor {
                    label: Some("hrc composite"),
                    contents: &composite_uniform(
                        grid,
                        extracted,
                        settings,
                        glow.map(|(_, min, max)| (min, max)),
                        mask.is_some(),
                        weight,
                        Surfaces {
                            shares: gpu.settings.directional(),
                            spreads: gpu.settings.spreads(),
                            maps: maps.map(|map| map.is_some()),
                            occluded: occlusion.is_some(),
                            shadowed: shadows.is_some(),
                        },
                    ),
                    usage: wgpu::BufferUsages::UNIFORM,
                },
            );
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hrc composite"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(post.source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&gpu.output),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(inputs.emission),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(inputs.absorption),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(
                            glow.map_or(inputs.emission, |(image, _, _)| &image.texture_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(
                            mask.map_or(inputs.emission, |image| &image.texture_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(gpu.engine.direction_view()),
                    },
                    map_entry(8, maps[0], inputs.emission),
                    map_entry(9, maps[1], inputs.emission),
                    map_entry(10, maps[2], inputs.emission),
                    map_entry(11, maps[3], inputs.emission),
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: wgpu::BindingResource::TextureView(gpu.engine.tilt_view()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 13,
                        resource: wgpu::BindingResource::TextureView(
                            occlusion.map_or(inputs.emission, |view| view),
                        ),
                    },
                    map_entry(15, None, sunlit_view(grid, gpu)),
                    wgpu::BindGroupEntry {
                        binding: 16,
                        resource: wgpu::BindingResource::TextureView(
                            shadows.map_or(inputs.emission, |view| view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 18,
                        resource: wgpu::BindingResource::TextureView(
                            nearby.map_or(inputs.emission, |view| view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: TEXELS,
                        resource: wgpu::BindingResource::Sampler(texels),
                    },
                ],
            });
            (uniform, group)
        })
        .unzip();
    // GPU time, ambient occlusion's and shadows' passes included, with Bevy's
    // `RenderDiagnosticsPlugin`, as `render/hrc composite/elapsed_gpu`.
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(ctx.command_encoder(), "hrc composite");
    for ((&((grid, gpu), _), uniform), from_heights) in
        passes.iter().zip(&uniforms).zip(&from_heights)
    {
        if let Some(from_heights) = from_heights {
            encode_from_heights(
                device,
                ctx.command_encoder(),
                from_heights_pipelines,
                texels,
                uniform,
                grid,
                gpu,
                maps[0],
                from_heights,
            );
        }
    }
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hrc composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: post.destination,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    // The first replaces the target, the second adds to it.
    for (pipeline, group) in pipelines.iter().zip(&groups) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
    drop(pass);
    span.end(ctx.command_encoder());
}

/// Pixels per world unit in `view`, from how far clip space's x moves per
/// unit.
fn pixels_per_unit(view: &ExtractedView) -> f32 {
    clip_from_world(view).x_axis.truncate().length() * view.viewport.as_vec4().z / 2.0
}

/// How many pixels across the tiles are that `nearby` in `composite.wesl`
/// looks round for what could shade each: a power of two, so that nothing
/// shades a pixel from more than [`TILES_AWAY`] tiles off.
fn nearby_tile(view: &ExtractedView, settings: &RadianceCascades2d, sunlit: bool) -> u32 {
    /// Fewer, larger tiles are quicker to look round but rule out less.
    const TILES_AWAY: f32 = 8.0;
    /// `1.0 + MOST_TURN` and `NEARBY_MARGIN` in the shader.
    const MOST_LENGTH: f32 = 1.6;
    const MARGIN: f32 = 8.0;
    let shading = settings.shading.unwrap_or_default();
    let mut length = shading.shadow_length * MOST_LENGTH;
    if sunlit {
        length = length.max(shading.sun_shadow_length);
    }
    let reach = (shading.height * length).max(shading.occlusion_radius);
    let reach = reach * pixels_per_unit(view) + MARGIN;
    let mut tile = 16;
    // Zoomed in far, one tile covers any viewport.
    while reach > TILES_AWAY * tile as f32 && tile < 1 << 14 {
        tile *= 2;
    }
    tile
}

/// A texture for ambient occlusion or shadows in a viewport of `size` pixels,
/// each of its texels `across` pixels wide.
fn texture_across(
    size: UVec2,
    across: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("hrc from heights"),
        size: wgpu::Extent3d {
            width: size.x.div_ceil(across).max(1),
            height: size.y.div_ceil(across).max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }
}

/// How much of the sun each of a grid's cells sees, or without a sun any
/// texture, which the shader ignores.
fn sunlit_view<'a>(grid: &ExtractedGrid, gpu: &'a GridGpu) -> &'a wgpu::TextureView {
    match grid.sun {
        Some(_) => gpu.engine.sunlit_view(),
        None => gpu.painter.inputs().emission,
    }
}

/// Ambient occlusion from a grid's walls and the normal map's heights, and
/// shadows from the heights alone, into `textures`.
#[allow(clippy::too_many_arguments)]
fn encode_from_heights(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipelines: &FromHeightsPipelines,
    texels: &wgpu::Sampler,
    uniform: &wgpu::Buffer,
    grid: &ExtractedGrid,
    gpu: &GridGpu,
    normals: Option<&GpuImage>,
    textures: &FromHeights,
) {
    let mut run = |pipeline: &wgpu::RenderPipeline,
                   from: &[(u32, &wgpu::TextureView)],
                   to: &CachedTexture| {
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: UNIFORM,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: TEXELS,
                resource: wgpu::BindingResource::Sampler(texels),
            },
        ];
        entries.extend(from.iter().map(|&(binding, view)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        }));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hrc from heights"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hrc from heights"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &to.default_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    };
    let light = (2, &gpu.output);
    let normals = (8, normals.map_or(&gpu.output, |image| &*image.texture_view));
    let heights = (14, &*textures.heights.default_view);
    run(&pipelines.heights, &[light, normals], &textures.heights);
    run(&pipelines.tallest, &[normals, heights], &textures.tallest);
    let tallest = (18, &*textures.tallest.default_view);
    run(&pipelines.nearby, &[tallest], &textures.nearby);
    let nearby = (18, &*textures.nearby.default_view);
    if let Some([gathered, softened]) = &textures.occlusion {
        let [occlude, soften] = &pipelines.occlusion;
        run(occlude, &[light, normals, heights, nearby], gathered);
        let gathered = (13, &*gathered.default_view);
        run(soften, &[light, normals, gathered, nearby], softened);
    }
    if let Some([cast, softened]) = &textures.shadows {
        let [cast_shadows, soften] = &pipelines.shadows;
        let from = [
            light,
            normals,
            heights,
            nearby,
            (7, gpu.engine.direction_view()),
            (12, gpu.engine.tilt_view()),
            (15, sunlit_view(grid, gpu)),
            // Ignored without it.
            (17, gpu.engine.spread_view().unwrap_or(&gpu.output)),
        ];
        run(cast_shadows, &from, cast);
        let cast = (16, &*cast.default_view);
        run(soften, &[normals, cast, nearby], softened);
    }
}

/// A surface map's binding, or `fallback` (which the shader ignores)
/// without one.
fn map_entry<'a>(
    binding: u32,
    map: Option<&'a GpuImage>,
    fallback: &'a wgpu::TextureView,
) -> wgpu::BindGroupEntry<'a> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(
            map.map_or(fallback, |image| &image.texture_view),
        ),
    }
}

/// What a composite can shade pixels with: whether the grid's direction
/// and tilt textures hold light's direction, whether the spread texture holds
/// how far it spreads, which surface maps are there, and whether ambient
/// occlusion and shadows are.
struct Surfaces {
    shares: bool,
    spreads: bool,
    maps: [bool; 4],
    occluded: bool,
    shadowed: bool,
}

/// The composite's constants, in `composite.wesl`'s layout (256 bytes).
/// `glow` is the glow image's world rectangle, if there is one, `masked`
/// whether a light mask says which pixels are lit, and `weight` this
/// grid's share of a crossfade.
fn composite_uniform(
    grid: &ExtractedGrid,
    view: &ExtractedView,
    settings: &RadianceCascades2d,
    glow: Option<(Vec2, Vec2)>,
    masked: bool,
    weight: f32,
    surfaces: Surfaces,
) -> Vec<u8> {
    let clip_from_world = clip_from_world(view);
    let Placement {
        top_left: Vec2 { x: left, y: top },
        ..
    } = grid.placement();
    let inv = 1.0 / grid.cell_size;
    // x = (world.x − left) / cell, y = (top − world.y) / cell.
    let grid_from_world = Mat4::from_cols(
        Vec4::new(inv, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -inv, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(-left * inv, top * inv, 0.0, 1.0),
    );
    let grid_from_clip = grid_from_world * clip_from_world.inverse();
    let viewport = view.viewport.as_vec4();

    let mut floats: Vec<f32> = Vec::with_capacity(32);
    floats.extend(grid_from_clip.to_cols_array());
    floats.extend(viewport.to_array());
    floats.extend(
        settings
            .outside
            .extend(f32::from(u8::from(settings.unlit_space)))
            .to_array(),
    );
    let mut bytes: Vec<u8> = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
    let view_mode: u32 = match settings.view {
        LightView::Lit => 0,
        LightView::Light => 1,
        LightView::Emission => 2,
        LightView::Absorption => 3,
        LightView::Unlit => 0,
    };
    let upscale: u32 = match settings.upscale {
        Upscale::Nearest => 0,
        Upscale::Bilinear => 1,
        Upscale::WallAware => 2,
    };
    for word in [
        grid.size.x,
        grid.size.y,
        view_mode,
        upscale,
        settings.exposure.to_bits(),
        settings.glow_strength.to_bits(),
        u32::from(glow.is_some()),
        weight.to_bits(),
    ] {
        bytes.extend(word.to_le_bytes());
    }
    // The glow image's top left in grid cells, and its size's reciprocal.
    let (min, max) = glow.unwrap_or((Vec2::ZERO, Vec2::ONE));
    let origin = grid.placement().to_grid(Vec2::new(min.x, max.y));
    let cells = (max - min) / grid.cell_size;
    for f in [origin.x, origin.y, 1.0 / cells.x, 1.0 / cells.y] {
        bytes.extend(f.to_le_bytes());
    }
    let shading = settings.shading.unwrap_or_default();
    let mut flags = 0;
    if settings.shading.is_some() {
        flags |= 1;
        if surfaces.shares {
            flags |= 2;
        }
        for (i, &map) in surfaces.maps.iter().enumerate() {
            if map {
                flags |= 4 << i;
            }
        }
        if surfaces.occluded {
            flags |= 64;
        }
        if grid.bounce.is_some() {
            flags |= 128;
        }
        if surfaces.shadowed {
            flags |= 256;
            if grid.sun.is_some() {
                flags |= 512;
            }
            if surfaces.spreads {
                flags |= 1024;
            }
        }
    }
    for word in [
        u32::from(masked),
        flags,
        shading.brushing.to_bits(),
        shading.lean.to_bits(),
    ] {
        bytes.extend(word.to_le_bytes());
    }
    let pixels = pixels_per_unit(view);
    let cells_per_pixel = 1.0 / (pixels * grid.cell_size);
    for f in [
        shading.light_height,
        shading.specular,
        shading.height * pixels,
        shading.wall_height * pixels,
        shading.occlusion,
        shading.occlusion_radius * pixels,
        cells_per_pixel,
        shading.wet_darkening,
    ]
    .into_iter()
    .chain(shading.dirt.extend(shading.dirt_cover).to_array())
    .chain([
        shading.shadows.min(1.0),
        shading.shadow_length,
        shading.sun_shadow_length,
        shading.shadow_softness,
    ])
    .chain(
        grid.sun
            .map_or(Vec3::ZERO, |s| s.light)
            .extend(0.0)
            .to_array(),
    )
    .chain([
        grid.sun.map_or(0.0, |s| s.angle.cos()),
        grid.sun.map_or(0.0, |s| s.angle.sin()),
        nearby_tile(view, settings, grid.sun.is_some()) as f32,
        0.0,
    ]) {
        bytes.extend(f.to_le_bytes());
    }
    debug_assert_eq!(bytes.len(), 256);
    bytes
}
