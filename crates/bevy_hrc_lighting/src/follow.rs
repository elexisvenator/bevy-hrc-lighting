//! Grids that follow a camera: [`LightFollow`].

use bevy::camera::CameraUpdateSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::{LightGrid, RadianceCascades2d};
use hrc_lighting::reference::hrc::Settings;
use hrc_lighting::scene::side_at_least;

pub(super) fn build(app: &mut App) {
    app.add_observer(stop_following)
        .add_observer(remove_grids)
        .add_systems(
            PostUpdate,
            follow_cameras
                .after(CameraUpdateSystems)
                .before(TransformSystems::Propagate),
        );
}

/// Lights a camera with grids that follow it, sized for its viewport, with
/// a cell size from its zoom.
///
/// - The cell size is the power of two of world units nearest to
///   [`pixels_per_cell`](Self::pixels_per_cell) screen pixels, within
///   [`cell_sizes`](Self::cell_sizes). It changes only once the zoom is a
///   little past halfway to the next, so zooming back and forth across the
///   line doesn't flip it.
/// - Each grid is centred on the camera to the nearest
///   [`step`](Self::step) cells, so it moves through the world in whole
///   steps and the light in the world stays put while the camera pans
///   between them: the cascade's probes keep their places for every level
///   whose spacing divides the step.
/// - Its size covers the viewport at the smallest zoom of its cell size,
///   plus a step and, on every side, the light [`range`](Self::range) in
///   cells rounded up to a power of two
///   ([`Settings::sure_reach`](hrc_lighting::reference::hrc::Settings::sure_reach);
///   or [`margin`](Self::margin) cells without a range). Every cell's light
///   reaches at least that far, so no lamp whose light reaches the screen
///   from every cell is left out. Light carries on fainter, up to three
///   times that ([`Settings::reach`](hrc_lighting::reference::hrc::Settings::reach)),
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
/// The camera needs an orthographic [`Projection`], zoomed by its scale
/// or by the camera's `Transform` scale, and no parent. Its
/// [`RadianceCascades2d`] keeps its view settings; the grids are set for
/// it. They're in [`LightFollowGrids`], and go with this component.
#[derive(Component, Clone, Debug)]
#[require(RadianceCascades2d)]
pub struct LightFollow {
    /// What the grids are lit with: background, glow, settings, edge light
    /// and sun, copied to them every frame. Its size and cell size are
    /// ignored, and so is its light range if [`range`](Self::range) is set.
    /// Its sun's bounce is per world unit rather than per cell: each grid
    /// scales it by its cell size.
    pub grid: LightGrid,
    /// Screen pixels a cell should cover, between this over √2 and this
    /// times √2.
    pub pixels_per_cell: f32,
    /// The smallest and largest cell size, in world units: powers of two.
    pub cell_sizes: (f32, f32),
    /// Cells of grid past each side of the viewport, to bring in light from
    /// lamps just off screen. Only without a [`range`](Self::range): with one, the
    /// range in cells rounded up to a power of two is the margin.
    pub margin: u32,
    /// Cells a grid moves by: a power of two. A bigger step changes the
    /// light less when it moves, but less often (see the `bench --snap`
    /// example), and needs a bigger grid.
    pub step: u32,
    /// How far light travels, in world units, if not across the whole
    /// grid: turned into cells for each grid's cell size, which rounded up
    /// to a power of two is how far each grid reaches past the viewport.
    pub range: Option<f32>,
    /// Seconds a change of cell size takes to crossfade.
    pub fade: f32,
}

/// The two grids that light a [`LightFollow`] camera. The plugin adds it,
/// once it knows the camera's viewport, and despawns the grids when it goes.
#[derive(Component, Debug)]
pub struct LightFollowGrids {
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

impl LightFollow {
    /// Grids lit as `grid` is, four screen pixels a cell, cells from 1/16 to
    /// 64 world units, a margin of 32 cells, moving in steps of 16 and
    /// crossfading over a quarter of a second.
    pub fn new(grid: LightGrid) -> Self {
        Self {
            grid,
            pixels_per_cell: 4.0,
            cell_sizes: (1.0 / 16.0, 64.0),
            margin: 32,
            step: 16,
            range: None,
            fade: 0.25,
        }
    }

