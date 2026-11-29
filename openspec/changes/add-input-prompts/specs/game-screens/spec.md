## ADDED Requirements

### Requirement: The controller reaches every tool
Every tool SHALL be a bevy_enhanced_input action bound to its key and to a controller button, in Satisfactory's layout, and held tools SHALL stay held while the button is.

#### Scenario: Build from the controller
- **WHEN** the player presses LB in play
- **THEN** the build menu opens, as Q does

#### Scenario: Hold to dismantle
- **WHEN** the player holds LT
- **THEN** Dismantle stays pressed until LT is let go

### Requirement: Hints name the device in use
Every hint that names an input SHALL name the key on the keyboard and the controller's button on a controller, from the tool's bindings, and SHALL switch when the player switches device.

#### Scenario: The HUD on a controller
- **WHEN** the player moves an Xbox controller's stick
- **THEN** the tool row reads LB Build, D-pad up Recorder, RB Scanner, Y Inventory, View Recipes, and the goal reads "Press LB and build a campfire"

#### Scenario: Closing with B keeps the controller's hints
- **WHEN** the player closes the build menu with B
- **THEN** the hints still name the controller's buttons
