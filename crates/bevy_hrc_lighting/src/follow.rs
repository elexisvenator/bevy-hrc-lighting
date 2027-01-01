//! Grids that follow a camera: [`LightFollow`].

use bevy::camera::CameraUpdateSystems;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::{GridLighting, LightGrid, LightingSystems, RadianceCascades2d};
use hrc_lighting::scene::side_at_least;

pub(super) fn build(app: &mut App) {
    app.add_observer(stop_following)
        .add_observer(remove_grids)
        .add_systems(
            PostUpdate,
            follow_cameras
                .in_set(LightingSystems::Follow)
                .after(CameraUpdateSystems)
                .before(TransformSystems::Propagate),
        );
}

/// Lights a camera with grids that follow it, sized for its viewport, with
/// a cell size from its zoom.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{GridLighting, LightFollow};
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// commands.spawn((
///     Camera2d,
///     LightFollow {
///         // Finer light than the usual four.
///         pixels_per_cell: 2.0,
///         ..LightFollow::new(GridLighting {
///             // Lamps light this far, so ones off screen count too.
///             range: Some(400.0),
///             ..default()
///         })
///     },
/// ));
/// ```
///
/// # How the grids are placed
///
/// - The cell size is the power of two of world units nearest to
///   [`pixels_per_cell`](Self::pixels_per_cell) screen pixels, within
///   [`cell_sizes`](Self::cell_sizes), or bigger if there'd be more than
///   [`most_cells`](Self::most_cells). It changes only once the zoom is a
///   little past halfway to the next, so zooming back and forth across the
///   line doesn't flip it.
/// - Each grid is centred on the camera to the nearest
///   [`step`](Self::step) cells, so it moves through the world in whole
///   steps and the light in the world stays put while the camera pans
///   between them: the cascade's probes keep their places for every level
///   whose spacing divides the step.
/// - Its size covers the viewport at the smallest zoom of its cell size,
///   plus a step and, on every side, the light [`range`](GridLighting::range) in
///   cells rounded up to a power of two
///   ([`GridSettings::sure_reach`](hrc_lighting::reference::hrc::GridSettings::sure_reach);
///   or [`margin`](Self::margin) cells without a range). Every cell's light
///   reaches at least that far, so no lamp whose light reaches the screen
///   from every cell is left out. Light carries on fainter, up to three
///   times that ([`GridSettings::reach`](hrc_lighting::reference::hrc::GridSettings::reach)),
///   so a lamp in between can still pop in faintly at the screen's edge as
///   it enters the grid; a margin of the reach would stop that, at about
///   three times the cells. It changes only with the
///   viewport and the cell size ([`size_for`](Self::size_for)). A new size
///   builds a new engine, which compiles shaders: seconds the first time on
///   a machine, then tens of milliseconds while the driver's cache lasts.
/// - When the cell size changes, the camera crossfades over
///   [`fade`](Self::fade) seconds from the old grid to a second one at the
///   new size. Two grids are kept, so this builds nothing unless a light
///   range in world units makes the levels and sizes differ; only the grids a camera
///   shows are lit, so the idle one costs memory alone.
///
/// # What it needs of the camera
///
/// The camera needs an orthographic [`Projection`], zoomed by its scale
/// or by the camera's `Transform` scale. It can have a parent, and goes by
/// where that puts it, how it scales it and, with [`turns`](Self::turns), how
/// it turns it. Its [`RadianceCascades2d`] keeps its view settings; the grids are set for
/// it. They're in [`LightFollowGrids`], and go with this component. They have the
/// camera's [`RenderLayers`], so they draw the shapes and canvases that it would.
#[derive(Component, Clone, Debug, Reflect)]
#[require(RadianceCascades2d)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LightFollow {
    /// What the grids are lit with, and how.
    pub lighting: GridLighting,
    /// Screen pixels a cell should cover, between this over √2 and this
    /// times √2.
    pub pixels_per_cell: f32,
    /// The smallest and largest cell size, in world units, either way round:
    /// powers of two.
    pub cell_sizes: (f32, f32),
    /// The most cells to give a grid for the sake of its
    /// [`range`](GridLighting::range). Zooming in makes cells smaller, so it takes
    /// more of them to reach as far past the screen, four times as many each time
    /// they halve. Past this many they stay bigger instead, so light gets blockier
    /// up close but reaches as far. A grid can always have twice what it would
    /// without the range, though, however fine its cells are. By default it's as
    /// many as a grid 2048 cells a side has, which take about half a gigabyte of
    /// the GPU's memory, or more with everything on.
    pub most_cells: u32,
    /// Cells of grid past each side of the viewport, to bring in light from
    /// lamps just off screen. Only without a [`range`](GridLighting::range): with one, the
    /// range in cells rounded up to a power of two is the margin.
    pub margin: u32,
    /// Cells a grid moves by: a power of two. A bigger step changes the
    /// light less when it moves, but less often (see the `bench --snap`
    /// example), and needs a bigger grid.
    pub step: u32,
    /// Whether the camera turns, by itself or with its parent. The grids are then
    /// square, as wide as the viewport is from corner to corner, so they cover
    /// it at any angle: over twice the cells for a wide screen. Off by default:
    /// the corners of a view turned far then reach past its grids, and show the
    /// light at their edge. A little camera shake needs no more.
    pub turns: bool,
    /// Seconds a change of cell size takes to crossfade, even while the game is
    /// paused ([`Time<Real>`]).
    pub fade: f32,
}

