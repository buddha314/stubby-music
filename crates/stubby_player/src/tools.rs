//! The tools' inputs (add-input-prompts): one bevy_enhanced_input context, always on,
//! whose actions are bound to each tool's key and controller button
//! (`stubby_core::keys`, `stubby_core::pad`: Satisfactory's layout) and press and release
//! [`ButtonInput<Tool>`]. Screens and play read that, so the controller and the keyboard
//! reach every handler alike, and hints name the same bindings.
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;
use stubby_core::{keys, pad, tool, tool::Tool};

/// The context the tool actions belong to: one, local to this machine.
#[derive(Component, Default)]
pub struct ToolControls;

pub(crate) fn add(app: &mut App) {
    if !app.is_plugin_added::<EnhancedInputPlugin>() {
        app.add_plugins(EnhancedInputPlugin);
    }
    tool::add(app);
    app.add_input_context::<ToolControls>()
        .add_systems(Startup, spawn_tool_controls)
        .add_systems(
            PreUpdate,
            (
                feed::<tool::Interact>(Tool::Interact),
                feed::<tool::Inventory>(Tool::Inventory),
                feed::<tool::Build>(Tool::Build),
                feed::<tool::Dismantle>(Tool::Dismantle),
                feed::<tool::Place>(Tool::Place),
                feed::<tool::Flashlight>(Tool::Flashlight),
                feed::<tool::Recorder>(Tool::Recorder),
                feed::<tool::RecipeBook>(Tool::RecipeBook),
                feed::<tool::Slower>(Tool::Slower),
                feed::<tool::Faster>(Tool::Faster),
                feed::<tool::KeepCrafting>(Tool::KeepCrafting),
            )
                // The typed `Action<A>` is written in Apply, after Update.
                .after(EnhancedInputSystems::Apply),
        );
}

fn spawn_tool_controls(mut commands: Commands) {
    let context = commands
        .spawn((Name::new("Tool controls"), ToolControls))
        .id();
    let key = Binding::from;
    bind::<tool::Interact>(
        &mut commands,
        context,
        [key(keys::INTERACT), pad::INTERACT.into()],
    );
    bind::<tool::Inventory>(
        &mut commands,
        context,
        [key(keys::INVENTORY), pad::INVENTORY.into()],
    );
    bind::<tool::Build>(
        &mut commands,
        context,
        [key(keys::BUILD), pad::BUILD.into()],
    );
    bind::<tool::Dismantle>(
        &mut commands,
        context,
        [key(keys::DISMANTLE), pad::DISMANTLE.into()],
    );
    bind::<tool::Place>(
        &mut commands,
        context,
        [MouseButton::Left.into(), pad::PLACE.into()],
    );
    bind::<tool::Flashlight>(
        &mut commands,
        context,
        [key(keys::FLASHLIGHT), pad::FLASHLIGHT.into()],
    );
    bind::<tool::Recorder>(
        &mut commands,
        context,
        [key(keys::RECORDER), pad::RECORDER.into()],
    );
    bind::<tool::RecipeBook>(
        &mut commands,
        context,
        [key(keys::RECIPE_BOOK), pad::RECIPE_BOOK.into()],
    );
    bind::<tool::Slower>(
        &mut commands,
        context,
        [key(KeyCode::BracketLeft), pad::SLOWER.into()],
    );
    bind::<tool::Faster>(
        &mut commands,
        context,
        [key(KeyCode::BracketRight), pad::FASTER.into()],
    );
    bind::<tool::KeepCrafting>(
        &mut commands,
        context,
        [key(KeyCode::Space), pad::KEEP_CRAFTING.into()],
    );
}

/// Action `A` in `context`, bound to `inputs` (keyboard or mouse first: hints read the
/// first of each kind).
fn bind<A: InputAction>(commands: &mut Commands, context: Entity, inputs: [Binding; 2]) {
    let action = commands
        .spawn((ActionOf::<ToolControls>::new(context), Action::<A>::new()))
        .id();
    for binding in inputs {
        commands.spawn((BindingOf(action), binding));
    }
}

/// Press `tool` when action `A` starts and release it when it ends: only on those edges,
/// so a press from elsewhere (a test, a review driver) is left alone.
fn feed<A: InputAction<Output = bool>>(
    tool: Tool,
) -> impl FnMut(Query<&Action<A>, With<ActionOf<ToolControls>>>, ResMut<ButtonInput<Tool>>, Local<bool>)
{
    move |actions, mut tools, mut was| {
        let down = actions.iter().any(|action| **action);
        if down && !*was {
            tools.press(tool);
        } else if !down && *was {
            tools.release(tool);
        }
        *was = down;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::scene::ScenePlugin,
            bevy::input::InputPlugin,
        ));
        add(&mut app);
        app.finish(); // bevy_enhanced_input sets its contexts up here
        app.cleanup();
        app.update(); // spawn the bindings
        app
    }

    /// The controller reaches the tools through bevy_enhanced_input, in Satisfactory's
    /// layout: LB builds, as Q does; holding LT holds Dismantle down until let go.
    #[test]
    fn controller_buttons_press_the_tools() {
        let mut app = app();
        let tools = |app: &App| app.world().resource::<ButtonInput<Tool>>().clone();
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        let set = |app: &mut App, button: GamepadButton, down: bool| {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
            if down {
                pad.digital_mut().press(button);
            } else {
                pad.digital_mut().release(button);
            }
            pad.analog_mut().set(button, if down { 1.0 } else { 0.0 });
        };

        set(&mut app, pad::BUILD, true);
        app.update();
        assert!(tools(&app).pressed(Tool::Build), "LB builds");
        set(&mut app, pad::BUILD, false);
        app.update();
        assert!(!tools(&app).pressed(Tool::Build), "LB let go");

        set(&mut app, pad::DISMANTLE, true);
        for _ in 0..5 {
            app.update();
            assert!(tools(&app).pressed(Tool::Dismantle), "LT held");
        }
        set(&mut app, pad::DISMANTLE, false);
        app.update();
        assert!(!tools(&app).pressed(Tool::Dismantle), "LT let go");
        assert!(!tools(&app).pressed(Tool::Build), "LB let go");
    }

    /// The keyboard reaches the same tools: Q builds.
    #[test]
    fn keys_press_the_tools() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(keys::BUILD);
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<Tool>>()
                .pressed(Tool::Build)
        );
    }
}
