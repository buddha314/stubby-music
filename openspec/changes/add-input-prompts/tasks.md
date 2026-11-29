## 1. Tools as actions

- [x] 1.1 `stubby_core::tool` (`Tool`, one action each, `ButtonInput<Tool>`); `stubby_core::pad` layout
- [x] 1.2 `stubby_player::tools`: the context, bindings, feed after BEI's Apply; tests `controller_buttons_press_the_tools`, `keys_press_the_tools`
- [x] 1.3 Every handler, test and review driver reads or presses tools
- [x] 1.4 `gamepad_ui`: the key bridge removed (Menu and screen navigation remain)

## 2. Hints

- [x] 2.1 `stubby_ui::prompts` copied whole from the template; tools registered with `prompt_action`
- [x] 2.2 HUD tool row, interact keycap, screen close lines, craft bench, recorder refusal, goals (`{build}`, `{interact}`)
- [x] 2.3 Checked in the game with a simulated Xbox controller: keyboard names, then controller names; LB opens and B closes the build menu (hints stay on the controller); Y toggles the inventory; LT holds Dismantle

## 3. Crouch

- [x] 3.1 bevy_ahoy fork d978ea8 (stand-up ignores sensors); test `a_marker_at_head_height_does_not_keep_the_player_crouched`

## 4. Next

- [ ] 4.1 By hand on the Xbox Elite 2