/// The two grids that light a [`LightFollow`] camera. The plugin adds it,
/// once it knows the camera's viewport, and despawns the grids when it goes. A
/// clone of the camera gets grids of its own.
#[derive(Component, Debug, Reflect)]
#[component(clone_behavior = Ignore)]
#[reflect(Component, Debug)]
pub struct LightFollowGrids {
    #[entities]
    grids: [Entity; 2],
    /// Each grid's cell size.
    cells: [f32; 2],
    /// Which of `grids` the camera shows.
    current: usize,
    /// Seconds of crossfade left.
    fading: f32,
}

impl LightFollowGrids {
    /// The grid that the camera shows.
    pub fn shown(&self) -> Entity {
        self.grids[self.current]
    }

    /// The grid that it fades from, or to next.
    pub fn other(&self) -> Entity {
        self.grids[1 - self.current]
    }
}

impl Default for LightFollow {
    /// Four screen pixels a cell, cells from 1/16 to 64 world units, up to 2048
    /// by 2048 of them, a margin of 32 cells, moving in steps of 16 and
    /// crossfading over a quarter of a second, for a camera that stays upright.
    fn default() -> Self {
        Self {
            lighting: GridLighting::default(),
            pixels_per_cell: 4.0,
            cell_sizes: (1.0 / 16.0, 64.0),
            most_cells: 2048 * 2048,
            margin: 32,
            step: 16,
            turns: false,
            fade: 0.25,
        }
    }
}

impl LightFollow {
    /// The [default](Self::default), lit with `lighting`.
    pub fn new(lighting: GridLighting) -> Self {
        Self {
            lighting,
            ..default()
        }
    }

    /// The cell size for a camera that shows `world_per_pixel` world units a
    /// screen pixel: the power of two nearest to
    /// [`pixels_per_cell`](Self::pixels_per_cell) pixels, within
    /// [`cell_sizes`](Self::cell_sizes). With a `current` size, that's kept until
    /// the zoom is a little past halfway to the next. The grids' cells are bigger
    /// where these would take more than [`most_cells`](Self::most_cells).
    pub fn cell_size_for(&self, world_per_pixel: f32, current: Option<f32>) -> f32 {
        follow_cell_size(
            world_per_pixel,
            self.pixels_per_cell,
            self.cell_sizes,
            current,
        )
    }

