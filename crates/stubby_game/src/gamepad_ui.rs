//! Screens and menus from a controller (add-gamepad-screens), the way the template's
//! add-gamepad-menus settled it, with Bevy's own pieces: `bevy_ui`'s automatic
//! directional navigation moves focus between [`MenuControl`]s by layout, and A clicks
//! the focused one, as Bevy's `directional_navigation` example does.
//!
//! With a screen open:
//! - D-pad or left stick: move focus (held: once, then repeating); with nothing focused,
//!   the first input focuses the screen's first control.
//! - A: click the focused control. B: what Escape does (steps back, closes the screen).
//!
//! In play, the game's keys have controller buttons, sent as the keyboard would send them
//! so every existing handler applies: Start opens the pause menu (and closes it), View
//! the inventory (Tab), X interacts (E), Y builds (Q). A jumps and B crouches, as before.
//! The machine rack (knobs and cables, dragged) is not covered yet.
use std::time::Duration;

use bevy::input::{
    ButtonState,
    keyboard::{Key, KeyboardInput},
};
use bevy::input_focus::{
    FocusCause, InputFocusVisible, directional_navigation::AutoNavigationConfig,
    directional_navigation::DirectionalNavigationPlugin,
};
use bevy::math::CompassOctant;
use bevy::picking::{
    backend::HitData,
    events::{Pointer, PointerClick},
    pointer::{Location, PointerButton, PointerId},
};
use bevy::prelude::*;
use bevy::ui::auto_directional_navigation::{AutoDirectionalNavigation, AutoDirectionalNavigator};
use bevy::window::PrimaryWindow;
use stubby_core::{MenuControl, Screen, ScreenMode};

/// Held direction: moves once, then repeats after this long...
pub const REPEAT_DELAY: f32 = 0.4;
/// ...every this long.
pub const REPEAT_EVERY: f32 = 0.15;
/// How far the left stick goes before it counts as a direction.
pub const STICK_THRESHOLD: f32 = 0.6;
/// The focused control's outline.
const FOCUS_OUTLINE: Color = Color::srgb(1.0, 0.72, 0.25);

pub struct GamepadUiPlugin;

impl Plugin for GamepadUiPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<DirectionalNavigationPlugin>() {
            app.add_plugins(DirectionalNavigationPlugin);
        }
        // Screens are rows and columns: a press moves within one, never diagonally.
        app.insert_resource(AutoNavigationConfig {
            min_alignment_factor: 0.5,
            ..default()
        })
        .init_resource::<HeldDirection>()
        .init_resource::<PendingKeys>()
        .add_systems(PostUpdate, navigable.after(bevy::ui::UiSystems::Layout))
        .add_systems(
            Update,
            (release_keys, play_buttons, navigate_screens, show_focus).chain(),
        );
    }
}

/// Every [`MenuControl`] takes part in navigation while it is laid out and shown.
#[allow(clippy::type_complexity)]
fn navigable(
    controls: Query<
        (
            Entity,
            &ComputedNode,
            &InheritedVisibility,
            Has<AutoDirectionalNavigation>,
        ),
        With<MenuControl>,
    >,
    mut commands: Commands,
) {
    for (control, node, shown, navigable) in &controls {
        let wanted = shown.get() && node.size().x > 0.0 && node.size().y > 0.0;
        if wanted && !navigable {
            commands
                .entity(control)
                .insert(AutoDirectionalNavigation::default());
        } else if !wanted && navigable {
            commands
                .entity(control)
                .remove::<AutoDirectionalNavigation>();
        }
    }
}

/// The direction held now, and when it next moves focus.
#[derive(Resource, Default)]
struct HeldDirection {
    held: Option<CompassOctant>,
    next_at: f32,
}

/// Keys pressed for the controller this frame, released next frame.
#[derive(Resource, Default)]
struct PendingKeys(Vec<(KeyCode, Key)>);

/// Whether a held direction moves focus now, given when it may next move; returns the
/// next time it may move.
pub fn repeat_due(first_press: bool, now: f32, next_at: f32) -> Option<f32> {
    if first_press {
        Some(now + REPEAT_DELAY)
    } else if now >= next_at {
        Some(now + REPEAT_EVERY)
    } else {
        None
    }
}

