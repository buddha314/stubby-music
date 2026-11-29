## ADDED Requirements

### Requirement: Screens work from a controller
Every menu and every item screen (inventory, crafting, storage, build) SHALL be reachable and usable with a gamepad alone: Start, View, X and Y open the pause menu, inventory, a machine and the build menu; the D-pad or left stick moves a visible focus; A acts on the focused control; B goes back or closes the screen.

#### Scenario: Pause from a controller
- **WHEN** a player in play presses Start, then B
- **THEN** the pause menu opens, then closes and play resumes

#### Scenario: Build from a controller
- **WHEN** a player in play presses Y, moves right and presses A
- **THEN** the build menu opens with focus on a buildable, and A picks the focused one