    /// Cells across and down for a grid of `cell_size` following a camera
    /// with a `viewport` of physical pixels: see [`follow_size`], with the
    /// light range in cells rounded up to a power of two as the margin if
    /// there is one.
    pub fn size_for(&self, viewport: UVec2, cell_size: f32) -> UVec2 {
        let margin = margin_for(self.range, self.margin, cell_size);
        follow_size(viewport, self.pixels_per_cell, margin, self.step)
    }
}

/// How far past halfway between two cell sizes, in octaves, the zoom must
/// go to change them.
const HYSTERESIS: f32 = 0.1;

/// The cell size for `world_per_pixel` world units a screen pixel: the
/// power of two nearest `pixels_per_cell` pixels, unless `current` is
/// still within `HYSTERESIS` past halfway to it.
pub fn follow_cell_size(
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
    level.exp2().clamp(smallest, largest)
}

/// Cells across and down for a grid that covers `viewport` pixels at the
/// smallest zoom of a cell size, plus `margin` cells each side and a
/// `step`, each side a [`valid_side`](hrc_lighting::scene::valid_side).
pub fn follow_size(viewport: UVec2, pixels_per_cell: f32, margin: u32, step: u32) -> UVec2 {
    let fewest_pixels = pixels_per_cell * (-0.5 - HYSTERESIS).exp2();
    let cells = (viewport.as_vec2() / fewest_pixels).ceil().as_uvec2();
    (cells + 2 * margin + step).map(side_at_least)
}

/// Where a grid of `cell_size` cells moving in steps of `step` cells is
/// centred for a camera at `camera`: the nearest multiple of the step.
pub fn follow_centre(camera: Vec2, cell_size: f32, step: u32) -> Vec2 {
    let stride = cell_size * step as f32;
    (camera / stride).round() * stride
}

/// Cells past each side of the viewport: the light range in cells rounded
/// up to a power of two, as far as every cell's light surely reaches, or
/// `margin` without one.
fn margin_for(range: Option<f32>, margin: u32, cell_size: f32) -> u32 {
    let settings = Settings {
        range: range.map(|range| range_cells(range, cell_size)),
        ..Settings::default()
    };
    settings.sure_reach().unwrap_or(margin)
}

/// The light range in cells for `range` world units and `cell_size`.
fn range_cells(range: f32, cell_size: f32) -> u32 {
    (range / cell_size).ceil().max(1.0) as u32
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
    time: Res<Time>,
    mut cameras: Query<(
        Entity,
        &LightFollow,
        Option<&mut LightFollowGrids>,
        &mut RadianceCascades2d,
        &Camera,
        &Projection,
        &Transform,
    )>,
    mut grids: Query<(&mut LightGrid, &mut Transform), Without<LightFollow>>,
) {
    for (entity, follow, state, mut lit, camera, projection, transform) in &mut cameras {
        let (Projection::Orthographic(ortho), Some(viewport)) =
            (projection, camera.physical_viewport_size())
        else {
            continue;
        };
        if viewport.x == 0 || ortho.area.width() <= 0.0 {
            continue;
        }
        // Zoomed by the projection's scale or the transform's (as Bevy's
        // `PanCamera` does).
        let world_per_pixel = ortho.area.width() * transform.scale.x.abs() / viewport.x as f32;
        let at = transform.translation.truncate();
        let grid_for = |cell_size: f32| {
            let mut grid = follow.grid.clone();
            let margin = margin_for(follow.range, follow.margin, cell_size);
            grid.size = follow_size(viewport, follow.pixels_per_cell, margin, follow.step);
            grid.cell_size = cell_size;
            if let Some(range) = follow.range {
                grid.settings.range = Some(range_cells(range, cell_size));
            }
            if let Some(sun) = &mut grid.sun {
                sun.bounce *= cell_size;
            }
            grid
        };
        let place = |cell_size: f32| {
            Transform::from_translation(follow_centre(at, cell_size, follow.step).extend(0.0))
        };

        let Some(mut state) = state else {
            let cell_size = follow_cell_size(
                world_per_pixel,
                follow.pixels_per_cell,
                follow.cell_sizes,
                None,
            );
            // Both alike, so their engines are built together.
            let grids =
                [(); 2].map(|_| commands.spawn((grid_for(cell_size), place(cell_size))).id());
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
        let wanted = follow_cell_size(
            world_per_pixel,
            follow.pixels_per_cell,
            follow.cell_sizes,
            Some(shown_cell),
        );
        // A change waits for the last crossfade to finish.
        if wanted != shown_cell && state.fading == 0.0 {
            let next = 1 - state.current;
            state.current = next;
            state.cells[next] = wanted;
            state.fading = follow.fade;
        }
        let mut lost = false;
        for (grid, cell_size) in state.grids.into_iter().zip(state.cells) {
            match grids.get_mut(grid) {
                Ok((mut grid, mut grid_transform)) => {
                    *grid = grid_for(cell_size);
                    *grid_transform = place(cell_size);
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
        LightFollow::new(LightGrid::new(UVec2::splat(4), 1.0))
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
        changed.grid.only_seen = false;
        app.world_mut().entity_mut(camera).insert(changed);
        app.update();
        assert_eq!(grids(&mut app), first);
        for &grid in &first {
            assert!(!app.world().get::<LightGrid>(grid).unwrap().only_seen);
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

    #[test]
    fn cells_are_the_nearest_power_of_two_with_some_give() {
        let cells = |world_per_pixel, current| {
            follow_cell_size(world_per_pixel, 2.0, (1.0 / 16.0, 64.0), current)
        };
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
        let mut follow = LightFollow::new(LightGrid::new(UVec2::splat(4), 1.0));
        let viewport = UVec2::new(1920, 1080);
        // 728 × 410 cells and a step of 16, as above.
        assert_eq!(follow.size_for(viewport, 1.0), [832, 512].into());
        follow.range = Some(20.0);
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