/// The control a screen's focus starts on: the first in reading order.
pub fn first_in_reading_order(
    controls: impl IntoIterator<Item = (Entity, Vec2)>,
) -> Option<Entity> {
    controls
        .into_iter()
        .min_by(|(_, a), (_, b)| {
            let row = |p: &Vec2| (p.y / 8.0).round();
            row(a).total_cmp(&row(b)).then(a.x.total_cmp(&b.x))
        })
        .map(|(entity, _)| entity)
}

/// The direction the D-pad or left stick points, if any.
fn held_direction(pads: &Query<&Gamepad>) -> Option<CompassOctant> {
    let mut dir = Vec2::ZERO;
    for pad in pads {
        dir += Vec2::new(
            pad.pressed(GamepadButton::DPadRight) as i8 as f32
                - pad.pressed(GamepadButton::DPadLeft) as i8 as f32,
            pad.pressed(GamepadButton::DPadUp) as i8 as f32
                - pad.pressed(GamepadButton::DPadDown) as i8 as f32,
        );
        let stick = Vec2::new(
            pad.get(GamepadAxis::LeftStickX).unwrap_or(0.0),
            pad.get(GamepadAxis::LeftStickY).unwrap_or(0.0),
        );
        if stick.length() > STICK_THRESHOLD {
            dir += if stick.x.abs() > stick.y.abs() {
                Vec2::new(stick.x.signum(), 0.0)
            } else {
                Vec2::new(0.0, stick.y.signum())
            };
        }
    }
    // Not f32::signum: it calls 0.0 positive (found in the template).
    let sign = |v: f32| (v > 0.0) as i8 as f32 - (v < 0.0) as i8 as f32;
    Dir2::from_xy(sign(dir.x), sign(dir.y))
        .ok()
        .map(CompassOctant::from)
}

fn key(code: KeyCode, key: Key) -> (KeyCode, Key) {
    (code, key)
}

/// Send `pending` keys' releases (pressed last frame).
fn release_keys(
    mut pending: ResMut<PendingKeys>,
    mut keyboard: MessageWriter<KeyboardInput>,
    windows: Query<Entity, With<PrimaryWindow>>,
) {
    let window = windows.single().unwrap_or(Entity::PLACEHOLDER);
    for (code, logical) in pending.0.drain(..) {
        keyboard.write(KeyboardInput {
            key_code: code,
            logical_key: logical,
            state: ButtonState::Released,
            text: None,
            repeat: false,
            window,
        });
    }
}

/// Press a key as the window would (released next frame).
fn press(
    pending: &mut PendingKeys,
    keyboard: &mut MessageWriter<KeyboardInput>,
    window: Entity,
    (code, logical): (KeyCode, Key),
) {
    keyboard.write(KeyboardInput {
        key_code: code,
        logical_key: logical.clone(),
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window,
    });
    pending.0.push((code, logical));
}

