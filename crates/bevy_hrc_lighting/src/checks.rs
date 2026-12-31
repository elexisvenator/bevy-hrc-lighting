//! Warnings about things that do nothing for want of another setting. Most
//! of what lighting can do is off until asked for, and some of it needs
//! more than one thing set, on the grid, the camera or elsewhere.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;

use super::{
    LightFollow, LightGrid, LightLayer, LightMask, LightShape, LightShapes, LightSurfaces,
    LightView, LitSprite, RadianceCascades2d, SurfaceMap,
};

pub(super) fn build(app: &mut App) {
    app.init_resource::<Problems>()
        .add_systems(Last, find_problems);
}

/// Frames from one look for problems to the next. One must be there twice in
/// a row to count, so what's only half set up for a few frames doesn't.
const EVERY: u32 = 30;

/// Something set that does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Problem {
    NotLit,
    NoGrid,
    NotOrthographic,
    NoShading,
    NormalsNeedDirection,
    ShadowsNeedDirection,
    ShadowsNeedNormals,
    ShadowsNeedLength,
    SunNeedsSpace,
    AimNeedsAimed,
    SpriteNeedsLayers,
    SpriteNeedsSize,
}

impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::NotLit => {
                "LightMask and LightSurfaces do nothing on a camera without RadianceCascades2d or LightFollow"
            }
            Self::NoGrid => {
                "this camera isn't lit: RadianceCascades2d::grid isn't an entity with a LightGrid. Set it, give the camera LightFollow, or set its view to LightView::Unlit"
            }
            Self::NotOrthographic => {
                "this camera isn't lit: LightFollow needs an orthographic Projection"
            }
            Self::NoShading => {
                "LightSurfaces do nothing while the camera's RadianceCascades2d::shading is None"
            }
            Self::NormalsNeedDirection => {
                "normal maps look flat (only their height counts) unless the grid's settings.direction is LightDirection::Mean or more"
            }
            Self::ShadowsNeedDirection => {
                "Shading::shadows does nothing unless the grid's settings.direction is LightDirection::Mean or more"
            }
            Self::ShadowsNeedNormals => {
                "Shading::shadows does nothing without LightSurfaces::normals on the camera: height in that map casts them"
            }
            Self::ShadowsNeedLength => {
                "Shading::shadows does nothing while Shading::height or Shading::shadow_length is 0"
            }
            Self::SunNeedsSpace => {
                "LightGrid::sun lights nothing: it comes in through open space at the grid's edge, and there is none. Set the grid's background to Background::SPACE, or give shapes or layers some openness"
            }
            Self::AimNeedsAimed => {
                "this aimed shape shines all round: no LightGrid has settings.aimed on"
            }
            Self::SpriteNeedsLayers => {
                "a map of this LitSprite isn't drawn: LitSprite::layers has none for that kind of map. Give it the camera's LightSurfaces"
            }
            Self::SpriteNeedsSize => "this LitSprite's maps aren't drawn: its size is 0",
        }
    }
}

#[derive(Resource, Default)]
struct Problems {
    frame: u32,
    /// Those there at the last look.
    found: HashSet<Problem>,
    /// Those warned about: each only once, however many things have it.
    warned: HashSet<Problem>,
}

type OnCameras = Or<(
    With<RadianceCascades2d>,
    With<LightMask>,
    With<LightSurfaces>,
)>;

#[allow(clippy::too_many_arguments)]
fn find_problems(
    mut problems: ResMut<Problems>,
    cameras: Query<
        (
            Entity,
            &Camera,
            &Projection,
            Option<&RadianceCascades2d>,
            Option<&LightSurfaces>,
            Has<LightFollow>,
        ),
        OnCameras,
    >,
    grids: Query<(Entity, &LightGrid)>,
    shapes: Query<(Entity, &LightShape)>,
    several: Query<(Entity, &LightShapes)>,
    layers: Query<(), With<LightLayer>>,
    sprites: Query<(Entity, &LitSprite)>,
) {
    problems.frame += 1;
    if !problems.frame.is_multiple_of(EVERY) {
        return;
    }
    let mut found = Vec::new();
    let one = shapes.iter().map(|(entity, shape)| (entity, &shape.0));
    let several = several
        .iter()
        .flat_map(|(entity, shapes)| shapes.0.iter().map(move |shape| (entity, shape)));
    let shapes = || one.clone().chain(several.clone());
    for (entity, camera, projection, lit, surfaces, follows) in &cameras {
        if camera.is_active {
            let grid = lit.and_then(|lit| grids.get(lit.grid).ok());
            let grid = grid.map(|(_, grid)| grid);
            let orthographic = matches!(projection, Projection::Orthographic(_));
            on_camera(lit, grid, surfaces, follows, orthographic, |problem| {
                found.push((entity, problem));
            });
        }
    }
    for (entity, grid) in &grids {
        // Layers' openness is in images that may only be on the GPU.
        if grid.sun.is_some_and(|sun| sun.light != Vec3::ZERO)
            && grid.background.open <= 0.0
            && layers.is_empty()
            && !shapes().any(|(_, shape)| shape.open > 0.0)
        {
            found.push((entity, Problem::SunNeedsSpace));
        }
    }
    if !grids.is_empty() {
        let aimed = grids.iter().any(|(_, grid)| grid.settings.aimed);
        for (entity, shape) in shapes() {
            if shape.aim.is_some() && !aimed {
                found.push((entity, Problem::AimNeedsAimed));
            }
        }
    }
    for (entity, sprite) in &sprites {
        for map in SurfaceMap::ALL {
            if sprite.image(map).is_none() {
                continue;
            }
            if map.layers(&sprite.layers).is_none() {
                found.push((entity, Problem::SpriteNeedsLayers));
            } else if sprite.size.x == 0.0 || sprite.size.y == 0.0 {
                found.push((entity, Problem::SpriteNeedsSize));
            }
        }
    }

    let before = std::mem::take(&mut problems.found);
    for (entity, problem) in found {
        if before.contains(&problem) && problems.warned.insert(problem) {
            warn!("{entity}: {}", problem.message());
        }
        problems.found.insert(problem);
    }
}

