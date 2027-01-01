//! Lit sprites: a sprite's own surface maps, drawn for it on the
//! [`LightSurfaces`] layers, following it.
//!
//! Each map is a child of the sprite. Normals and material hold directions,
//! which `lit_sprite.wesl` turns by the child's transform: nothing is sent
//! to the GPU as sprites turn but the transforms Bevy sends anyway, and
//! sprites with the same maps share their materials.

use bevy::asset::uuid_handle;
use bevy::ecs::entity::EntityHashSet;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::{Shader, ShaderRef};
use bevy::sprite::Anchor;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};

use super::LightingSystems;
use super::surfaces::{LightSurfaces, SurfaceMap};

const SHADER: Handle<Shader> = uuid_handle!("6f1f0b8e-6c0e-4d8a-9a57-2f3a8b9d4c11");

pub(super) fn build(app: &mut App) {
    app.add_plugins(Material2dPlugin::<TurnedMap>::default())
        .add_systems(
            PostUpdate,
            // Before, so new maps are drawn where their sprite is.
            (remove_maps, update_maps)
                .in_set(LightingSystems::Sprites)
                .before(TransformSystems::Propagate),
        );
    if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
        let shader = Shader::from_wesl(
            include_str!("lit_sprite.wesl"),
            "embedded://bevy_hrc_lighting/lit_sprite.wesl",
        );
        shaders
            .insert(&SHADER, shader)
            .expect("a fixed handle is always valid");
    }
}

/// Surface maps for the sprite on the same entity.
///
/// Give the entity a `Sprite` for its colour, and these for what it's made of. A
/// child draws each, where
/// the sprite is and as big, for the cameras with [`LightSurfaces`].
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::LitSprite;
/// # fn crate_sprite(mut commands: Commands, assets: Res<AssetServer>) {
/// commands.spawn((
///     Sprite::from_image(assets.load("crate.png")),
///     LitSprite {
///         normals: Some(assets.load("crate_normals.png")),
///         ..default()
///     },
/// ));
/// # }
/// ```
///
/// Maps are in [`LightSurfaces`]' formats, with normals and
/// brushing in the sprite's own frame: they turn with the sprite (about
/// its `z` axis), and mirror with it. Alpha is how much of each texel a map
/// covers: normals and material keep only texels at least half covered,
/// whole, so their edges are hard.
///
/// Maps follow the `Sprite`'s flips, its [`Anchor`], and the part of its
/// image it shows (its `rect` and `texture_atlas`), for which they need the
/// image's layout, texel for texel. They fade with its colour's alpha, but
/// normals and material can't be partly there: they go when it falls below
/// half. They don't follow its `image_mode`.
///
/// It needs the `sprites` feature, which is on by default.
#[cfg_attr(docsrs, doc(cfg(feature = "sprites")))]
#[derive(Component, Clone, Debug, Default, Reflect, FromTemplate)]
#[require(Transform, Visibility)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LitSprite {
    /// How big the maps are drawn, in world units, if not as big as the
    /// `Sprite`. Without a `Sprite`, nothing is drawn unless this says.
    pub size: Option<Vec2>,
    /// Which way it faces, in red and green, and its height, in blue: see
    /// [`LightSurfaces::normals`].
    #[template(built_in)]
    pub normals: Option<Handle<Image>>,
    /// Roughness in red, metalness in green and brushing in blue: see
    /// [`LightSurfaces::material`].
    #[template(built_in)]
    pub material: Option<Handle<Image>>,
    /// Wetness in red and dirt in green: see [`LightSurfaces::weather`].
    #[template(built_in)]
    pub weather: Option<Handle<Image>>,
    /// What it shows of itself, unlit: see [`LightSurfaces::emissive`].
    #[template(built_in)]
    pub emissive: Option<Handle<Image>>,
    /// Which layers each kind of map goes on, if not all those that cameras'
    /// [`LightSurfaces`] draw that kind from: to keep a sprite's maps from some
    /// cameras, or where one camera's layers for a kind are another's for a
    /// different one. A kind with no layers isn't drawn.
    pub layers: Option<LightSurfaces>,
}