/// The game's keys from the controller: Start, View, and in play X and Y.
fn play_buttons(
    pads: Query<&Gamepad>,
    mut screens: ResMut<ScreenMode>,
    mut pending: ResMut<PendingKeys>,
    mut keyboard: MessageWriter<KeyboardInput>,
    windows: Query<Entity, With<PrimaryWindow>>,
) {
    let pressed = |button| pads.iter().any(|pad| pad.just_pressed(button));
    let window = windows.single().unwrap_or(Entity::PLACEHOLDER);
    let open = screens.open;
    if pressed(GamepadButton::Start) {
        match open {
            // In play, straight to the pause menu (Escape first frees the mouse).
            None => screens.open = Some(Screen::Pause),
            Some(Screen::Pause) => press(
                &mut pending,
                &mut keyboard,
                window,
                key(KeyCode::Escape, Key::Escape),
            ),
            _ => {}
        }
    }
    let in_play_or_inventory = matches!(open, None | Some(Screen::Inventory));
    if pressed(GamepadButton::Select) && in_play_or_inventory {
        press(
            &mut pending,
            &mut keyboard,
            window,
            key(stubby_core::INVENTORY, Key::Tab),
        );
    }
    if open.is_none() {
        if pressed(GamepadButton::West) {
            let e = Key::Character("e".into());
            press(
                &mut pending,
                &mut keyboard,
                window,
                key(stubby_core::INTERACT, e),
            );
        }
        if pressed(GamepadButton::North) {
            let q = Key::Character("q".into());
            press(
                &mut pending,
                &mut keyboard,
                window,
                key(stubby_core::BUILD, q),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn navigate_screens(
    pads: Query<&Gamepad>,
    screens: Res<ScreenMode>,
    mut held: ResMut<HeldDirection>,
    mut visible: ResMut<InputFocusVisible>,
    mut navigator: AutoDirectionalNavigator,
    controls: Query<(Entity, &UiGlobalTransform), With<AutoDirectionalNavigation>>,
    mut pending: ResMut<PendingKeys>,
    mut keyboard: MessageWriter<KeyboardInput>,
    windows: Query<Entity, With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    // A screen is open, and not the rack (dragged; not covered yet).
    let Some(open) = screens.open else {
        held.held = None;
        return;
    };
    if matches!(open, Screen::MachineConfiguration(_) | Screen::Loading) {
        return;
    }
    let pressed = |button| pads.iter().any(|pad| pad.just_pressed(button));
    let direction = held_direction(&pads);
    let confirm = pressed(GamepadButton::South);
    if direction.is_none() {
        held.held = None;
    }
    let window = windows.single().unwrap_or(Entity::PLACEHOLDER);
    if pressed(GamepadButton::East) {
        press(
            &mut pending,
            &mut keyboard,
            window,
            key(KeyCode::Escape, Key::Escape),
        );
        return;
    }
    if direction.is_none() && !confirm {
        return;
    }
    let now = time.elapsed_secs();
    let focused = navigator
        .input_focus()
        .filter(|entity| controls.contains(*entity));
    let Some(focused) = focused else {
        if let Some(first) =
            first_in_reading_order(controls.iter().map(|(e, at)| (e, at.translation)))
        {
            navigator
                .manual_directional_navigation
                .focus
                .set(first, FocusCause::Navigated);
            visible.0 = true;
            held.held = direction;
            held.next_at = now + REPEAT_DELAY;
        }
        return;
    };
    visible.0 = true;
    if confirm {
        click(&mut commands, focused);
        return;
    }
    let Some(direction) = direction else {
        return;
    };
    let Some(next) = repeat_due(held.held != Some(direction), now, held.next_at) else {
        return;
    };
    held.held = Some(direction);
    held.next_at = next;
    let _ = navigator.navigate(direction);
}

/// Click `entity` with the primary button, as the mouse would (Bevy's example).
fn click(commands: &mut Commands, entity: Entity) {
    commands.trigger(PointerClick {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::None {
                    width: 0,
                    height: 0,
                },
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData {
            camera: Entity::PLACEHOLDER,
            depth: 0.0,
            position: None,
            normal: None,
            extra: None,
        },
        count: 1,
        duration: Duration::from_secs_f32(0.1),
    });
}

/// Outline the focused control while the controller is navigating; the mouse moving hides
/// it again.
fn show_focus(
    focus: Res<bevy::input_focus::InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
    mut motion: MessageReader<bevy::input::mouse::MouseMotion>,
    outlined: Query<Entity, (With<MenuControl>, With<Outline>)>,
    mut commands: Commands,
) {
    if motion.read().any(|m| m.delta.length_squared() > 4.0) && visible.0 {
        visible.0 = false;
    }
    let target = focus.get().filter(|_| visible.0);
    for entity in &outlined {
        if Some(entity) != target {
            commands.entity(entity).remove::<Outline>();
        }
    }
    if let Some(target) = target
        && let Ok(mut entity) = commands.get_entity(target)
    {
        entity.try_insert(Outline::new(px(3), px(2), FOCUS_OUTLINE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_direction_moves_once_then_repeats() {
        assert_eq!(repeat_due(true, 10.0, 0.0), Some(10.0 + REPEAT_DELAY));
        assert_eq!(repeat_due(false, 10.2, 10.4), None);
        assert_eq!(repeat_due(false, 10.4, 10.4), Some(10.4 + REPEAT_EVERY));
    }

    #[test]
    fn focus_starts_top_left() {
        let e = |n| Entity::from_raw_u32(n).unwrap();
        assert_eq!(
            first_in_reading_order([
                (e(1), Vec2::new(300.0, 200.0)),
                (e(2), Vec2::new(100.0, 202.0)),
                (e(3), Vec2::new(500.0, 100.0)),
            ]),
            Some(e(3))
        );
        assert_eq!(
            first_in_reading_order([
                (e(1), Vec2::new(300.0, 200.0)),
                (e(2), Vec2::new(100.0, 202.0))
            ]),
            Some(e(2))
        );
    }
}