/// What does nothing on a camera lit as `lit` says, by `grid` if that's
/// there.
fn on_camera(
    lit: Option<&RadianceCascades2d>,
    grid: Option<&LightGrid>,
    surfaces: Option<&LightSurfaces>,
    follows: bool,
    orthographic: bool,
    mut found: impl FnMut(Problem),
) {
    let Some(lit) = lit else {
        return found(Problem::NotLit);
    };
    if lit.view == LightView::Unlit {
        return;
    }
    if follows && !orthographic {
        return found(Problem::NotOrthographic);
    }
    let Some(grid) = grid else {
        // Following, it has none until its viewport is known.
        if !follows {
            found(Problem::NoGrid);
        }
        return;
    };
    let has = |map: SurfaceMap| surfaces.is_some_and(|s| map.layers(s).is_some());
    let Some(shading) = lit.shading else {
        if SurfaceMap::ALL.into_iter().any(has) {
            found(Problem::NoShading);
        }
        return;
    };
    let normals = has(SurfaceMap::Normals);
    if shading.shadows > 0.0 {
        if !normals {
            found(Problem::ShadowsNeedNormals);
        }
        if !grid.settings.directional() {
            found(Problem::ShadowsNeedDirection);
        }
        if shading.height <= 0.0 || shading.shadow_length <= 0.0 {
            found(Problem::ShadowsNeedLength);
        }
    } else if normals && !grid.settings.directional() {
        found(Problem::NormalsNeedDirection);
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::visibility::RenderLayers;

    use super::*;
    use crate::{Aim, Background, LightDirection, LightSun, Material, Shading, Shape};

    /// What's warned about once `set_up` has run for a while.
    fn warned(set_up: impl FnOnce(&mut World)) -> Vec<Problem> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        build(&mut app);
        set_up(app.world_mut());
        for _ in 0..2 * EVERY {
            app.update();
        }
        let warned = &app.world().resource::<Problems>().warned;
        warned.iter().copied().collect()
    }

    fn grid(direction: LightDirection) -> LightGrid {
        let mut grid = LightGrid::new(UVec2::splat(64), 1.0);
        grid.settings.direction = direction;
        grid
    }

    /// A camera with normal maps, lit by `grid` and shaded by `shading`.
    fn shaded(world: &mut World, grid: LightGrid, shading: Option<Shading>) {
        let grid = world.spawn(grid).id();
        world.spawn((
            Camera2d,
            RadianceCascades2d {
                shading,
                ..RadianceCascades2d::new(grid)
            },
            LightSurfaces {
                normals: Some(RenderLayers::layer(1)),
                ..default()
            },
        ));
    }

    fn shadows() -> Shading {
        Shading {
            shadows: 1.0,
            ..default()
        }
    }

    fn aimed() -> LightShape {
        let lamp = Shape::disc(Vec2::ZERO, 1.0, Material::lamp(Vec3::ONE));
        LightShape(lamp.aimed(Aim::default()))
    }

    /// With all that they need, shading, shadows, the sun, aimed lamps and lit
    /// sprites bring no warnings.
    #[test]
    fn nothing_missing_warns_of_nothing() {
        let found = warned(|world| {
            let mut grid = grid(LightDirection::Mean);
            grid.settings.aimed = true;
            grid.background = Background::SPACE;
            grid.sun = Some(LightSun::new(Dir2::X, Vec3::ONE));
            shaded(world, grid, Some(shadows()));
            world.spawn(aimed());
            world.spawn(LitSprite {
                size: Vec2::ONE,
                normals: Some(Handle::default()),
                layers: LightSurfaces {
                    normals: Some(RenderLayers::layer(1)),
                    ..default()
                },
                ..default()
            });
            // Following, but with no viewport yet; and lighting turned off.
            world.spawn((
                Camera2d,
                LightFollow::new(LightGrid::new(UVec2::splat(64), 1.0)),
            ));
            world.spawn((
                Camera2d,
                RadianceCascades2d {
                    view: LightView::Unlit,
                    ..default()
                },
            ));
        });
        assert_eq!(found, []);
    }

    #[test]
    fn cameras_that_arent_lit_are_warned_about() {
        let mask = || LightMask {
            layers: RenderLayers::layer(1),
        };
        let found = warned(|world| {
            world.spawn((Camera2d, mask()));
        });
        assert_eq!(found, [Problem::NotLit]);
        let found = warned(|world| {
            world.spawn((Camera2d, RadianceCascades2d::default()));
        });
        assert_eq!(found, [Problem::NoGrid]);
        let found = warned(|world| {
            let grid = LightGrid::new(UVec2::splat(64), 1.0);
            let projection = Projection::Perspective(default());
            world.spawn((Camera2d, projection, LightFollow::new(grid)));
        });
        assert_eq!(found, [Problem::NotOrthographic]);
    }

    #[test]
    fn shading_that_does_nothing_is_warned_about() {
        let found = warned(|world| shaded(world, grid(LightDirection::Mean), None));
        assert_eq!(found, [Problem::NoShading]);
        let found = warned(|world| {
            shaded(world, grid(LightDirection::None), Some(Shading::default()));
        });
        assert_eq!(found, [Problem::NormalsNeedDirection]);
        let found = warned(|world| shaded(world, grid(LightDirection::None), Some(shadows())));
        assert_eq!(found, [Problem::ShadowsNeedDirection]);
        let found = warned(|world| {
            let shading = Shading {
                shadow_length: 0.0,
                ..shadows()
            };
            shaded(world, grid(LightDirection::Mean), Some(shading));
        });
        assert_eq!(found, [Problem::ShadowsNeedLength]);
        let found = warned(|world| {
            let grid = world.spawn(grid(LightDirection::Mean)).id();
            world.spawn((
                Camera2d,
                RadianceCascades2d {
                    shading: Some(shadows()),
                    ..RadianceCascades2d::new(grid)
                },
            ));
        });
        assert_eq!(found, [Problem::ShadowsNeedNormals]);
    }

    #[test]
    fn suns_and_aimed_lamps_that_do_nothing_are_warned_about() {
        let sunny = || {
            let mut grid = grid(LightDirection::None);
            grid.sun = Some(LightSun::new(Dir2::X, Vec3::ONE));
            grid
        };
        let found = warned(|world| {
            world.spawn(sunny());
        });
        assert_eq!(found, [Problem::SunNeedsSpace]);
        let found = warned(|world| {
            world.spawn(sunny());
            let window = Shape::disc(Vec2::ZERO, 9.0, Material::EMPTY).with_open(1.0);
            world.spawn(LightShape(window));
        });
        assert_eq!(found, []);
        let found = warned(|world| {
            world.spawn(sunny());
            let window = Shape::rect(Vec2::ZERO, Vec2::ONE, Material::EMPTY).with_open(1.0);
            world.spawn(LightShapes(vec![window]));
        });
        assert_eq!(found, []);

        let found = warned(|world| {
            world.spawn(grid(LightDirection::None));
            world.spawn(aimed());
        });
        assert_eq!(found, [Problem::AimNeedsAimed]);
        let found = warned(|world| {
            world.spawn(grid(LightDirection::None));
            world.spawn(LightShapes(vec![aimed().0]));
        });
        assert_eq!(found, [Problem::AimNeedsAimed]);
    }

    #[test]
    fn lit_sprites_whose_maps_dont_show_are_warned_about() {
        let sprite = |size, layer: Option<usize>| LitSprite {
            size,
            normals: Some(Handle::default()),
            layers: LightSurfaces {
                normals: layer.map(RenderLayers::layer),
                ..default()
            },
            ..default()
        };
        let found = warned(|world| {
            world.spawn(sprite(Vec2::ONE, None));
        });
        assert_eq!(found, [Problem::SpriteNeedsLayers]);
        let found = warned(|world| {
            world.spawn(sprite(Vec2::ZERO, Some(1)));
        });
        assert_eq!(found, [Problem::SpriteNeedsSize]);
    }

    /// What's only missing for a moment, as while a level loads, isn't.
    #[test]
    fn whats_soon_put_right_isnt_warned_about() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        build(&mut app);
        let world = app.world_mut();
        let camera = world.spawn((Camera2d, RadianceCascades2d::default())).id();
        for _ in 0..EVERY {
            app.update();
        }
        let problems = app.world().resource::<Problems>();
        assert!(problems.found.contains(&Problem::NoGrid));
        let world = app.world_mut();
        let grid = world.spawn(grid(LightDirection::None)).id();
        world.get_mut::<RadianceCascades2d>(camera).unwrap().grid = grid;
        for _ in 0..3 * EVERY {
            app.update();
        }
        assert!(app.world().resource::<Problems>().warned.is_empty());
    }
}
