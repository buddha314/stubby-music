## Why

The user asked for the controller to work on every screen (2026-11-29). Stubby turned
its camera from a stick already, but no screen answered a controller, and its game keys
(interact E, build Q, inventory Tab) had no buttons, so a controller could not open them.

## What Changes

- Screens and menus by controller, as the template's add-gamepad-menus settled it, with
  Bevy's own directional navigation: every clickable widget carries `MenuControl`; the
  D-pad or left stick moves focus (outlined), A clicks the focused widget, B does what
  Escape does.
- In play: Start opens the pause menu (and closes it), View the inventory, X interacts,
  Y opens the build menu; sent as the keyboard keys, so every existing handler applies.
- Not covered: the machine rack (knobs and cables are dragged; its controller design is
  a separate change), text fields (Steam's on-screen keyboard on Steam Deck), and the
  HUD's key prompts, which still name keys.

## Capabilities

### Modified Capabilities
- `game-screens`

## Impact

`stubby_game::gamepad_ui` (new), `stubby_core::MenuControl`, the screens' button
spawns (menus, pause, crafting, storage, build).