    /// `cell_size`, or bigger if its range would take a grid for a `viewport` past
    /// [`most_cells`](Self::most_cells). Bigger cells make only the part for the
    /// range smaller, so what the viewport takes by itself is always allowed.
    fn affordable(&self, viewport: UVec2, mut cell_size: f32) -> f32 {
        let cells = |size: UVec2| size.as_u64vec2().element_product();
        let without_range = cells(self.size_with(viewport, self.margin));
        let most = u64::from(self.most_cells).max(2 * without_range);
        let largest = self.cell_sizes.0.max(self.cell_sizes.1);
        while cell_size < largest && cells(self.size_for(viewport, cell_size)) > most {
            cell_size *= 2.0;
        }
        cell_size
    }

    /// Cells across and down for a grid of `cell_size` following a camera with a
    /// `viewport` of physical pixels: enough to cover it at the smallest zoom of
    /// that cell size, and past it each side the light range, rounded up to a
    /// power of two of cells, or the [`margin`](Self::margin) without one. It
    /// covers the viewport's diagonal each way if it [`turns`](Self::turns).
    pub fn size_for(&self, viewport: UVec2, cell_size: f32) -> UVec2 {
        let settings = self.lighting.settings(cell_size);
        self.size_with(viewport, settings.sure_reach().unwrap_or(self.margin))
    }

    /// [`size_for`](Self::size_for) with a `margin` of that many cells.
    fn size_with(&self, viewport: UVec2, margin: u32) -> UVec2 {
        let viewport = if self.turns {
            UVec2::splat(viewport.as_vec2().length().ceil() as u32)
        } else {
            viewport
        };
        follow_size(viewport, self.pixels_per_cell, margin, self.step)
    }
}

/// How far past halfway between two cell sizes, in octaves, the zoom must
/// go to change them.
const HYSTERESIS: f32 = 0.1;

/// The cell size for `world_per_pixel` world units a screen pixel: the
/// power of two nearest `pixels_per_cell` pixels, unless `current` is
/// still within `HYSTERESIS` past halfway to it.
fn follow_cell_size(
    world_per_pixel: f32,
    pixels_per_cell: f32,
    (smallest, largest): (f32, f32),
    current: Option<f32>,
) -> f32 {
    let ideal = (world_per_pixel * pixels_per_cell).log2();
    let snapped = ideal.round();
    let level = match current {
        Some(current) if (current.log2() - ideal).abs() <= 0.5 + HYSTERESIS => current.log2(),
        _ => snapped,
    };
    // Whichever way round they were given.
    level
        .exp2()
        .clamp(smallest.min(largest), smallest.max(largest))
}

/// Cells across and down for a grid that covers `viewport` pixels at the
/// smallest zoom of a cell size, plus `margin` cells each side and a
/// `step`, each side a [`valid_side`](hrc_lighting::scene::valid_side).
fn follow_size(viewport: UVec2, pixels_per_cell: f32, margin: u32, step: u32) -> UVec2 {
    let fewest_pixels = pixels_per_cell * (-0.5 - HYSTERESIS).exp2();
    let cells = (viewport.as_vec2() / fewest_pixels).ceil().as_uvec2();
    (cells + 2 * margin + step).map(side_at_least)
}

/// Where a grid of `cell_size` cells moving in steps of `step` cells is
/// centred for a camera at `camera`: the nearest multiple of the step.
fn follow_centre(camera: Vec2, cell_size: f32, step: u32) -> Vec2 {
    let stride = cell_size * step as f32;
    (camera / stride).round() * stride
}

/// Takes the grids off a camera that no longer follows with them.
fn stop_following(removed: On<Remove<LightFollow>>, mut commands: Commands) {
    commands
        .entity(removed.entity)
        .try_remove::<LightFollowGrids>();
}

/// Despawns the grids of a camera that's done with them.
fn remove_grids(
    removed: On<Remove<LightFollowGrids>>,
    mut commands: Commands,
    mut cameras: Query<(&LightFollowGrids, Option<&mut RadianceCascades2d>)>,
) {
    let Ok((LightFollowGrids { grids, .. }, lit)) = cameras.get_mut(removed.entity) else {
        return;
    };
    for &grid in grids {
        commands.entity(grid).try_despawn();
    }
    // Unless it has been given another to show.
    if let Some(mut lit) = lit
        && grids.contains(&lit.grid)
    {
        lit.grid = Entity::PLACEHOLDER;
        lit.crossfade = None;
    }
}