impl LitSprite {
    pub(super) fn image(&self, map: SurfaceMap) -> Option<&Handle<Image>> {
        match map {
            SurfaceMap::Normals => self.normals.as_ref(),
            SurfaceMap::Material => self.material.as_ref(),
            SurfaceMap::Weather => self.weather.as_ref(),
            SurfaceMap::Emissive => self.emissive.as_ref(),
        }
    }
}

/// One of a [`LitSprite`]'s maps, on a child of it. The child has a `Sprite` or a
/// mesh, so a query for a game's own sprites can leave these out:
/// `Without<LitSpriteMap>`.
#[cfg_attr(docsrs, doc(cfg(feature = "sprites")))]
#[derive(Component, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct LitSpriteMap(pub SurfaceMap);

/// A normal or material map, turned as it's drawn: see `lit_sprite.wesl`.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct TurnedMap {
    /// The part to draw, in texels: its least corner, then its size, or 0
    /// for all of it.
    #[uniform(0)]
    region: Vec4,
    /// 0 for normals, 1 for material.
    #[uniform(0)]
    kind: u32,
    #[texture(1)]
    #[sampler(2)]
    texture: Handle<Image>,
}

impl Material2d for TurnedMap {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        // The shader keeps texels at least half covered, whole.
        AlphaMode2d::Mask(0.5)
    }
}

/// The mesh and materials sprites share.
#[derive(Default)]
struct Shared {
    /// A unit square, scaled to each sprite.
    square: Option<Handle<Mesh>>,
    /// By image, kind and region. Ids, so each lasts only as long as a
    /// sprite uses it.
    materials: HashMap<(AssetId<Image>, u32, [u32; 4]), AssetId<TurnedMap>>,
}

impl Shared {
    fn square(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.square
            .get_or_insert_with(|| meshes.add(Rectangle::from_size(Vec2::ONE)))
            .clone()
    }

    fn material(
        &mut self,
        materials: &mut Assets<TurnedMap>,
        texture: &Handle<Image>,
        kind: u32,
        region: Option<Rect>,
    ) -> Handle<TurnedMap> {
        let region = region.map_or(Vec4::ZERO, |r| {
            Vec4::new(r.min.x, r.min.y, r.width(), r.height())
        });
        let key = (texture.id(), kind, region.to_array().map(f32::to_bits));
        if let Some(&id) = self.materials.get(&key)
            && let Some(material) = materials.get_strong_handle(id)
        {
            return material;
        }
        self.materials.retain(|_, id| materials.contains(*id));
        let material = materials.add(TurnedMap {
            region,
            kind,
            texture: texture.clone(),
        });
        self.materials.insert(key, material.id());
        material
    }
}

/// The part of its image `sprite` shows, in texels, or `None` for all of
/// it: worked out as Bevy does to draw it.
fn region(sprite: &Sprite, layouts: &Assets<TextureAtlasLayout>) -> Option<Rect> {
    let atlas = sprite.texture_atlas.as_ref();
    let cell = atlas.and_then(|atlas| atlas.texture_rect(layouts));
    match (cell.map(|cell| cell.as_rect()), sprite.rect) {
        (Some(cell), Some(rect)) => Some(Rect {
            min: cell.min + rect.min,
            max: cell.min + rect.max,
        }),
        (cell, rect) => cell.or(rect),
    }
}

/// How big Bevy draws `sprite`, showing `region` of its image, or `None` while
/// that isn't loaded.
fn drawn_size(sprite: &Sprite, region: Option<Rect>, images: &Assets<Image>) -> Option<Vec2> {
    sprite
        .custom_size
        .or_else(|| region.map(|region| region.size()))
        // No region of an atlas means that its layout isn't loaded.
        .or_else(|| match sprite.texture_atlas {
            Some(_) => None,
            None => images.get(&sprite.image).map(Image::size_f32),
        })
}

/// What [`update_maps`] remembers.
#[derive(Default)]
struct Known {
    shared: Shared,
    /// The layers for sprites that don't say.
    layers: LightSurfaces,
    /// Sprites whose size isn't known yet.
    unsized_sprites: EntityHashSet,
}

