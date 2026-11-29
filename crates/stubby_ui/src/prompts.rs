//! What to call the player's inputs, and which device they are using
//! (add-input-prompts). Copy this file whole into a game not made from the template
//! (stubby-music does); it needs Bevy and bevy_enhanced_input.
//!
//! - Keys are named as the player's keyboard layout types them, once seen ([`KeyNames`]);
//!   buttons as printed on the controller in use ([`ActivePad`], [`button_label`]).
//! - [`InputDevice`] is what the player touched last: keyboard and mouse, or a
//!   controller. Hints follow it.
//! - [`Prompts`] names an input for the device in use (`prompts.input(key, button)`);
//!   a [`Hint`] is text built from it, re-rendered when the device or names change:
//!   `Hint(|p| format!("{} Build", p.input(KeyCode::KeyQ, GamepadButton::LeftTrigger)))`.
//! - Better, name a bevy_enhanced_input action by what is bound to it
//!   (`app.prompt_action::<Build>()`, then `p.action::<Build>()`): the hint follows the
//!   bindings, so a rebind or a new layout can never leave it wrong.
//! - Text from data (a goal, a tutorial line) names actions with placeholders:
//!   `HintText("Press {build} to build.".into())` fills `{build}` from action `Build`'s
//!   bindings (a registered action's type name in snake case: `RecipeBook` is
//!   `{recipe_book}`).
use std::any::TypeId;
use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::{Action, Binding, Bindings, InputAction};

pub struct PromptsPlugin;

impl Plugin for PromptsPlugin {
    fn build(&self, app: &mut App) {
        init_resources(app);
        app.add_systems(
            PreUpdate,
            (learn_key_names, follow_active_pad, follow_input_device)
                .in_set(PromptsSystems)
                .after(bevy::input::InputSystems),
        )
        .add_systems(
            PostUpdate,
            (refresh_hints, refresh_hint_texts).before(bevy::ui::UiSystems::Prepare),
        );
    }
}

/// The resources [`Prompts`] reads, created once. A plugin whose systems name inputs
/// calls this, so they also run in an app without [`PromptsPlugin`] (a test): there,
/// hints name the keyboard, and an unregistered action `?`.
pub fn init_resources(app: &mut App) {
    app.init_resource::<KeyNames>()
        .init_resource::<ActivePad>()
        .init_resource::<InputDevice>()
        .init_resource::<ActionInputs>();
}

/// Following which device and controller the player is using, in `PreUpdate` after
/// Bevy's input systems. Something that presses inputs itself (a test, a replay) runs
/// before it.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PromptsSystems;

/// What is bound to each action hints name ([`PromptsAppExt::prompt_action`]).
#[derive(Resource, Default, Debug)]
pub struct ActionInputs {
    bound: HashMap<TypeId, BoundInputs>,
    /// Placeholder names (`build`) of the registered actions.
    names: HashMap<String, TypeId>,
}

/// `RecipeBook` (or `game::tool::RecipeBook`) as a placeholder: `recipe_book`.
pub fn placeholder_name(type_name: &str) -> String {
    let bare = type_name.rsplit("::").next().unwrap_or(type_name);
    let mut out = String::new();
    for (i, c) in bare.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// An action's first key, mouse button and gamepad button, in binding order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundInputs {
    pub key: Option<KeyCode>,
    pub mouse: Option<MouseButton>,
    pub button: Option<GamepadButton>,
}

pub trait PromptsAppExt {
    /// Let hints name action `A` by its bindings (`Prompts::action::<A>()`).
    fn prompt_action<A: InputAction>(&mut self) -> &mut Self;
}

impl PromptsAppExt for App {
    fn prompt_action<A: InputAction>(&mut self) -> &mut Self {
        self.init_resource::<ActionInputs>().add_systems(
            PreUpdate,
            record_bindings::<A>
                .in_set(PromptsSystems)
                .after(bevy::input::InputSystems),
        )
    }
}