fn follow_cameras(
    mut commands: Commands,
    // A paused game's camera can still zoom.
    time: Res<Time<Real>>,
    mut cameras: Query<(
        Entity,
        &LightFollow,
        Option<&mut LightFollowGrids>,
        &mut RadianceCascades2d,
        &Camera,
        &Projection,
        &GlobalTransform,
        Option<&RenderLayers>,
    )>,
    // Cameras' own transforms and their parents', then the grids', which
    // can't be borrowed at once.
    mut transforms: ParamSet<(
        TransformHelper,
        Query<(&mut LightGrid, &mut Transform, &mut RenderLayers), Without<LightFollow>>,
    )>,
) {
    for (entity, follow, state, mut lit, camera, projection, last, layers) in &mut cameras {
        let (Projection::Orthographic(ortho), Some(viewport)) =
            (projection, camera.physical_viewport_size())
        else {
            continue;
        };
        if viewport.x == 0 || ortho.area.width() <= 0.0 {
            continue;
        }
        // Where it is this frame, which its `GlobalTransform` doesn't say yet.
        // Under a parent with no transform, that never changes.
        let transform = transforms.p0().compute_global_transform(entity);
        let transform = transform.unwrap_or(*last).affine();
        // Zoomed by the projection's scale or the transform's (as Bevy's
        // `PanCamera` does), or its parent's.
        let scale = transform.matrix3.x_axis.length();
        let world_per_pixel = ortho.area.width() * scale / viewport.x as f32;
        // The middle of the view, wherever the projection has its origin.
        let at = transform.transform_point3(ortho.area.center().extend(0.0));
        let at = at.truncate();
        let grid_for = |cell_size: f32| LightGrid {
            size: follow.size_for(viewport, cell_size),
            cell_size,
            lighting: follow.lighting.clone(),
        };
        let place = |cell_size: f32| {
            Transform::from_translation(follow_centre(at, cell_size, follow.step).extend(0.0))
        };

        let layers = layers.cloned().unwrap_or_default();

        let Some(mut state) = state else {
            let cell_size = follow.cell_size_for(world_per_pixel, None);
            let cell_size = follow.affordable(viewport, cell_size);
            // Both alike, so their engines are built together.
            let grids = [(); 2].map(|_| {
                commands
                    .spawn((grid_for(cell_size), place(cell_size), layers.clone()))
                    .id()
            });
            lit.grid = grids[0];
            lit.crossfade = None;
            commands.entity(entity).try_insert(LightFollowGrids {
                grids,
                cells: [cell_size; 2],
                current: 0,
                fading: 0.0,
            });
            continue;
        };
        state.fading = (state.fading - time.delta_secs()).max(0.0);
        let shown_cell = state.cells[state.current];
        let wanted = follow.cell_size_for(world_per_pixel, Some(shown_cell));
        let wanted = follow.affordable(viewport, wanted);
        // A change waits for the last crossfade to finish.
        if wanted != shown_cell && state.fading == 0.0 {
            let next = 1 - state.current;
            state.current = next;
            state.cells[next] = wanted;
            state.fading = follow.fade;
        }
        let mut lost = false;
        let mut grids = transforms.p1();
        for (grid, cell_size) in state.grids.into_iter().zip(state.cells) {
            match grids.get_mut(grid) {
                Ok((mut grid, mut grid_transform, mut grid_layers)) => {
                    *grid = grid_for(cell_size);
                    *grid_transform = place(cell_size);
                    grid_layers.set_if_neq(layers.clone());
                }
                Err(_) => lost = true,
            }
        }
        if lost {
            // A grid was despawned: start again.
            commands.entity(entity).try_remove::<LightFollowGrids>();
            continue;
        }
        lit.grid = state.shown();
        lit.crossfade = (state.fading > 0.0).then_some((state.other(), state.fading / follow.fade));
    }
}

#[cfg(test)]
mod tests {
    use super::super::surfaces::tests::{app, camera, resize};
    use super::*;

    fn follow() -> LightFollow {
        LightFollow::default()
    }