/// Gives [`LitSprite`]s their maps when they're new or have lost them, and
/// brings the maps up to date when the sprite changes, or what decides its size or layers does.
#[allow(clippy::too_many_arguments)]
fn update_maps(
    mut commands: Commands,
    sprites: Query<(
        Entity,
        Ref<LitSprite>,
        Option<Ref<Sprite>>,
        Option<Ref<Anchor>>,
        Option<Ref<Children>>,
    )>,
    mut childless: RemovedComponents<Children>,
    maps: Query<&LitSpriteMap>,
    cameras: Query<&LightSurfaces>,
    layouts: Res<Assets<TextureAtlasLayout>>,
    images: Res<Assets<Image>>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TurnedMap>>,
    mut known: Local<Known>,
) {
    let Known {
        shared,
        layers: shared_layers,
        unsized_sprites,
    } = &mut *known;
    let layers = LightSurfaces::all(cameras);
    let new_layers = *shared_layers != layers;
    *shared_layers = layers;
    let modified: HashSet<AssetId<Image>> = image_events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    let waiting = std::mem::take(unsized_sprites);
    let childless: EntityHashSet = childless.read().collect();
    for (entity, lit, sprite, anchor, children) in &sprites {
        let changed = lit.is_changed()
            || sprite.as_ref().is_some_and(|s| {
                s.is_changed() || (s.texture_atlas.is_some() && layouts.is_changed())
            })
            || anchor.as_ref().is_some_and(|a| a.is_changed())
            || (new_layers && lit.layers.is_none())
            || waiting.contains(&entity)
            // It may have lost its maps.
            || children.as_ref().is_some_and(|c| c.is_changed())
            || childless.contains(&entity)
            // Its size may have changed.
            || (!modified.is_empty()
                && lit.size.is_none()
                && sprite
                    .as_ref()
                    .is_some_and(|s| s.custom_size.is_none() && modified.contains(&s.image.id())));
        if !changed {
            continue;
        }
        let sprite = sprite.as_deref();
        let region = sprite.and_then(|s| region(s, &layouts));
        let (flip_x, flip_y) = sprite.map_or((false, false), |s| (s.flip_x, s.flip_y));
        let alpha = sprite.map_or(1.0, |s| s.color.alpha());
        let anchor = anchor.map_or(Anchor::CENTER, |a| *a);
        let size = lit.size.or_else(|| drawn_size(sprite?, region, &images));
        if size.is_none() && sprite.is_some() {
            unsized_sprites.insert(entity);
        }
        let layers = lit.layers.as_ref().unwrap_or(shared_layers);

        for map in SurfaceMap::ALL {
            let child = children
                .iter()
                .flat_map(|children| children.iter())
                .find(|&child| maps.get(child).is_ok_and(|m| m.0 == map));
            let (Some(size), Some(layers), Some(image)) =
                (size, map.layers(layers), lit.image(map))
            else {
                if let Some(child) = child {
                    commands.entity(child).despawn();
                }
                continue;
            };
            let mut child = match child {
                Some(child) => commands.entity(child),
                None => commands.spawn((LitSpriteMap(map), ChildOf(entity))),
            };
            child.insert(layers.clone());
            let kind = match map {
                SurfaceMap::Normals => 0,
                SurfaceMap::Material => 1,
                SurfaceMap::Weather | SurfaceMap::Emissive => {
                    child.insert((
                        Sprite {
                            image: image.clone(),
                            color: Color::WHITE.with_alpha(alpha),
                            flip_x,
                            flip_y,
                            custom_size: Some(size),
                            rect: region,
                            ..default()
                        },
                        anchor,
                    ));
                    continue;
                }
            };
            // Mirroring the square mirrors the directions on it too.
            let mirror = Vec2::new(
                if flip_x { -1.0 } else { 1.0 },
                if flip_y { -1.0 } else { 1.0 },
            );
            child.insert((
                Mesh2d(shared.square(&mut meshes)),
                MeshMaterial2d(shared.material(&mut materials, image, kind, region)),
                Transform::from_translation((-anchor.as_vec() * size).extend(0.0))
                    .with_scale((mirror * size).extend(1.0)),
                if alpha < 0.5 {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                },
            ));
        }
    }
}

