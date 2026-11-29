## Why

Checked on hardware (2026-11-29, Xbox Elite 2): the controller moved the player, but
the buttons did not follow any known layout, the HUD and goals named keyboard keys
while the player was on the controller, and crouch stuck. The tools read raw keys, so
the controller could only reach them by pretending to type.

## What Changes

- **The tools are bevy_enhanced_input actions** (`stubby_core::tool`, bound in
  `stubby_player::tools`), as movement already was. Each has its key and a controller
  button in Satisfactory's layout: X interact, Y inventory, LB build, LT dismantle (held),
  RT place, RB scanner, D-pad up recorder, View recipe book, D-pad left/right time;
  A jump, B crouch, L3 sprint (movement), Menu pause. Handlers read
  `ButtonInput<Tool>` (`tools.just_pressed(Tool::Build)`) instead of keys.
- **Hints follow the device** with the template's `prompts.rs` (us-outpost-31
  add-input-prompts), copied whole into `stubby_ui`: the HUD's tool row, the interact
  keycap, every screen's close line, the craft bench, and goal text
  (`goals.json` names inputs as `{build}`) show keys on the keyboard and the
  controller's buttons on a controller, read from the actions' bindings.
- **Crouch no longer sticks** near an interaction marker: our bevy_ahoy fork's stand-up
  check ignores sensors, as movement does (bevy_ahoy `bevy-main-base` d978ea8).

## Capabilities

### Modified Capabilities
- `game-screens`: the controller reaches every tool; hints name its buttons.

## Impact

`stubby_core` (tool actions, layout), `stubby_player::tools` (new), every handler that
read a tool key, `stubby_ui::prompts` (from the template), HUD, screens, goals,
`gamepad_ui` (the key bridge removed: only Menu and screen navigation remain).
