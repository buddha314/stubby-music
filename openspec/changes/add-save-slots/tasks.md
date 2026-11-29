## 1. Save slots

- [x] 1.1 (claimed: Claude) `stubby_game::saves`: the versioned save file, slots by name, the saves folder, newest save.
- [x] 1.2 (claimed: Claude) `--load=<slot>` in the game binary: the save's scene, seed and seeded layout, the loading screen held until the player is placed.
- [x] 1.3 (claimed: Claude) Main menu Continue (relaunch into the newest save); pause menu Save Game (`quicksave`).
- [x] 1.4 (claimed: Claude) Tests: a save round-trips and names its world; the shipped City save reads.

## 2. The City save

- [x] 2.1 (claimed: Claude) The neighbourhood scene and `assets/saves/city_neighbourhood.json`, generated with the district.
- [x] 2.2 (claimed: Claude) Walkable City shapes solid (stood on); the canal bed a floor.
- [x] 2.3 (claimed: Claude) Open the save in the game under the 20 s watchdog and look.

## 2b. On the template's save file

- [x] 2b.1 (claimed: Claude) `stubby_game::saves` is the template's module (us-outpost-31 `crates/game/src/saves.rs`), copied whole with only its *Glue* changed; stubby's state is three sections in `save_sections.rs` (`world`, `player`, `calendar`), restored once the world has stood 0.75 s. Saves in the first format convert on read (`read_first_saves`); the shipped City save and its generator write the new one. Checked in the game: the City, an old quicksave, and save-then-reload all open in place. 2026-11-29.

## 3. Later slices

- [ ] 3.1 Save laid streams, racks, goals and world time's checkpoints. (Inventory done: every player's pack, single player included, is a per-player section since 2026-11-29; see 3.3.)
- [x] 3.3 (claimed: Claude) Every player's own in a shared world (template `add-per-player-saves`): the host keeps each player's pack and place by key; a returning friend gets theirs, a newcomer starts fresh. Test `a_returning_friend_finds_their_pack_and_place`; checked with two UDP processes, the host reopening its save with `--load=quicksave --host`. 2026-11-29.
- [ ] 3.2 A load screen listing every save.
- [x] 3.4 (claimed: Claude) Main menu Host Saved Game / Host Saved Game on Steam: host the newest save (template `saves::OpenAs`). Checked by clicking it in the game: it relaunched with `--load=<newest> --host 5888`. 2026-11-29.
