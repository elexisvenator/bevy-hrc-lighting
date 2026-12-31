//! The settings panel: a switch, menu or slider for every setting in
//! [`SECTIONS`], with what it does and its key shown beside it while the
//! mouse is over it.
//!
//! The controls only change [`Settings`]; [`show`] then sets every control
//! from them, so changes from the keyboard show in the panel too.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::feathers::constants::{fonts, size};
use bevy::feathers::containers::{pane_body, pane_header, subpane, subpane_body, subpane_header};
use bevy::feathers::controls::{
    FeathersButton, FeathersScrollbar, FeathersSelect, FeathersSlider, FeathersToggleSwitch,
    OptionIndex, list_rows_from_strings,
};
use bevy::feathers::dark_theme::create_dark_theme;
use bevy::feathers::display::{caption, label, label_dim};
use bevy::feathers::focus::FocusIndicator;
use bevy::feathers::font_styles::InheritableFont;
use bevy::feathers::theme::{ThemeBackgroundColor, ThemeBorderColor, UiTheme};
use bevy::feathers::{FeathersPlugins, tokens};
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::picking::PickingSystems;
use bevy::picking::cursor::EntityCursor;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::{Checked, Selected};
use bevy::ui_widgets::{
    Activate, Button, ControlOrientation, ScrollArea, SetSelected, SliderPrecision, SliderStep,
    SliderValue, ValueChange,
};
use bevy::window::SystemCursorIcon;
use bevy_hrc_lighting::{LightGrid, RadianceCascades2d};

use crate::UNITS_PER_METRE;
use crate::canvas::Canvas;
use crate::fps::{self, FpsGraphPlugin};
use crate::kinds::{self, FLOOR, KIND_COUNT, Kind};
use crate::options::Options;
use crate::settings::{self, BRUSH_KEYS, Control, SECTIONS, Setting, Settings};

/// The panel's width, in logical pixels.
const WIDTH: f32 = 316.0;
/// Its distance from the window's edges.
const MARGIN: f32 = 8.0;
/// How long the mouse rests on a setting before its description shows, in
/// seconds.
const HELP_DELAY: f32 = 0.25;
const HELP_WIDTH: f32 = 300.0;

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FeathersPlugins, FpsGraphPlugin))
            .insert_resource(UiTheme(create_dark_theme()))
            .init_resource::<PointerOnPanel>()
            .add_systems(Startup, spawn.after(crate::setup))
            // Before anything moves the view with the mouse.
            .add_systems(PreUpdate, track_pointer.after(PickingSystems::Last))
            .add_systems(
                Update,
                (
                    keys.before(settings::keys),
                    show.after(settings::keys),
                    help,
                    status,
                ),
            )
            .add_observer(on_switch)
            .add_observer(on_slide)
            .add_observer(on_choose)
            .add_observer(on_press);
    }
}

/// The panel, hidden to show only the picture.
#[derive(Component, Default, Clone)]
struct Panel;

/// The button that brings the panel back.
#[derive(Component, Default, Clone)]
struct OpenButton;

/// The line with the frame rate and grid size.
#[derive(Component, Default, Clone)]
struct Status;

/// The setting a control changes, by its place in [`SECTIONS`].
#[derive(Component, Default, Clone, Copy)]
struct Changes {
    section: usize,
    index: usize,
}

impl Changes {
    fn setting(self) -> &'static Setting {
        settings::setting(self.section, self.index)
    }
}

/// A palette button: picks what the brush paints.
#[derive(Component, Default, Clone, Copy)]
struct Paints(Kind);

/// What a button does.
#[derive(Component, Default, Clone, Copy, PartialEq, Eq)]
enum Does {
    #[default]
    Reset,
    Clear,
    Toggle,
}

/// What to say about something while the mouse is over it.
#[derive(Component, Default, Clone)]
struct Help {
    title: String,
    about: String,
    key: Option<String>,
}

#[derive(Component, Default, Clone)]
struct HelpBox;
#[derive(Component, Default, Clone)]
struct HelpTitle;
#[derive(Component, Default, Clone)]
struct HelpText;
#[derive(Component, Default, Clone)]
struct HelpKey;