/// Keep what is bound to `A` (the first of its actions with bindings: remote players'
/// copies have none).
fn record_bindings<A: InputAction>(
    actions: Query<&Bindings, With<Action<A>>>,
    bindings: Query<&Binding>,
    mut inputs: ResMut<ActionInputs>,
) {
    let mut found = BoundInputs::default();
    for list in &actions {
        for binding in list.iter().filter_map(|e| bindings.get(e).ok()) {
            match *binding {
                Binding::Keyboard { key, .. } => {
                    found.key.get_or_insert(key);
                }
                Binding::MouseButton { button, .. } => {
                    found.mouse.get_or_insert(button);
                }
                Binding::GamepadButton(button) => {
                    found.button.get_or_insert(button);
                }
                _ => {}
            }
        }
        if found != BoundInputs::default() {
            break;
        }
    }
    let id = TypeId::of::<A>();
    if inputs.bound.get(&id) != Some(&found) {
        inputs
            .names
            .insert(placeholder_name(std::any::type_name::<A>()), id);
        inputs.bound.insert(id, found);
    }
}

/// A mouse button as a hint names it.
pub fn mouse_name(button: MouseButton) -> String {
    match button {
        MouseButton::Left => "Click".into(),
        MouseButton::Right => "Right Click".into(),
        MouseButton::Middle => "Middle Click".into(),
        other => format!("{other:?}"),
    }
}

/// What the player is using: hints name its inputs.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputDevice {
    #[default]
    KeyboardMouse,
    Gamepad,
}

/// How far a stick moves before it counts as using the controller.
const STICK_USE: f32 = 0.5;

/// The device touched last becomes the one in use.
fn follow_input_device(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    pads: Query<&Gamepad>,
    mut device: ResMut<InputDevice>,
) {
    let moved = motion.read().any(|m| m.delta.length_squared() > 16.0);
    let pad_used = pads.iter().any(|pad| {
        pad.get_just_pressed().next().is_some()
            || pad.left_stick().length() > STICK_USE
            || pad.right_stick().length() > STICK_USE
    });
    let now = if pad_used {
        InputDevice::Gamepad
    } else if keys.get_just_pressed().next().is_some()
        || mouse.get_just_pressed().next().is_some()
        || moved
    {
        InputDevice::KeyboardMouse
    } else {
        return;
    };
    if *device != now {
        *device = now;
    }
}

/// Names the player's inputs for the device in use.
#[derive(SystemParam)]
pub struct Prompts<'w> {
    pub device: Res<'w, InputDevice>,
    pub names: Res<'w, KeyNames>,
    pub pad: Res<'w, ActivePad>,
    pub actions: Res<'w, ActionInputs>,
}