    /// Every grid there is.
    fn grids(app: &mut App) -> Vec<Entity> {
        let mut grids = app.world_mut().query_filtered::<Entity, With<LightGrid>>();
        grids.iter(app.world()).collect()
    }

    /// The grid `camera` shows.
    fn shown(app: &App, camera: Entity) -> Entity {
        app.world().get::<RadianceCascades2d>(camera).unwrap().grid
    }

    #[test]
    fn grids_come_and_go_with_their_camera() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        let first = grids(&mut app);
        assert_eq!(first.len(), 2);
        assert!(first.contains(&shown(&app, camera)));

        // New settings keep the grids, and reach them.
        let mut changed = follow();
        changed.lighting.only_seen = false;
        app.world_mut().entity_mut(camera).insert(changed);
        app.update();
        assert_eq!(grids(&mut app), first);
        for &grid in &first {
            assert!(
                !app.world()
                    .get::<LightGrid>(grid)
                    .unwrap()
                    .lighting
                    .only_seen
            );
        }

        // One despawned from outside brings two new ones.
        app.world_mut().despawn(first[1]);
        app.update();
        app.update();
        let second = grids(&mut app);
        assert_eq!(second.len(), 2);
        assert!(second.contains(&shown(&app, camera)));
        assert!(!second.contains(&first[0]));