/// Whether the mouse is using the panel, so it shouldn't paint or move the
/// view: over it, or dragging something that began on it.
#[derive(Resource, Default)]
pub struct PointerOnPanel(pub bool);

fn track_pointer(
    mouse: Res<ButtonInput<MouseButton>>,
    areas: Query<&Hovered, Or<(With<Panel>, With<OpenButton>)>>,
    mut on_panel: ResMut<PointerOnPanel>,
    mut dragging: Local<bool>,
) {
    let over = areas.iter().any(Hovered::get);
    let buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
    if mouse.any_just_pressed(buttons) {
        *dragging = over;
    } else if !mouse.any_pressed(buttons) {
        *dragging = false;
    }
    // A drag keeps to where it began, even across the panel's edge.
    let on = if mouse.any_pressed(buttons) {
        *dragging
    } else {
        over
    };
    if on_panel.0 != on {
        on_panel.0 = on;
    }
}

fn spawn(mut commands: Commands, options: Res<Options>, settings: Res<Settings>) {
    if options.hud {
        commands.spawn_scene_list(panel(&settings));
    }
}

fn panel(settings: &Settings) -> impl SceneList + use<> {
    let sections: Vec<Box<dyn SceneList>> =
        (0..SECTIONS.len()).map(|i| section(i, settings)).collect();
    bsn_list! {
        Panel
        Hovered
        TabGroup
        Node {
            position_type: PositionType::Absolute,
            left: px(MARGIN),
            top: px(MARGIN),
            width: px(WIDTH),
            max_height: percent(97),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
        }
        Children [
            @pane_header()
            Children [
                Status @label("Starting…")
                --
                @FeathersButton { @caption: bsn! { @caption("Hide") } }
                Does::Toggle
                Hovered
                Help {
                    title: "Hide the settings",
                    about: "Shows only the picture. The keys still work.",
                    key: {Some("Z".to_string())},
                }
            ]
            --
            Node {
                flex_shrink: 0.0,
                padding: UiRect { left: px(6), top: px(4), right: px(14), bottom: px(4) },
            }
            ThemeBackgroundColor(tokens::PANE_BODY_BG)
            Hovered
            Help {
                title: "Frame rate",
                about: {format!(
                    "Frames a second over the last {} seconds, now at the right. A dip is \
                     a slow frame. The scale starts at 0 and grows to fit.",
                    fps::SPAN,
                )},
            }
            Children [ @fps::graph() Node { flex_grow: 1.0 } ]
            --
            @pane_body()
            Node {
                // Shrinks to scroll when the window is short.
                min_height: px(0),
                padding: UiRect { left: px(6), top: px(6), bottom: px(6), right: px(14) },
            }
            Children [
                #scrolled
                ScrollArea
                Node {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    min_height: px(0),
                    overflow: Overflow::scroll_y(),
                }
                Children [ {sections} ]
                --
                @FeathersScrollbar {
                    @target: #scrolled,
                    @orientation: {ControlOrientation::Vertical},
                }
                Node {
                    position_type: PositionType::Absolute,
                    right: px(4),
                    top: px(6),
                    bottom: px(6),
                    width: px(6),
                }
            ]
        ]
        --
        // Brings the panel back.
        OpenButton
        Hovered
        Node {
            position_type: PositionType::Absolute,
            left: px(MARGIN),
            top: px(MARGIN),
            display: Display::None,
        }
        Children [
            @FeathersButton { @caption: bsn! { @caption("Settings") } }
            Does::Toggle
        ]
        --
        HelpBox
        Pickable::IGNORE
        Node {
            position_type: PositionType::Absolute,
            // Not a maximum: then its height is worked out as if each text
            // were one line.
            width: px(HELP_WIDTH),
            padding: UiRect::axes(px(12), px(10)),
            border: px(1),
            border_radius: BorderRadius::all(px(4)),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
        }
        Visibility::Hidden
        GlobalZIndex(90)
        ThemeBackgroundColor(tokens::MENU_BG)
        ThemeBorderColor(tokens::MENU_BORDER)
        Children [
            Pickable::IGNORE HelpTitle @label("")
            InheritableFont { font: fonts::BOLD, font_size: size::MEDIUM_FONT }
            --
            Pickable::IGNORE HelpText @label("")
            --
            Pickable::IGNORE HelpKey @label_dim("")
        ]
    }
}