impl Prompts<'_> {
    /// Whether the player is on a controller.
    pub fn gamepad(&self) -> bool {
        *self.device == InputDevice::Gamepad
    }

    /// `key` on the keyboard, or `button` on the controller in use.
    pub fn input(&self, key: KeyCode, button: GamepadButton) -> String {
        if self.gamepad() {
            button_label(button, self.pad.0)
        } else {
            self.names.name(key)
        }
    }

    /// What is bound to action `A`, for the device in use: its gamepad button on a
    /// controller, else its key (or mouse button). `?` if `A` was never registered with
    /// [`PromptsAppExt::prompt_action`] or has nothing bound.
    pub fn action<A: InputAction>(&self) -> String {
        self.bound(TypeId::of::<A>())
    }

    fn bound(&self, id: TypeId) -> String {
        let Some(bound) = self.actions.bound.get(&id) else {
            return "?".into();
        };
        let button = bound.button.map(|b| self.button(b));
        let key = bound
            .key
            .map(|k| self.key(k))
            .or_else(|| bound.mouse.map(mouse_name));
        let (first, second) = if self.gamepad() {
            (button, key)
        } else {
            (key, button)
        };
        first.or(second).unwrap_or_else(|| "?".into())
    }

    /// `text` with each `{action}` placeholder replaced by what is bound to that action
    /// ([`Self::action`]); unknown placeholders are left as they are.
    pub fn fill(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find('}') {
                Some(close) => {
                    let name = &after[..close];
                    match self.actions.names.get(name) {
                        Some(id) => out.push_str(&self.bound(*id)),
                        None => out.push_str(&rest[open..open + close + 2]),
                    }
                    rest = &after[close + 1..];
                }
                None => {
                    out.push_str(&rest[open..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// A button by what is printed on the controller in use.
    pub fn button(&self, button: GamepadButton) -> String {
        button_label(button, self.pad.0)
    }

    /// A key by what the player's layout types.
    pub fn key(&self, key: KeyCode) -> String {
        self.names.name(key)
    }
}

/// Text that names inputs, kept right for the device in use: its `Text` is rebuilt
/// whenever the device, the controller or the key names change.
#[derive(Component, Clone, Copy)]
pub struct Hint(pub fn(&Prompts) -> String);

impl Default for Hint {
    fn default() -> Self {
        Self(|_| String::new())
    }
}

/// Text from data naming actions by placeholder (`Press {build}`): its `Text` is the
/// filled-in text, kept right like a [`Hint`]'s.
#[derive(Component, Clone, Default)]
pub struct HintText(pub String);

fn refresh_hint_texts(prompts: Prompts, mut hints: Query<(Ref<HintText>, &mut Text)>) {
    let all = prompts.device.is_changed()
        || prompts.pad.is_changed()
        || prompts.names.is_changed()
        || prompts.actions.is_changed();
    for (hint, mut text) in &mut hints {
        if !all && !hint.is_changed() {
            continue;
        }
        let shown = prompts.fill(&hint.0);
        if text.0 != shown {
            text.0 = shown;
        }
    }
}

fn refresh_hints(prompts: Prompts, mut hints: Query<(Ref<Hint>, &mut Text)>) {
    let all = prompts.device.is_changed()
        || prompts.pad.is_changed()
        || prompts.names.is_changed()
        || prompts.actions.is_changed();
    for (hint, mut text) in &mut hints {
        if !all && !hint.is_added() {
            continue;
        }
        let shown = (hint.0)(&prompts);
        if text.0 != shown {
            text.0 = shown;
        }
    }
}

/// What the player's keyboard layout calls each key seen so far: `Z` for the key at
/// W's place on AZERTY. Keys never pressed are named by position. Use it for in-game
/// prompts too.
#[derive(Resource, Default, Debug)]
pub struct KeyNames(HashMap<KeyCode, String>);

impl KeyNames {
    pub fn name(&self, key: KeyCode) -> String {
        self.0.get(&key).cloned().unwrap_or_else(|| key_name(key))
    }
}

/// The kind of controller last used (or connected), for button names
/// (`settings::button_label`) here and in in-game prompts.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivePad(pub GamepadFamily);

/// Remember what each pressed key types on this layout.
fn learn_key_names(mut input: MessageReader<KeyboardInput>, mut names: ResMut<KeyNames>) {
    for event in input.read() {
        if let Some(name) = layout_key_name(&event.logical_key)
            && names.0.get(&event.key_code) != Some(&name)
        {
            names.0.insert(event.key_code, name);
        }
    }
}

/// Follow the controller in use: the last one pressed, else any connected one.
fn follow_active_pad(gamepads: Query<&Gamepad>, mut active: ResMut<ActivePad>) {
    let pressed = gamepads
        .iter()
        .find(|pad| pad.get_just_pressed().next().is_some());
    let Some(pad) = pressed.or_else(|| {
        (active.0 == GamepadFamily::Generic)
            .then(|| gamepads.iter().next())
            .flatten()
    }) else {
        return;
    };
    let family = GamepadFamily::from_vendor(pad.vendor_id());
    if active.0 != family {
        active.0 = family;
    }
}

/// What a key types on this player's keyboard layout, when that differs by layout
/// (letters, digits, punctuation): `Some("Z")` for the key at W's place on AZERTY.
/// Named keys (Space, Shift, Escape) are the same everywhere: `None`.
pub fn layout_key_name(logical: &Key) -> Option<String> {
    match logical {
        Key::Character(text) if !text.trim().is_empty() => Some(text.to_uppercase()),
        _ => None,
    }
}

/// A key's name by physical position (US layout): `W`, `Space`, `Shift Left`. Prefer
/// what the player's layout calls it, when known ([`layout_key_name`]).
pub fn key_name(key: KeyCode) -> String {
    // Short where a keycap prints a symbol or an abbreviation.
    let short = match key {
        KeyCode::Escape => "Esc",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Backslash => "\\",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::Semicolon => ";",
        KeyCode::Quote => "'",
        KeyCode::Backquote => "`",
        _ => "",
    };
    if !short.is_empty() {
        return short.into();
    }
    let debug = format!("{key:?}");
    let bare = debug
        .strip_prefix("Key")
        .or_else(|| debug.strip_prefix("Digit"))
        .unwrap_or(&debug);
    spaced(bare)
}

/// Which kind of controller, so buttons can be called what is printed on them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GamepadFamily {
    #[default]
    Generic,
    Xbox,
    PlayStation,
    Nintendo,
}

impl GamepadFamily {
    /// From the controller's USB vendor id.
    pub fn from_vendor(vendor: Option<u16>) -> Self {
        match vendor {
            Some(0x045e) => Self::Xbox,
            Some(0x054c) => Self::PlayStation,
            Some(0x057e) => Self::Nintendo,
            _ => Self::Generic,
        }
    }
}

/// A gamepad button as printed on `family`'s controllers: `A`, `Cross`, `LB`, `R2`.
pub fn button_label(button: GamepadButton, family: GamepadFamily) -> String {
    use GamepadButton as B;
    use GamepadFamily as F;
    let printed = match (family, button) {
        (F::Xbox, B::South) => "A",
        (F::Xbox, B::East) => "B",
        (F::Xbox, B::West) => "X",
        (F::Xbox, B::North) => "Y",
        (F::Xbox, B::LeftTrigger) => "LB",
        (F::Xbox, B::RightTrigger) => "RB",
        (F::Xbox, B::LeftTrigger2) => "LT",
        (F::Xbox, B::RightTrigger2) => "RT",
        (F::Xbox, B::Select) => "View",
        (F::Xbox, B::Start) => "Menu",
        (F::PlayStation, B::South) => "Cross",
        (F::PlayStation, B::East) => "Circle",
        (F::PlayStation, B::West) => "Square",
        (F::PlayStation, B::North) => "Triangle",
        (F::PlayStation, B::LeftTrigger) => "L1",
        (F::PlayStation, B::RightTrigger) => "R1",
        (F::PlayStation, B::LeftTrigger2) => "L2",
        (F::PlayStation, B::RightTrigger2) => "R2",
        (F::PlayStation, B::Select) => "Create",
        (F::PlayStation, B::Start) => "Options",
        // Nintendo prints A on the east button and B on the south one.
        (F::Nintendo, B::South) => "B",
        (F::Nintendo, B::East) => "A",
        (F::Nintendo, B::West) => "Y",
        (F::Nintendo, B::North) => "X",
        (F::Nintendo, B::LeftTrigger) => "L",
        (F::Nintendo, B::RightTrigger) => "R",
        (F::Nintendo, B::LeftTrigger2) => "ZL",
        (F::Nintendo, B::RightTrigger2) => "ZR",
        (F::Nintendo, B::Select) => "-",
        (F::Nintendo, B::Start) => "+",
        _ => return button_name(button),
    };
    printed.into()
}

/// The colour a face button is printed in on `family`'s controllers, if any.
pub fn button_color(button: GamepadButton, family: GamepadFamily) -> Option<Color> {
    use GamepadButton as B;
    use GamepadFamily as F;
    let hex = match (family, button) {
        (F::Xbox, B::South) => "5db12f",
        (F::Xbox, B::East) => "e03c31",
        (F::Xbox, B::West) => "1f6fd1",
        (F::Xbox, B::North) => "f2b705",
        (F::PlayStation, B::South) => "7ca1e3",
        (F::PlayStation, B::East) => "e8636b",
        (F::PlayStation, B::West) => "d48ac6",
        (F::PlayStation, B::North) => "3fbf9f",
        _ => return None,
    };
    Srgba::hex(hex).ok().map(Color::from)
}

/// A gamepad button by position, for any controller: `South`, `D-pad up`, `Start`.
pub fn button_name(button: GamepadButton) -> String {
    let debug = format!("{button:?}");
    match debug.strip_prefix("DPad") {
        Some(direction) => format!("D-pad {}", direction.to_lowercase()),
        None => spaced(&debug),
    }
}

/// `ShiftLeft` -> `Shift Left`.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;
    use bevy_enhanced_input::prelude::BindingOf;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin, PromptsPlugin));
        app
    }

    fn build_hint(p: &Prompts) -> String {
        format!(
            "{} Build",
            p.input(KeyCode::KeyQ, GamepadButton::LeftTrigger)
        )
    }

    #[test]
    fn keys_are_named_as_printed_on_the_keycap() {
        assert_eq!(key_name(KeyCode::KeyQ), "Q");
        assert_eq!(key_name(KeyCode::Digit1), "1");
        assert_eq!(key_name(KeyCode::Escape), "Esc");
        assert_eq!(key_name(KeyCode::BracketLeft), "[");
        assert_eq!(key_name(KeyCode::ShiftLeft), "Shift Left");
    }

    #[derive(InputAction)]
    #[action_output(bool)]
    struct Build;

    /// An action's hint names what is bound to it, for the device in use, and follows a
    /// rebind.
    #[test]
    fn an_action_hint_names_its_bindings() {
        let mut app = app();
        app.prompt_action::<Build>();
        let action = app.world_mut().spawn(Action::<Build>::new()).id();
        app.world_mut()
            .spawn((BindingOf(action), Binding::from(KeyCode::KeyQ)));
        let pad = app
            .world_mut()
            .spawn((BindingOf(action), Binding::from(GamepadButton::LeftTrigger)))
            .id();
        let hint = app
            .world_mut()
            .spawn((Hint(|p| p.action::<Build>()), Text::default()))
            .id();
        let text = |app: &App| app.world().get::<Text>(hint).unwrap().0.clone();
        app.update();
        assert_eq!(text(&app), "Q");
        *app.world_mut().resource_mut::<InputDevice>() = InputDevice::Gamepad;
        app.world_mut().resource_mut::<ActivePad>().0 = GamepadFamily::Xbox;
        app.update();
        assert_eq!(text(&app), "LB");
        // Rebound to Y: the hint follows.
        app.world_mut()
            .entity_mut(pad)
            .insert(Binding::from(GamepadButton::North));
        app.update();
        assert_eq!(text(&app), "Y");
    }

    #[test]
    fn placeholders_name_actions_by_their_bindings() {
        assert_eq!(placeholder_name("game::tool::RecipeBook"), "recipe_book");
        let mut app = app();
        app.prompt_action::<Build>();
        let action = app.world_mut().spawn(Action::<Build>::new()).id();
        app.world_mut()
            .spawn((BindingOf(action), Binding::from(KeyCode::KeyQ)));
        app.world_mut()
            .spawn((BindingOf(action), Binding::from(GamepadButton::LeftTrigger)));
        let hint = app
            .world_mut()
            .spawn((
                HintText("Press {build}, not {nothing}".into()),
                Text::default(),
            ))
            .id();
        let text = |app: &App| app.world().get::<Text>(hint).unwrap().0.clone();
        app.update();
        assert_eq!(text(&app), "Press Q, not {nothing}");
        *app.world_mut().resource_mut::<InputDevice>() = InputDevice::Gamepad;
        app.world_mut().resource_mut::<ActivePad>().0 = GamepadFamily::Xbox;
        app.update();
        assert_eq!(text(&app), "Press LB, not {nothing}");
    }

    /// A hint names the key until a controller is used, then the controller's button,
    /// and the key again once the keyboard is touched.
    #[test]
    fn a_hint_follows_the_device_in_use() {
        let mut app = app();
        let hint = app
            .world_mut()
            .spawn((Hint(build_hint), Text::default()))
            .id();
        let text = |app: &App| app.world().get::<Text>(hint).unwrap().0.clone();
        app.update();
        assert_eq!(text(&app), "Q Build");

        // A controller (Xbox, by its USB vendor id) is used: its stick moves.
        let mut pad = Gamepad::default();
        pad.analog_mut().set(GamepadAxis::LeftStickX, 1.0);
        app.world_mut().spawn(pad);
        app.world_mut().resource_mut::<ActivePad>().0 = GamepadFamily::Xbox;
        app.update();
        assert_eq!(*app.world().resource::<InputDevice>(), InputDevice::Gamepad);
        assert_eq!(text(&app), "LB Build");

        // Back on the keyboard.
        let mut pads = app.world_mut().query::<&mut Gamepad>();
        for mut pad in pads.iter_mut(app.world_mut()) {
            pad.analog_mut().set(GamepadAxis::LeftStickX, 0.0);
        }
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyW,
            logical_key: Key::Character("w".into()),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<InputDevice>(),
            InputDevice::KeyboardMouse
        );
        assert_eq!(text(&app), "Q Build");
    }
}