/// Takes the maps off sprites that are no longer lit.
fn remove_maps(
    mut commands: Commands,
    mut removed: RemovedComponents<LitSprite>,
    unlit: Query<&Children, Without<LitSprite>>,
    maps: Query<(), With<LitSpriteMap>>,
) {
    for entity in removed.read() {
        for &child in unlit.get(entity).into_iter().flatten() {
            if maps.contains(child) {
                commands.entity(child).despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::visibility::RenderLayers;

    use super::*;

    /// An app with only what maps need, and no GPU.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<TurnedMap>()
            .init_asset::<TextureAtlasLayout>()
            .add_systems(
                PostUpdate,
                (remove_maps, update_maps).before(TransformSystems::Propagate),
            );
        app
    }

    fn image(app: &mut App) -> Handle<Image> {
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default())
    }

    /// A sprite with a normal and an emissive map.
    fn lit(app: &mut App) -> LitSprite {
        LitSprite {
            size: Some(Vec2::new(20.0, 10.0)),
            normals: Some(image(app)),
            emissive: Some(image(app)),
            layers: Some(layers(1, 2)),
            ..default()
        }
    }

    fn layers(normals: usize, emissive: usize) -> LightSurfaces {
        LightSurfaces {
            normals: Some(RenderLayers::layer(normals)),
            emissive: Some(RenderLayers::layer(emissive)),
            ..default()
        }
    }

    /// The child of `sprite` that draws `map`.
    fn child(app: &App, sprite: Entity, map: SurfaceMap) -> Option<Entity> {
        let children = app.world().get::<Children>(sprite)?;
        let mut found = children
            .iter()
            .filter(|&c| app.world().get::<LitSpriteMap>(c).unwrap().0 == map);
        let first = found.next();
        assert_eq!(found.next(), None, "two maps of a kind");
        first
    }

    /// A sprite that loses its maps gets them back, and keeps its other children.
    #[test]
    fn maps_lost_are_made_again() {
        let mut app = app();
        let lit = lit(&mut app);
        let sprite = app.world_mut().spawn(lit).id();
        app.update();
        let has = |app: &App| {
            [SurfaceMap::Normals, SurfaceMap::Emissive].map(|map| child(app, sprite, map).is_some())
        };
        assert_eq!(has(&app), [true; 2]);
        app.world_mut().entity_mut(sprite).despawn_children();
        app.update();
        app.update();
        assert_eq!(has(&app), [true; 2]);
        let normals = child(&app, sprite, SurfaceMap::Normals).unwrap();
        app.world_mut().despawn(normals);
        app.update();
        app.update();
        assert_eq!(has(&app), [true; 2]);
    }

    fn material(app: &App, sprite: Entity) -> TurnedMap {
        let child = child(app, sprite, SurfaceMap::Normals).unwrap();
        let handle = app.world().get::<MeshMaterial2d<TurnedMap>>(child);
        let materials = app.world().resource::<Assets<TurnedMap>>();
        materials.get(&handle.unwrap().0).unwrap().clone()
    }

    #[test]
    fn maps_start_where_their_sprite_is() {
        let mut app = app();
        let lit = lit(&mut app);
        let at = Vec3::new(500.0, 300.0, 2.0);
        let sprite = app
            .world_mut()
            .spawn((lit, Transform::from_translation(at)))
            .id();
        app.update();
        for map in [SurfaceMap::Normals, SurfaceMap::Emissive] {
            let child = child(&app, sprite, map).unwrap();
            let transform = app.world().get::<GlobalTransform>(child).unwrap();
            assert_eq!(transform.translation(), at, "{map:?}");
        }
    }

    #[test]
    fn maps_change_with_the_lit_sprite() {
        let mut app = app();
        let lit = lit(&mut app);
        let sprite = app.world_mut().spawn(lit).id();
        app.update();
        let first = child(&app, sprite, SurfaceMap::Normals);

        let other = image(&mut app);
        let mut lit = app.world_mut().get_mut::<LitSprite>(sprite).unwrap();
        lit.normals = Some(other.clone());
        lit.weather = Some(other.clone());
        lit.layers.as_mut().unwrap().weather = Some(RenderLayers::layer(3));
        lit.emissive = None;
        lit.size = Some(Vec2::splat(40.0));
        app.update();
        assert_eq!(child(&app, sprite, SurfaceMap::Normals), first);
        assert_eq!(material(&app, sprite).texture, other);
        assert!(child(&app, sprite, SurfaceMap::Weather).is_some());
        assert!(child(&app, sprite, SurfaceMap::Emissive).is_none());
        let transform = app.world().get::<Transform>(first.unwrap()).unwrap();
        assert_eq!(transform.scale, Vec3::new(40.0, 40.0, 1.0));

        app.world_mut().entity_mut(sprite).remove::<LitSprite>();
        app.update();
        assert!(app.world().get::<Children>(sprite).is_none());
    }

    #[test]
    fn maps_follow_the_sprite() {
        let mut app = app();
        let lit = lit(&mut app);
        let cells = TextureAtlasLayout::from_grid(UVec2::new(8, 4), 3, 1, None, None);
        let layout = app
            .world_mut()
            .resource_mut::<Assets<TextureAtlasLayout>>()
            .add(cells);
        let atlas = TextureAtlas { layout, index: 1 };
        let bundle = (lit, Sprite::from_atlas_image(default(), atlas));
        let sprite = app.world_mut().spawn(bundle).id();
        app.update();
        let normals = child(&app, sprite, SurfaceMap::Normals).unwrap();
        let emissive = child(&app, sprite, SurfaceMap::Emissive).unwrap();
        assert_eq!(material(&app, sprite).region, Vec4::new(8.0, 0.0, 8.0, 4.0));

        let mut changing = app.world_mut().get_mut::<Sprite>(sprite).unwrap();
        changing.texture_atlas.as_mut().unwrap().index = 2;
        changing.rect = Some(Rect::new(1.0, 2.0, 4.0, 4.0));
        changing.flip_x = true;
        changing.color = Color::WHITE.with_alpha(0.25);
        app.world_mut()
            .entity_mut(sprite)
            .insert(Anchor::BOTTOM_LEFT);
        app.update();
        assert_eq!(
            material(&app, sprite).region,
            Vec4::new(17.0, 2.0, 3.0, 2.0)
        );
        let transform = app.world().get::<Transform>(normals).unwrap();
        assert_eq!(transform.scale, Vec3::new(-20.0, 10.0, 1.0));
        assert_eq!(transform.translation, Vec3::new(10.0, 5.0, 0.0));
        let visible = app.world().get::<Visibility>(normals).unwrap();
        assert_eq!(*visible, Visibility::Hidden);
        let glow = app.world().get::<Sprite>(emissive).unwrap();
        assert_eq!(glow.rect, Some(Rect::new(17.0, 2.0, 20.0, 4.0)));
        assert!(glow.flip_x);
        assert_eq!(glow.color.alpha(), 0.25);
        let anchor = app.world().get::<Anchor>(emissive).unwrap();
        assert_eq!(*anchor, Anchor::BOTTOM_LEFT);
    }

    /// How big `sprite`'s normal and emissive maps are drawn, if they are.
    fn sizes(app: &App, sprite: Entity) -> [Option<Vec2>; 2] {
        let world = app.world();
        let normals = child(app, sprite, SurfaceMap::Normals);
        let emissive = child(app, sprite, SurfaceMap::Emissive);
        [
            normals.map(|c| world.get::<Transform>(c).unwrap().scale.truncate()),
            emissive.map(|c| world.get::<Sprite>(c).unwrap().custom_size.unwrap()),
        ]
    }

    /// With no size of their own, maps are as big as Bevy draws the sprite,
    /// from when that's known, and stay so.
    #[test]
    fn maps_are_as_big_as_their_sprite() {
        let sized = |x: u32, y: u32| {
            let mut image = Image::default();
            image.texture_descriptor.size.width = x;
            image.texture_descriptor.size.height = y;
            image
        };
        let both = |x: f32, y: f32| [Some(Vec2::new(x, y)); 2];
        let mut app = app();
        let lit = LitSprite {
            size: None,
            ..lit(&mut app)
        };
        // An image that hasn't loaded yet.
        let handle = app.world().resource::<Assets<Image>>().reserve_handle();
        let sprite = Sprite::from_image(handle.clone());
        let sprite = app.world_mut().spawn((lit.clone(), sprite)).id();
        app.update();
        app.update();
        assert_eq!(sizes(&app, sprite), [None; 2]);
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        images.insert(&handle, sized(30, 12)).unwrap();
        app.update();
        assert_eq!(sizes(&app, sprite), both(30.0, 12.0));

        // Another in its place, as when its file changes: heard of a frame on.
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        images.insert(&handle, sized(50, 40)).unwrap();
        app.update();
        app.update();
        assert_eq!(sizes(&app, sprite), both(50.0, 40.0));

        let change = |app: &mut App, change: fn(&mut Sprite)| {
            change(&mut app.world_mut().get_mut::<Sprite>(sprite).unwrap());
            app.update();
            sizes(app, sprite)
        };
        let part = change(&mut app, |s| s.rect = Some(Rect::new(1.0, 2.0, 9.0, 5.0)));
        assert_eq!(part, both(8.0, 3.0));
        let custom = change(&mut app, |s| s.custom_size = Some(Vec2::new(7.0, 6.0)));
        assert_eq!(custom, both(7.0, 6.0));
        app.world_mut().get_mut::<LitSprite>(sprite).unwrap().size = Some(Vec2::splat(3.0));
        app.update();
        assert_eq!(sizes(&app, sprite), both(3.0, 3.0));

        // With no sprite, there's nothing to go by.
        let alone = app.world_mut().spawn(lit).id();
        app.update();
        assert_eq!(sizes(&app, alone), [None; 2]);
    }

    /// With no layers of their own, maps go on those that cameras draw them
    /// from, as cameras come, change and go.
    #[test]
    fn maps_go_on_the_cameras_layers() {
        let mut app = app();
        let lit = LitSprite {
            layers: None,
            ..lit(&mut app)
        };
        let sprite = app.world_mut().spawn(lit).id();
        let drawn = |app: &mut App| {
            app.update();
            [SurfaceMap::Normals, SurfaceMap::Emissive].map(|map| {
                let child = child(app, sprite, map)?;
                app.world().get::<RenderLayers>(child).cloned()
            })
        };
        assert_eq!(drawn(&mut app), [None, None]);
        let camera = app.world_mut().spawn(layers(1, 2)).id();
        let [one, two, three] = [1, 2, 3].map(|layer| Some(RenderLayers::layer(layer)));
        assert_eq!(drawn(&mut app), [one.clone(), two.clone()]);

        // Another camera with layers of its own for one of them.
        let other = app.world_mut().spawn(LightSurfaces {
            emissive: three.clone(),
            ..default()
        });
        let other = other.id();
        let either = Some(RenderLayers::from_layers(&[2, 3]));
        assert_eq!(drawn(&mut app), [one, either]);

        app.world_mut().despawn(camera);
        assert_eq!(drawn(&mut app), [None, three]);
        app.world_mut().entity_mut(other).insert(layers(4, 5));
        let [four, five] = [4, 5].map(|layer| Some(RenderLayers::layer(layer)));
        assert_eq!(drawn(&mut app), [four, five]);
    }

    /// Sprites with the same map draw it with one material, dropped with the
    /// last of them.
    #[test]
    fn sprites_share_materials() {
        let mut app = app();
        let lit = lit(&mut app);
        let count = |app: &App| app.world().resource::<Assets<TurnedMap>>().len();
        let spawn = |app: &mut App| {
            let sprite = app.world_mut().spawn(lit.clone()).id();
            app.update();
            sprite
        };
        let sprites = [spawn(&mut app), spawn(&mut app)];
        assert_eq!(count(&app), 1);
        app.world_mut().despawn(sprites[0]);
        app.update();
        app.update();
        assert_eq!(count(&app), 1);
        app.world_mut().despawn(sprites[1]);
        app.update();
        app.update();
        assert_eq!(count(&app), 0);
        let again = spawn(&mut app);
        assert_eq!(count(&app), 1);
        assert!(material(&app, again).texture.is_strong());
    }
}