fn section(index: usize, settings: &Settings) -> Box<dyn SceneList> {
    let section = &SECTIONS[index];
    let mut rows: Vec<Box<dyn SceneList>> = section
        .settings
        .iter()
        .enumerate()
        .filter(|(_, setting)| (setting.shown)(settings))
        .map(|(i, setting)| {
            row(
                Changes {
                    section: index,
                    index: i,
                },
                setting,
                settings,
            )
        })
        .collect();
    if section.name == "Paint" {
        rows.push(paint_buttons());
    }
    let name = section.name;
    bsn! {
        @subpane()
        Children [
            @subpane_header() Children [ @label(name) ]
            --
            @subpane_body() Children [ {rows} ]
        ]
    }
    .into()
}

/// A setting: its name and its control.
fn row(changes: Changes, setting: &'static Setting, settings: &Settings) -> Box<dyn SceneList> {
    let name = setting.name;
    let help = Help {
        title: name.into(),
        about: setting.about.into(),
        key: setting.keys.name().map(Into::into),
    };
    let control: Box<dyn SceneList> = match setting.control {
        Control::Switch { .. } => bsn! {
            @FeathersToggleSwitch
            AccessibleLabel(name)
            changes
        }
        .into(),
        Control::Choice { names, get, .. } => {
            let at = get(settings);
            bsn! {
                @FeathersSelect {
                    @options: {list_rows_from_strings(names, Some(at))},
                }
                Node { width: px(160) }
                changes
            }
            .into()
        }
        Control::Slider {
            min,
            max,
            step,
            decimals,
            ..
        } => bsn! {
            @FeathersSlider { @min: min, @max: max }
            Node { max_width: px(160) }
            SliderStep(step)
            SliderPrecision(decimals)
            AccessibleLabel(name)
            changes
        }
        .into(),
        Control::Palette => return palette(name),
    };
    bsn! {
        Node {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8),
            min_height: size::ROW_HEIGHT,
        }
        Hovered
        help
        Children [ @label(name) -- {control} ]
    }
    .into()
}

fn capitalised(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    first.to_uppercase() + rest
}

/// A coloured button for everything the brush paints.
fn palette(name: &'static str) -> Box<dyn SceneList> {
    let buttons: Vec<Box<dyn SceneList>> = (0..KIND_COUNT as Kind)
        // The eraser first.
        .map(|kind| {
            let info = kinds::info(kind);
            let key = BRUSH_KEYS
                .iter()
                .find(|(_, k, _)| *k == kind)
                .map(|(_, _, name)| (*name).to_string());
            let help = Help {
                title: capitalised(info.name),
                about: info.about.into(),
                key,
            };
            let colour = info.swatch();
            let name = info.name;
            let paints = Paints(kind);
            bsn! {
                Button
                Node {
                    width: px(26),
                    height: px(26),
                    border: px(2),
                    border_radius: BorderRadius::all(px(4)),
                }
                BackgroundColor(colour)
                BorderColor::all(Color::NONE)
                Hovered
                TabIndex(0)
                FocusIndicator
                EntityCursor::System(SystemCursorIcon::Pointer)
                AccessibleLabel(name)
                paints
                help
            }
            .into()
        })
        .collect();
    bsn! {
        Node {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
        }
        Children [
            @label(name)
            --
            Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(3),
                row_gap: px(3),
            }
            Children [ {buttons} ]
        ]
    }
    .into()
}

fn paint_buttons() -> Box<dyn SceneList> {
    bsn! {
        Node {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            column_gap: px(6),
        }
        Children [
            @FeathersButton { @caption: bsn! { @caption("Undo all painting") } }
            Node { flex_grow: 1.0 }
            Does::Reset
            Help {
                title: "Undo all painting",
                about: "Puts the scene back as it was.",
                key: {Some("R".to_string())},
            }
            --
            @FeathersButton { @caption: bsn! { @caption("Clear") } }
            Node { flex_grow: 1.0 }
            Does::Clear
            Help {
                title: "Clear",
                about: "Turns everything painted into empty floor. The lamps stay.",
                key: {Some("C".to_string())},
            }
        ]
    }
    .into()
}

