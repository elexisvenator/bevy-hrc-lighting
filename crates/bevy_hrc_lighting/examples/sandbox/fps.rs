//! The panel's graph of the frame rate.
//!
//! It always starts at 0 and reaches 60 or more, so a low rate looks low and
//! small wobbles look small. The line is drawn into an image a few times a
//! second.

use std::collections::VecDeque;

use bevy::asset::RenderAssetUsages;
use bevy::feathers::display::label_small;
use bevy::feathers::theme::ThemeTextColor;
use bevy::feathers::tokens;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// How far back it goes, in seconds.
pub const SPAN: f64 = 10.0;
/// Each point is the mean rate over about this long, in seconds: short enough
/// for a single slow frame to show.
const STEP: f64 = 0.05;
/// The least its top can be, in frames a second.
const LEAST_TOP: f32 = 60.0;
/// The plot's height, the line's width and the height of the axis's labels,
/// in logical pixels.
const HEIGHT: f32 = 56.0;
const LINE_WIDTH: f32 = 2.0;
const LABEL: f32 = 14.0;
/// In sRGB.
const LINE: Vec3 = Vec3::new(0.224, 0.529, 0.898);
const GRID: Vec3 = Vec3::new(0.275, 0.278, 0.302);

pub struct FpsGraphPlugin;

impl Plugin for FpsGraphPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rates>()
            .add_systems(Update, (record, draw).chain());
    }
}

/// The frame rate lately.
#[derive(Resource, Default)]
struct Rates {
    /// When, in seconds, and how many frames a second, oldest first.
    points: VecDeque<(f64, f32)>,
    /// Since the last of them.
    frames: u32,
    elapsed: f64,
}

/// Where the line is drawn.
#[derive(Component, Default, Clone)]
struct Plot;

/// A label on the axis, this much of the way up it.
#[derive(Component, Default, Clone, Copy)]
struct Tick(f32);

pub fn graph() -> impl Scene {
    let tick = |up: f32| {
        let tick = Tick(up);
        bsn_list! {
            Node { height: px(LABEL), align_items: AlignItems::Center }
            Children [ tick @label_small("") ThemeTextColor(tokens::TEXT_DIM) ]
        }
    };
    let (top, middle, bottom) = (tick(1.0), tick(0.5), tick(0.0));
    bsn! {
        Node {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            column_gap: px(6),
        }
        Children [
            Node {
                width: px(28),
                height: px(HEIGHT + LABEL),
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                justify_content: JustifyContent::SpaceBetween,
            }
            Children [ {top} -- {middle} -- {bottom} ]
            --
            Plot
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                height: px(HEIGHT),
                margin: UiRect::vertical(px(LABEL / 2.0)),
            }
        ]
    }
}

fn record(time: Res<Time<Real>>, mut rates: ResMut<Rates>) {
    let rates = rates.bypass_change_detection();
    rates.frames += 1;
    rates.elapsed += time.delta_secs_f64();
    if rates.elapsed < STEP {
        return;
    }
    let now = time.elapsed_secs_f64();
    let rate = (f64::from(rates.frames) / rates.elapsed) as f32;
    rates.points.push_back((now, rate));
    // One from before the span stays, for the line to come in from.
    while rates.points.get(1).is_some_and(|p| p.0 < now - SPAN) {
        rates.points.pop_front();
    }
    (rates.frames, rates.elapsed) = (0, 0.0);
}

/// The top of an axis that `peak` fits under: round, and round when halved.
fn axis_top(peak: f32) -> f32 {
    let peak = peak.max(LEAST_TOP);
    let round = [10, 12, 16, 20, 30, 40, 50, 60, 80];
    (0..5)
        .flat_map(|zeros| round.map(|n| (n * 10_i32.pow(zeros)) as f32))
        .find(|&top| top >= peak)
        .unwrap_or(peak)
}

/// Draws the graph when there's a new point.
fn draw(
    rates: Res<Rates>,
    mut plots: Query<(Entity, &ComputedNode, Option<&ImageNode>), With<Plot>>,
    mut ticks: Query<(&Tick, &mut Text)>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    mut drawn: Local<f64>,
) {
    let Some(&(now, _)) = rates.points.back() else {
        return;
    };
    // Nothing's there while the panel is hidden.
    let Ok((entity, node, shown)) = plots.single_mut() else {
        return;
    };
    let size = node.size().as_uvec2();
    if now == *drawn || size.min_element() == 0 {
        return;
    }
    *drawn = now;

    let peak = rates.points.iter().fold(0.0, |peak: f32, p| peak.max(p.1));
    let top = axis_top(peak);
    for (tick, mut text) in &mut ticks {
        text.set_if_neq(Text::new(format!("{:.0}", tick.0 * top)));
    }

    let width = LINE_WIDTH / node.inverse_scale_factor();
    // Room for half the line above the top and under 0.
    let (low, high) = (size.y as f32 - width / 2.0, width / 2.0);
    let points = rates.points.iter().map(|&(when, rate)| {
        let x = size.x as f32 * (1.0 - (now - when) / SPAN) as f32;
        Vec2::new(x, low + (high - low) * rate / top)
    });
    let data = plot(size, [low, (low + high) / 2.0, high], points, width);
    let extent = Extent3d {
        width: size.x,
        height: size.y,
        depth_or_array_layers: 1,
    };
    let image = Image::new(
        extent,
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    if let Some(shown) = shown {
        // Its handle is alive, so there's a place for it.
        let _ = images.insert(&shown.image, image);
    } else {
        commands.entity(entity).insert(ImageNode {
            image: images.add(image),
            // Doesn't set the node's size.
            image_mode: NodeImageMode::Stretch,
            ..default()
        });
    }
}

/// The pixels of lines across at the heights in `grid`, with one `width` wide
/// through `points` over them.
fn plot(size: UVec2, grid: [f32; 3], points: impl Iterator<Item = Vec2>, width: f32) -> Vec<u8> {
    let (w, h) = (size.x as usize, size.y as usize);
    // How much of each pixel the line covers.
    let mut cover = vec![0.0_f32; w * h];
    let reach = width / 2.0 + 0.5;
    let mut last = None;
    for to in points {
        let from = last.replace(to).unwrap_or(to);
        let along = to - from;
        let min = (from.min(to) - reach).max(Vec2::ZERO).as_uvec2();
        let max = (from.max(to) + reach).max(Vec2::ZERO).as_uvec2();
        for y in min.y as usize..(max.y as usize + 1).min(h) {
            for x in min.x as usize..(max.x as usize + 1).min(w) {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - from;
                let t = (p.dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let covered = (reach - p.distance(along * t)).clamp(0.0, 1.0);
                let pixel = &mut cover[y * w + x];
                *pixel = pixel.max(covered);
            }
        }
    }
    let on_grid = |y: usize| grid.iter().any(|&line| line as usize == y);
    let texel = |(i, covered): (usize, f32)| {
        let under = if on_grid(i / w) { 1.0 } else { 0.0 };
        let alpha = covered + under * (1.0 - covered);
        let colour = GRID.lerp(LINE, covered / alpha.max(1e-6));
        (255.0 * colour.extend(alpha))
            .round()
            .to_array()
            .map(|c| c as u8)
    };
    cover.into_iter().enumerate().flat_map(texel).collect()
}
