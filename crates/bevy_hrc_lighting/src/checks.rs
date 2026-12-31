//! Warnings about things that do nothing for want of another setting. Most
//! of what lighting can do is off until asked for, and some of it needs
//! more than one thing set, on the grid, the camera or elsewhere.

use bevy::camera::visibility::RenderLayers;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

#[cfg(feature = "sprites")]
use super::LitSprite;
use super::{
    LightCanvas, LightDirection, LightFollow, LightGrid, LightMask, LightShape, LightShapes,
    LightSurfaces, LightView, RadianceCascades2d, SurfaceMap,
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
    TurnedPastGrid,
    NoShading,
    NormalsNeedDirection,
    ShadowsNeedDirection,
    ShadowsNeedNormals,
    ShadowsNeedLength,
    SunNeedsSpace,
    AimNeedsAimed,
    BounceNeedsDirection,
    MaskNeedsLayers,
    OnNoGridsLayers,
    #[cfg(feature = "sprites")]
    SpriteNeedsLayers,
    #[cfg(feature = "sprites")]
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
            Self::TurnedPastGrid => {
                "this camera is turned, so its corners may reach past the grids that follow it. Set LightFollow::turns"
            }
            Self::NoShading => {
                "LightSurfaces do nothing while the camera's RadianceCascades2d::shading is None"
            }
            Self::NormalsNeedDirection => {
                "normal maps look flat (only their height counts) unless the grid's lighting.direction is LightDirection::Mean or more"
            }
            Self::ShadowsNeedDirection => {
                "Shading::shadows does nothing unless the grid's lighting.direction is LightDirection::Mean or more"
            }
            Self::ShadowsNeedNormals => {
                "Shading::shadows does nothing without LightSurfaces::normals on the camera: height in that map casts them"
            }
            Self::ShadowsNeedLength => {
                "Shading::shadows does nothing while Shading::height or Shading::shadow_length is 0"
            }
            Self::SunNeedsSpace => {
                "GridLighting::sun lights nothing: it comes in through open space at the grid's edge, and there is none. Set the lighting's background to Background::SPACE, or give shapes or canvases some openness"
            }
            Self::AimNeedsAimed => {
                "this aimed shape shines all round: no grid's lighting has aimed on"
            }
            Self::BounceNeedsDirection => {
                "GridLighting::bounce can only guess how much light falls on walls unless lighting.direction is LightDirection::Mean or more"
            }
            Self::MaskNeedsLayers => {
                "nothing this camera shows is lit: its LightMask has no layers. Give it those that the lit parts are drawn on in white, or take it off to light the whole view"
            }
            Self::OnNoGridsLayers => {
                "this shape or LightCanvas is in no grid: its RenderLayers have none in common with any LightGrid's. LightFollow's grids have their camera's, and without RenderLayers both are on layer 0"
            }
            #[cfg(feature = "sprites")]
            Self::SpriteNeedsLayers => {
                "a map of this LitSprite isn't drawn: there are no layers for that kind. Give the camera LightSurfaces with some, or set LitSprite::layers"
            }
            #[cfg(feature = "sprites")]
            Self::SpriteNeedsSize => {
                "this LitSprite's maps aren't drawn: it has no size. Give it a Sprite to go by, or set LitSprite::size"
            }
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

type IsDrawn = Or<(With<LightShape>, With<LightShapes>, With<LightCanvas>)>;

#[allow(clippy::too_many_arguments)]
fn find_problems(
    mut problems: ResMut<Problems>,
    cameras: Query<
        (
            Entity,
            &Camera,
            &Projection,
            &GlobalTransform,
            Option<&RadianceCascades2d>,
            Option<&LightSurfaces>,
            Option<&LightFollow>,
            Option<&LightMask>,
        ),
        OnCameras,
    >,
    grids: Query<(Entity, &LightGrid)>,
    shapes: Query<(Entity, &LightShape)>,
    several: Query<(Entity, &LightShapes)>,
    canvases: Query<(), With<LightCanvas>>,
    drawn: Query<(Entity, Option<&RenderLayers>), IsDrawn>,
    draws: Query<Option<&RenderLayers>, With<LightGrid>>,
    #[cfg(feature = "sprites")] sprites: Query<(Entity, &LitSprite, Has<Sprite>)>,
    #[cfg(feature = "sprites")] surfaces: Query<&LightSurfaces>,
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
    for (entity, camera, projection, transform, lit, surfaces, follow, mask) in &cameras {
        if camera.is_active {
            if follow.is_some_and(|follow| !follow.turns) && turned(transform) {
                found.push((entity, Problem::TurnedPastGrid));
            }
            if mask.is_some_and(|mask| mask.layers == RenderLayers::none())
                && lit.is_some_and(|lit| lit.view == LightView::Lit)
            {
                found.push((entity, Problem::MaskNeedsLayers));
            }
            let grid = lit.and_then(|lit| grids.get(lit.grid).ok());
            let grid = grid.map(|(_, grid)| grid);
            let orthographic = matches!(projection, Projection::Orthographic(_));
            on_camera(
                lit,
                grid,
                surfaces,
                follow.is_some(),
                orthographic,
                |problem| {
                    found.push((entity, problem));
                },
            );
        }
    }
    for (entity, grid) in &grids {
        // Canvases' openness is in images that may only be on the GPU.
        if grid.lighting.sun.is_some_and(|sun| sun.light != Vec3::ZERO)
            && grid.lighting.background.open <= 0.0
            && canvases.is_empty()
            && !shapes().any(|(_, shape)| shape.open > 0.0)
        {
            found.push((entity, Problem::SunNeedsSpace));
        }
        if grid
            .lighting
            .bounce
            .is_some_and(|bounce| bounce.walls > 0.0)
            && grid.lighting.direction == LightDirection::None
        {
            found.push((entity, Problem::BounceNeedsDirection));
        }
    }
    if !grids.is_empty() {
        let aimed = grids.iter().any(|(_, grid)| grid.lighting.aimed);
        for (entity, shape) in shapes() {
            if shape.aim.is_some() && !aimed {
                found.push((entity, Problem::AimNeedsAimed));
            }
        }
    }
    if !draws.is_empty() {
        let usual = RenderLayers::default();
        let any = draws.iter().fold(RenderLayers::none(), |any, layers| {
            any.union(layers.unwrap_or(&usual))
        });
        for (entity, layers) in &drawn {
            if !any.intersects(layers.unwrap_or(&usual)) {
                found.push((entity, Problem::OnNoGridsLayers));
            }
        }
    }
    #[cfg(feature = "sprites")]
    let shared = LightSurfaces::all(surfaces);
    #[cfg(feature = "sprites")]
    for (entity, sprite, drawn) in &sprites {
        let layers = sprite.layers.as_ref().unwrap_or(&shared);
        let sized = sprite
            .size
            .map_or(drawn, |size| size.x != 0.0 && size.y != 0.0);
        for map in SurfaceMap::ALL {
            if sprite.image(map).is_none() {
                continue;
            }
            if map.layers(layers).is_none() {
                found.push((entity, Problem::SpriteNeedsLayers));
            } else if !sized {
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

/// Whether a camera is turned further than shaking it would, and not just upside
/// down.
fn turned(transform: &GlobalTransform) -> bool {
    const SHAKE: f32 = 0.2;
    let right = transform.affine().matrix3.x_axis.truncate();
    right.normalize_or_zero().y.abs() > SHAKE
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
        if grid.lighting.direction == LightDirection::None {
            found(Problem::ShadowsNeedDirection);
        }
        if shading.height <= 0.0 || shading.shadow_length <= 0.0 {
            found(Problem::ShadowsNeedLength);
        }
    } else if normals && grid.lighting.direction == LightDirection::None {
        found(Problem::NormalsNeedDirection);
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::visibility::RenderLayers;

    use super::*;
    use crate::{Aim, Background, Bounce, LightMaterial, LightSun, Shading, Shape};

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
        grid.lighting.direction = direction;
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
        let lamp = Shape::disc(Vec2::ZERO, 1.0, LightMaterial::lamp(Vec3::ONE));
        LightShape(lamp.aimed(Aim::default()))
    }

    /// With all that they need, shading, shadows, the sun, aimed lamps and lit
    /// sprites bring no warnings.
    #[test]
    fn nothing_missing_warns_of_nothing() {
        let found = warned(|world| {
            let mut grid = grid(LightDirection::Mean);
            grid.lighting.aimed = true;
            grid.lighting.bounce = Some(Bounce::default());
            grid.lighting.background = Background::SPACE;
            grid.lighting.sun = Some(LightSun::new(Dir2::X, Vec3::ONE));
            shaded(world, grid, Some(shadows()));
            world.spawn(aimed());
            #[cfg(feature = "sprites")]
            world.spawn(LitSprite {
                size: Some(Vec2::ONE),
                normals: Some(Handle::default()),
                layers: Some(LightSurfaces {
                    normals: Some(RenderLayers::layer(1)),
                    ..default()
                }),
                ..default()
            });
            // Taking its sprite's size and the camera's layers.
            #[cfg(feature = "sprites")]
            world.spawn((
                Sprite::default(),
                LitSprite {
                    normals: Some(Handle::default()),
                    ..default()
                },
            ));
            // Following, but with no viewport yet; and lighting turned off.
            world.spawn((Camera2d, LightFollow::default()));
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
            let projection = Projection::Perspective(default());
            world.spawn((Camera2d, projection, LightFollow::default()));
        });
        assert_eq!(found, [Problem::NotOrthographic]);
    }

    /// Only when it's turned further than a shake, and its grids aren't made for
    /// that.
    #[test]
    fn cameras_turned_past_their_grids_are_warned_about() {
        let turned = |degrees: f32, turns: bool| {
            warned(|world| {
                let turn = Quat::from_rotation_z(degrees.to_radians());
                world.spawn((
                    Camera2d,
                    // Nothing here works it out from the `Transform`.
                    GlobalTransform::from(Transform::from_rotation(turn)),
                    LightFollow { turns, ..default() },
                ));
            })
        };
        for degrees in [0.0, 5.0, -5.0, 180.0] {
            assert_eq!(turned(degrees, false), [], "{degrees}°");
        }
        for degrees in [30.0, 90.0, 200.0] {
            assert_eq!(turned(degrees, false), [Problem::TurnedPastGrid]);
            assert_eq!(turned(degrees, true), []);
        }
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
            grid.lighting.sun = Some(LightSun::new(Dir2::X, Vec3::ONE));
            grid
        };
        let found = warned(|world| {
            world.spawn(sunny());
        });
        assert_eq!(found, [Problem::SunNeedsSpace]);
        let found = warned(|world| {
            world.spawn(sunny());
            let window = Shape::disc(Vec2::ZERO, 9.0, LightMaterial::EMPTY).with_open(1.0);
            world.spawn(LightShape(window));
        });
        assert_eq!(found, []);
        let found = warned(|world| {
            world.spawn(sunny());
            let window = Shape::rect(Vec2::ZERO, Vec2::ONE, LightMaterial::EMPTY).with_open(1.0);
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
    fn bounce_with_no_direction_is_warned_about() {
        let found = warned(|world| {
            let mut grid = grid(LightDirection::None);
            grid.lighting.bounce = Some(Bounce::default());
            world.spawn(grid);
        });
        assert_eq!(found, [Problem::BounceNeedsDirection]);
    }

    #[test]
    fn masks_on_no_layers_are_warned_about() {
        let masked = |mask: LightMask, view| {
            warned(move |world| {
                let grid = world.spawn(grid(LightDirection::None)).id();
                let lit = RadianceCascades2d {
                    view,
                    ..RadianceCascades2d::new(grid)
                };
                world.spawn((Camera2d, lit, mask));
            })
        };
        let layers = RenderLayers::layer(1);
        assert_eq!(masked(LightMask { layers }, LightView::Lit), []);
        assert_eq!(masked(LightMask::default(), LightView::Unlit), []);
        let found = masked(LightMask::default(), LightView::Lit);
        assert_eq!(found, [Problem::MaskNeedsLayers]);
    }

    #[cfg(feature = "sprites")]
    #[test]
    fn lit_sprites_whose_maps_dont_show_are_warned_about() {
        let sprite = |size, layer: Option<usize>| LitSprite {
            size,
            normals: Some(Handle::default()),
            layers: layer.map(|layer| LightSurfaces {
                normals: Some(RenderLayers::layer(layer)),
                ..default()
            }),
            ..default()
        };
        let found = warned(|world| {
            world.spawn(sprite(Some(Vec2::ONE), None));
        });
        assert_eq!(found, [Problem::SpriteNeedsLayers]);
        let found = warned(|world| {
            // It says so itself, whatever cameras have.
            let none = Some(LightSurfaces::default());
            let layers = sprite(None, Some(1)).layers;
            world.spawn(layers.unwrap());
            world.spawn(LitSprite {
                layers: none,
                ..sprite(Some(Vec2::ONE), None)
            });
        });
        assert!(found.contains(&Problem::SpriteNeedsLayers));
        let found = warned(|world| {
            world.spawn(sprite(Some(Vec2::ZERO), Some(1)));
        });
        assert_eq!(found, [Problem::SpriteNeedsSize]);
        let found = warned(|world| {
            world.spawn(sprite(None, Some(1)));
        });
        assert_eq!(found, [Problem::SpriteNeedsSize]);
    }

    #[test]
    fn shapes_on_no_grids_layers_are_warned_about() {
        let layer = RenderLayers::layer;
        let lamp = || LightShape::default();
        let grid = || grid(LightDirection::None);
        // With no grids yet, or with one that has some of its layers.
        for grids in [vec![], vec![layer(0)], vec![layer(3), layer(0).with(1)]] {
            let found = warned(|world| {
                world.spawn(lamp());
                world.spawn_batch(grids.into_iter().map(move |on| (grid(), on)));
            });
            assert_eq!(found, []);
        }
        let found = warned(|world| {
            world.spawn((lamp(), layer(1)));
            world.spawn(grid());
        });
        assert_eq!(found, [Problem::OnNoGridsLayers]);
        let found = warned(|world| {
            world.spawn(lamp());
            world.spawn((grid(), layer(1)));
        });
        assert_eq!(found, [Problem::OnNoGridsLayers]);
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