fn on_switch(
    change: On<ValueChange<bool>>,
    controls: Query<&Changes>,
    mut settings: ResMut<Settings>,
) {
    if let Ok(changes) = controls.get(change.source)
        && let Control::Switch { set, .. } = changes.setting().control
    {
        set(&mut settings, change.value);
    }
}

fn on_slide(
    change: On<ValueChange<f32>>,
    controls: Query<&Changes>,
    mut settings: ResMut<Settings>,
) {
    if let Ok(changes) = controls.get(change.source)
        && let Control::Slider { set, .. } = changes.setting().control
    {
        set(&mut settings, change.value);
    }
}

/// A menu's choice, made by a click or by [`show`].
fn on_choose(
    change: On<ValueChange<Entity>>,
    controls: Query<&Changes>,
    places: Query<&OptionIndex>,
    mut settings: ResMut<Settings>,
) {
    if let Ok(changes) = controls.get(change.source)
        && let Ok(place) = places.get(change.value)
        && let Control::Choice { get, set, .. } = changes.setting().control
        // Choosing a scene resets its sky: not when it's only shown.
        && get(&settings) != place.0
    {
        set(&mut settings, place.0);
    }
}

fn on_press(
    press: On<Activate>,
    palette: Query<&Paints>,
    buttons: Query<&Does>,
    mut settings: ResMut<Settings>,
    mut canvas: ResMut<Canvas>,
    mut nodes: Query<(&mut Node, Has<OpenButton>), Or<(With<Panel>, With<OpenButton>)>>,
) {
    if let Ok(paints) = palette.get(press.entity) {
        settings.brush = paints.0;
    }
    match buttons.get(press.entity) {
        Ok(Does::Reset) => reset(&mut canvas),
        Ok(Does::Clear) => clear(&mut canvas),
        Ok(Does::Toggle) => toggle(&mut nodes),
        Err(_) => {}
    }
}

fn reset(canvas: &mut Canvas) {
    let scene = canvas.scene;
    canvas.load(scene);
}

fn clear(canvas: &mut Canvas) {
    canvas.kinds.fill(FLOOR);
    canvas.touch_all();
}

/// Hides the panel and shows the button that brings it back, or the other
/// way round.
fn toggle(nodes: &mut Query<(&mut Node, Has<OpenButton>), Or<(With<Panel>, With<OpenButton>)>>) {
    for (mut node, _) in nodes {
        node.display = match node.display {
            Display::None => Display::Flex,
            _ => Display::None,
        };
    }
}

/// The buttons' keys.
fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut canvas: ResMut<Canvas>,
    mut nodes: Query<(&mut Node, Has<OpenButton>), Or<(With<Panel>, With<OpenButton>)>>,
) {
    if input.just_pressed(KeyCode::KeyR) {
        reset(&mut canvas);
    }
    if input.just_pressed(KeyCode::KeyC) {
        clear(&mut canvas);
    }
    if input.just_pressed(KeyCode::KeyZ) {
        toggle(&mut nodes);
    }
}

/// Sets every control from the settings, when they've changed.
fn show(
    settings: Res<Settings>,
    controls: Query<(Entity, &Changes, Has<Checked>, Option<&SliderValue>)>,
    children: Query<&Children>,
    choices: Query<(&OptionIndex, Has<Selected>)>,
    mut palette: Query<(&Paints, &mut BorderColor)>,
    added: Query<(), Added<Changes>>,
    mut commands: Commands,
) {
    if !settings.is_changed() && added.is_empty() {
        return;
    }
    for (entity, changes, checked, slider) in &controls {
        match changes.setting().control {
            Control::Switch { get, .. } => match (get(&settings), checked) {
                (true, false) => {
                    commands.entity(entity).insert(Checked);
                }
                (false, true) => {
                    commands.entity(entity).remove::<Checked>();
                }
                _ => {}
            },
            Control::Slider { get, decimals, .. } => {
                // Rounded, or it would show every digit.
                let tens = 10f32.powi(decimals);
                let value = SliderValue((get(&settings) * tens).round() / tens);
                if slider != Some(&value) {
                    commands.entity(entity).insert(value);
                }
            }
            Control::Choice { get, .. } => {
                let want = get(&settings);
                let row = children.iter_descendants(entity).find(|&row| {
                    choices
                        .get(row)
                        .is_ok_and(|(place, selected)| place.0 == want && !selected)
                });
                if let Some(row) = row {
                    commands.trigger(SetSelected { entity, row });
                }
            }
            Control::Palette => {}
        }
    }
    for (paints, mut border) in &mut palette {
        let colour = if paints.0 == settings.brush {
            Color::WHITE
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.12)
        };
        border.set_if_neq(BorderColor::all(colour));
    }
}