        app.world_mut().entity_mut(camera).remove::<LightFollow>();
        app.update();
        assert_eq!(grids(&mut app), []);
        assert_eq!(shown(&app, camera), Entity::PLACEHOLDER);

        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        assert_eq!(grids(&mut app).len(), 2);
        app.world_mut().despawn(camera);
        app.update();
        assert_eq!(grids(&mut app), []);
    }

    /// Its grids draw what's on the camera's layers, and change with them.
    #[test]
    fn grids_have_their_cameras_layers() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        let both = |app: &mut App, wanted: RenderLayers| {
            for grid in grids(app) {
                assert_eq!(app.world().get::<RenderLayers>(grid), Some(&wanted));
            }
        };
        both(&mut app, RenderLayers::layer(0));
        let minimap = RenderLayers::from_layers(&[2, 70]);
        app.world_mut().entity_mut(camera).insert(minimap.clone());
        app.update();
        both(&mut app, minimap);
        app.world_mut().entity_mut(camera).remove::<RenderLayers>();
        app.update();
        both(&mut app, RenderLayers::layer(0));
    }

    /// Done following, a camera keeps a grid of its own that it's been given.
    #[test]
    fn a_camera_can_swap_following_for_a_grid() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        let own = LightGrid::new(UVec2::splat(4), 1.0);
        let own = app.world_mut().spawn(own).id();
        let mut commands = app.world_mut().commands();
        commands
            .entity(camera)
            .insert(RadianceCascades2d::new(own))
            .remove::<LightFollow>();
        app.update();
        assert_eq!(grids(&mut app), [own]);
        assert_eq!(shown(&app, camera), own);
        resize(&mut app, camera, UVec2::splat(80));
        assert_eq!(shown(&app, camera), own);
    }

    /// Where the grid `camera` shows is, and its cell size.
    fn placed(app: &App, camera: Entity) -> (Vec2, f32) {
        let grid = app.world().entity(shown(app, camera));
        let at = grid.get::<Transform>().unwrap().translation.truncate();
        (at, grid.get::<LightGrid>().unwrap().cell_size)
    }

    /// Grids go by where a camera is in the world, on the frame that its parent
    /// moves, turns or grows.
    #[test]
    fn grids_follow_a_camera_with_a_parent() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert((
            LightFollow {
                fade: 0.0,
                ..follow()
            },
            Transform::from_xyz(100.0, 0.0, 0.0),
        ));
        let ship = app.world_mut().spawn(Transform::default()).id();
        app.world_mut().entity_mut(ship).add_child(camera);
        // One screen pixel a unit, so cells of 4 that move by 64.
        let turned = Transform::from_xyz(1000.0, 0.0, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        for (ship_at, expected) in [
            (Transform::default(), (Vec2::new(128.0, 0.0), 4.0)),
            (
                Transform::from_xyz(1000.0, -300.0, 0.0),
                (Vec2::new(1088.0, -320.0), 4.0),
            ),
            (turned, (Vec2::new(1024.0, 128.0), 4.0)),
            // Twice as far along, and showing twice as much.
            (
                turned.with_scale(Vec3::splat(2.0)),
                (Vec2::new(1024.0, 256.0), 8.0),
            ),
        ] {
            *app.world_mut().get_mut::<Transform>(ship).unwrap() = ship_at;
            app.update();
            assert_eq!(placed(&app, camera), expected, "{ship_at:?}");
        }
    }

    /// Grids go round the middle of what's shown, wherever in the view the
    /// projection has its origin.
    #[test]
    fn grids_follow_a_view_with_its_origin_in_a_corner() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(400));
        app.world_mut().entity_mut(camera).insert(follow());
        if let Projection::Orthographic(ortho) =
            &mut *app.world_mut().get_mut::<Projection>(camera).unwrap()
        {
            ortho.area = Rect::new(0.0, 0.0, 400.0, 400.0);
        }
        app.update();
        app.update();
        assert_eq!(placed(&app, camera), (Vec2::splat(192.0), 4.0));
    }

    /// A camera moved late in the frame has its grids move along, if that's
    /// before they're placed.
    #[test]
    fn systems_can_run_before_grids_are_placed() {
        let mut app = app(build);
        app.add_systems(
            PostUpdate,
            (|mut cameras: Query<&mut Transform, With<LightFollow>>| {
                for mut transform in &mut cameras {
                    transform.translation.x += 64.0;
                }
            })
            .before(LightingSystems::Follow),
        );
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(follow());
        for frame in 1..5 {
            app.update();
            let x = 64.0 * frame as f32;
            // The first frame spawns them.
            assert_eq!(placed(&app, camera).0, Vec2::new(x, 0.0));
        }
    }

    /// However far a camera zooms in, a range never brings grids more cells than
    /// they may have, and they still reach past the screen. Without a range,
    /// bigger cells wouldn't make them fewer.
    #[test]
    fn zooming_in_with_a_range_keeps_grids_affordable() {
        let mut follow = follow();
        follow.lighting.range = Some(400.0);
        let viewport = UVec2::new(1920, 1080);
        let (mut coarser, mut shown) = (false, None);
        for zoom in 0..=64 {
            let world_per_pixel = (-zoom as f32 / 8.0).exp2();
            let wanted = follow.cell_size_for(world_per_pixel, shown);
            let cell = follow.affordable(viewport, wanted);
            coarser |= cell > wanted;
            let size = follow.size_for(viewport, cell);
            assert!(size.element_product() <= follow.most_cells, "{size}");
            let past = (size.as_vec2() * cell - viewport.as_vec2() * world_per_pixel) / 2.0;
            assert!(past.min_element() >= 400.0, "{past} past, at 2^{zoom}/8");
            assert_eq!(follow.cell_size_for(world_per_pixel, Some(cell)), wanted);
            shown = Some(cell);
        }
        assert!(coarser);
        follow.lighting.range = None;
        follow.most_cells = 1;
        assert_eq!(follow.affordable(viewport, 1.0), 1.0);
    }

    /// Where the screen by itself takes more cells than that, bigger ones wouldn't
    /// make them fewer, so a range makes them little bigger.
    #[test]
    fn a_range_leaves_fine_cells_fine() {
        for (viewport, pixels_per_cell) in [
            (UVec2::new(1920, 1080), 1.0),
            (UVec2::new(2560, 1440), 1.0),
            (UVec2::new(3840, 2160), 1.0),
            (UVec2::new(3840, 2160), 2.0),
        ] {
            for turns in [false, true] {
                let mut follow = LightFollow {
                    pixels_per_cell,
                    turns,
                    ..follow()
                };
                let cell = follow.cell_size_for(1.0, None);
                let without = follow.size_for(viewport, cell).element_product();
                assert!(without > follow.most_cells);
                assert_eq!(follow.affordable(viewport, cell), cell);
                for (range, most) in [(20.0, 1.0), (100.0, 1.0), (400.0, 2.0)] {
                    follow.lighting.range = Some(range);
                    let affordable = follow.affordable(viewport, cell);
                    assert!(
                        affordable <= cell * most,
                        "{viewport} at {pixels_per_cell} with {range}: {affordable}"
                    );
                    let size = follow.size_for(viewport, affordable);
                    assert!(size.element_product() <= 2 * without, "{size}");
                }
            }
        }
    }

    /// A camera that zooms while the game is paused fades to its new cells, and on
    /// to the next, so its grids go on covering the view.
    #[test]
    fn grids_keep_up_while_the_game_is_paused() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = app(build);
        let step = Duration::from_millis(100);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(step));
        let camera = camera(&mut app, UVec2::splat(400));
        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        for (width, cell) in [(800.0, 8.0), (1600.0, 16.0), (3200.0, 32.0)] {
            let mut projection = app.world_mut().get_mut::<Projection>(camera).unwrap();
            let Projection::Orthographic(ortho) = &mut *projection else {
                panic!("not orthographic");
            };
            ortho.area = Rect::from_center_size(Vec2::ZERO, Vec2::splat(width));
            app.update();
            let lit = app.world().get::<RadianceCascades2d>(camera).unwrap();
            assert!(lit.crossfade.is_some());
            for _ in 0..4 {
                app.update();
            }
            let lit = app.world().get::<RadianceCascades2d>(camera).unwrap();
            assert_eq!(lit.crossfade, None);
            let grid = app.world().get::<LightGrid>(lit.grid).unwrap();
            assert_eq!(grid.cell_size, cell);
            assert!(grid.extent().min_element() >= width);
        }
        assert_eq!(app.world().resource::<Time>().elapsed_secs(), 0.1);
    }

    /// The camera's grids are those.
    #[test]
    fn grids_have_no_more_cells_than_they_may() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(400));
        let mut follow = follow();
        follow.lighting.range = Some(1000.0);
        follow.most_cells = 512 * 512;
        app.world_mut().entity_mut(camera).insert(follow);
        app.update();
        app.update();
        assert_eq!(placed(&app, camera).1, 8.0);
        for grid in grids(&mut app) {
            let size = app.world().get::<LightGrid>(grid).unwrap().size;
            assert!(size.element_product() <= 512 * 512, "{size}");
        }
    }

    #[test]
    fn cell_sizes_can_be_either_way_round() {
        let backwards = LightFollow {
            cell_sizes: (64.0, 1.0),
            ..follow()
        };
        for (zoom, cell) in [(0.01, 1.0), (1.0, 4.0), (1000.0, 64.0)] {
            assert_eq!(backwards.cell_size_for(zoom, None), cell);
        }
    }

    /// A clone of a camera has its own grids, and takes only those with it.
    #[test]
    fn clones_have_grids_of_their_own() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(follow());
        app.update();
        let first = grids(&mut app);
        let clone = app.world_mut().entity_mut(camera).clone_and_spawn();
        app.update();
        assert_eq!(grids(&mut app).len(), 4);
        assert!(first.contains(&shown(&app, camera)));
        assert!(!first.contains(&shown(&app, clone)));
        app.world_mut().despawn(clone);
        app.update();
        assert_eq!(grids(&mut app), first);
        assert!(first.contains(&shown(&app, camera)));
    }

    /// A camera that turns has grids that cover its view at any angle, at the
    /// zoom that shows the most cells and wherever it is between two steps.
    #[test]
    fn grids_cover_a_turning_view() {
        let turning = LightFollow {
            turns: true,
            ..default()
        };
        for viewport in [UVec2::new(1920, 1080), UVec2::new(700, 1600)] {
            let covers = |follow: &LightFollow, angle: f32| {
                let cells = viewport.as_vec2() / (follow.pixels_per_cell * (-0.6f32).exp2());
                let (sin, cos) = angle.sin_cos();
                let (sin, cos) = (sin.abs(), cos.abs());
                let shown = Vec2::new(cells.x * cos + cells.y * sin, cells.x * sin + cells.y * cos);
                let past = (follow.margin + follow.step / 2) as f32;
                let size = follow.size_for(viewport, 1.0).as_vec2();
                (shown / 2.0 + past).cmple(size / 2.0 + 0.01).all()
            };
            for degrees in 0..360 {
                let angle = (degrees as f32).to_radians();
                assert!(covers(&turning, angle), "{viewport} at {degrees}°");
            }
            assert!(covers(&LightFollow::default(), 0.0));
            assert!(!covers(&LightFollow::default(), 1.0));
        }
    }

    #[test]
    fn cells_are_the_nearest_power_of_two_with_some_give() {
        let follow = LightFollow {
            pixels_per_cell: 2.0,
            ..default()
        };
        let cells = |world_per_pixel, current| follow.cell_size_for(world_per_pixel, current);
        assert_eq!(cells(0.5, None), 1.0);
        assert_eq!(cells(1.0, None), 2.0);
        // 1.45 world units a cell is nearer 1 than 2 (in octaves: 0.54).
        assert_eq!(cells(0.73, None), 2.0);
        assert_eq!(cells(0.70, None), 1.0);
        // From 1, it takes 0.6 octaves to change.
        assert_eq!(cells(0.73, Some(1.0)), 1.0);
        assert_eq!(cells(0.76, Some(1.0)), 2.0);
        assert_eq!(cells(0.36, Some(1.0)), 1.0);
        assert_eq!(cells(0.32, Some(1.0)), 0.5);
        assert_eq!(cells(1000.0, None), 64.0);
        assert_eq!(cells(0.001, None), 1.0 / 16.0);
    }

    #[test]
    fn grids_cover_the_viewport_at_their_smallest_zoom() {
        let size = follow_size(UVec2::new(2400, 1600), 2.0, 32, 16);
        // 2 px a cell over 2^0.6 is 1.32 px: 1819 × 1213 cells, plus 80,
        // rounded up to multiples of 64.
        assert_eq!(size, UVec2::new(1920, 1344));
        // 4 px over 2^0.6 is 2.64 px: 728 × 410 cells, plus 48: 776 rounds
        // up to 832, 458 to 512.
        assert_eq!(
            follow_size(UVec2::new(1920, 1080), 4.0, 16, 16),
            [832, 512].into()
        );
    }

    /// With a light range, each cell size reaches the range rounded up to a
    /// power of two past the viewport, in its own cells; without one, the
    /// margin.
    #[test]
    fn grids_reach_the_range_in_their_own_cells() {
        let mut follow = LightFollow::default();
        let viewport = UVec2::new(1920, 1080);
        // 728 × 410 cells and a step of 16, as above.
        assert_eq!(follow.size_for(viewport, 1.0), [832, 512].into());
        follow.lighting.range = Some(20.0);
        // 20 cells, so 32 a side: 808 × 490.
        assert_eq!(follow.size_for(viewport, 1.0), [832, 512].into());
        // 80 cells, so 128 a side: 1000 × 682.
        assert_eq!(follow.size_for(viewport, 0.25), [1024, 704].into());
        // 5 cells, so 8 a side: 760 × 442.
        assert_eq!(follow.size_for(viewport, 4.0), [768, 448].into());
    }

    #[test]
    fn grids_move_in_whole_steps() {
        assert_eq!(
            follow_centre(Vec2::new(7.9, -8.1), 1.0, 16),
            Vec2::new(0.0, -16.0)
        );
        assert_eq!(
            follow_centre(Vec2::new(40.0, 47.0), 0.5, 16),
            Vec2::new(40.0, 48.0)
        );
        // So cell edges stay on multiples of the cell size.
        let size = follow_size(UVec2::new(1000, 700), 2.0, 32, 16);
        for camera in [Vec2::new(13.3, -91.7), Vec2::new(-1000.1, 3.3)] {
            let centre = follow_centre(camera, 0.25, 16);
            let corner = centre - size.as_vec2() * 0.25 / 2.0;
            assert_eq!(corner / 0.25, (corner / 0.25).round());
        }
    }
}