/// Shows what the mouse is over is for, beside the panel.
fn help(
    time: Res<Time<Real>>,
    subjects: Query<(&Hovered, &Help, &ComputedNode, &UiGlobalTransform)>,
    window: Single<&Window>,
    mut help_box: Query<(&mut Node, &mut Visibility, &ComputedNode), With<HelpBox>>,
    mut title: Query<&mut Text, (With<HelpTitle>, Without<HelpText>, Without<HelpKey>)>,
    mut text: Query<&mut Text, (With<HelpText>, Without<HelpKey>)>,
    mut key: Query<(&mut Text, &mut Node), (With<HelpKey>, Without<HelpBox>)>,
    mut since: Local<Option<f32>>,
) {
    let (
        Ok((mut node, mut visibility, size)),
        Ok(mut title),
        Ok(mut text),
        Ok((mut key, mut key_node)),
    ) = (
        help_box.single_mut(),
        title.single_mut(),
        text.single_mut(),
        key.single_mut(),
    )
    else {
        return;
    };
    let over = subjects.iter().find(|(hovered, ..)| hovered.get());
    let Some((_, help, subject, at)) = over else {
        *since = None;
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    // Only the first waits: not going straight from one to the next.
    let now = time.elapsed_secs();
    if now - *since.get_or_insert(now) < HELP_DELAY {
        return;
    }
    title.set_if_neq(Text::new(help.title.clone()));
    let changed = text.set_if_neq(Text::new(help.about.clone()));
    let line = help.key.as_ref().map(|key| format!("Key: {key}"));
    key_node.display = if line.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    key.set_if_neq(Text::new(line.unwrap_or_default()));
    // Beside the panel, level with the setting; in a window too narrow for
    // that, over the panel, under the setting or else above it.
    let scale = subject.inverse_scale_factor();
    let subject = Rect::from_center_size(at.translation * scale, subject.size() * scale);
    let height = size.size().y * size.inverse_scale_factor();
    let lowest = window.height() - height - MARGIN;
    let beside = 2.0 * MARGIN + WIDTH;
    let (left, top) = if beside + HELP_WIDTH + MARGIN <= window.width() {
        (beside, subject.min.y.min(lowest))
    } else if subject.max.y + 4.0 <= lowest {
        (2.0 * MARGIN, subject.max.y + 4.0)
    } else {
        (2.0 * MARGIN, subject.min.y - height - 4.0)
    };
    let (left, top) = (px(left), px(top.max(MARGIN)));
    if (node.left, node.top) != (left, top) {
        (node.left, node.top) = (left, top);
    }
    // Its size is right a frame after its text.
    if !changed {
        visibility.set_if_neq(Visibility::Inherited);
    }
}

/// The frame rate and how much light is worked out, a few times a second.
fn status(
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    cameras: Query<&RadianceCascades2d>,
    grids: Query<&LightGrid>,
    mut text: Query<&mut Text, With<Status>>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    if now < *next {
        return;
    }
    let (Ok(camera), Ok(mut text)) = (cameras.single(), text.single_mut()) else {
        return;
    };
    let Ok(grid) = grids.get(camera.grid) else {
        return;
    };
    let Some(fps) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
    else {
        return;
    };
    *next = now + 0.25;
    text.0 = format!(
        "{fps:.0} fps   {}×{} light cells, {} m",
        grid.size.x,
        grid.size.y,
        grid.cell_size / UNITS_PER_METRE,
    );
}
