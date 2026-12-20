# Jackdaw version policy

**Since 2026-11-03 the game follows Jackdaw main** (user direction: use the latest
features jbuehler23 publishes). The chain is Bevy main → jbuehler23/jackdaw main →
buddha314/jackdaw main → this game. `tools/jackdaw.sh sync` reconciles it end to end;
see AGENTS.md. Third-party crates without a Bevy-main release (Avian and its helpers)
are generated forks listed in `bevy_main_forks.json`. The earlier policy below
(follow dev/0.20, do not move to Bevy main) is superseded; dev/0.20 stays for rollback.

`compatibility.json` records the exact shared source commit, upstream base,
Jackdaw release, Bevy version/source and Rust toolchain. Both game entry points
share one root Cargo workspace, one Bevy declaration and one Cargo.lock. The
adapter package depends on `stubby_game` normally (it once compiled the game's source
as a module, which is why old prefabs said `stubby_jackdaw::desert::`). Domain/audio code
remains independent of the game engine.

The game builds from this repository alone: Jackdaw's crates are git dependencies on
the fork at the pinned `rev` (`use-jackdaw-git-dependencies`, 2026-11-15; before then
they were path dependencies into the sibling checkout, which let the build follow
whatever the checkout held). The shared editor checkout still lives beside the game
(or at `$JACKDAW_SOURCE`) and must equal the pin to launch. `tools/jackdaw.sh link` /
`unlink` switch the build to that checkout for unpushed editor work. Run
`tools/jackdaw.sh check` to detect source or version drift. Prepare builds matching
shared editor/CLI binaries and records their local hashes; managed launches check
that receipt. It refuses to rebuild an editor the user is running. No per-game
editor is installed.

## Updates

Use focused `fix/<issue>` branches for bug fixes and publish them only to buddha314. For
supported-line updates, fetch upstream/release-0.20 and merge it into a temporary
branch from origin/dev/0.20. Keep our PIE light-probe fix and its regression.
Preserve shared history: do not force-sync/reset away local changes or rebase
published integration branches. Main can track upstream/main independently.

**We are prototyping.** Use one relevant build or focused regression for a sync.
Do not run full upstream suites, documentation builds or doctests by default, and
do not install extra testing infrastructure merely to run them. One bounded
20-second smoke test is enough when graphics are affected. Stop once relevant
checks pass. Earlier broad test runs were stopped by the user; do not resume them.

Publish the supported fork commit first. Update the game's source/engine/compiler
record and lockfile together: `tools/jackdaw.sh sync` does this. Promote the shared checkout only when clean and
idle, then build the editor and CLI from that same source. Keep the prior tested
revision for rollback. Do not touch another agent's unsaved game scene. A source
pin must not be silently rewritten to whatever checkout happens to be present.

## References

- [GitHub fork synchronization](https://docs.github.com/en/pull-requests/how-tos/work-with-forks/syncing-a-fork)
- [Git topic and integration branches](https://git-scm.com/docs/gitworkflows)

Hard publication boundary: jbuehler23 is fetch/read-only. No pushes or PRs to that account; all publication goes only to buddha314.


## Promotion: orphan Assets row fix (2026-11-01)

Promoted fork `dev/0.20` to `3ca936dec8f09278598c8f9b128aea88cc3940fe`.
A deferred Project folder refresh could outlive its dock destination, leaving an
orphan UI root over the title/menu bar. Guard subtree creation at command execution
time, skipping retired destinations. Live BRP inspection confirmed the orphan;
removing that UI row restored the affected session's menu without scene edits.

One focused retired-panel regression passed. The editor executable built, and an
independent 20-second 60 Hz review reset the layout three times and opened Project:
the browser remained at the bottom and the menu visible. No relationship errors
or panics were logged. The watchdog ended the review at 20.023 seconds. The tested
executable was installed into the shared source's target/debug while the editor
was idle; no separate per-game editor was installed. Bevy and Rust pins are unchanged.

At the user's explicit direction, filed the general bug report with AI disclosure:
https://github.com/jbuehler23/jackdaw/issues/735 . No upstream PR or code push;
code publication remains limited to buddha314.


## Asset browser system promotion (2026-11-01)

User requested installation after stopping the editor. Select fork dev/0.20 at
ee0ea338e535dac9cd51b785868c95d534424eeb, incorporating the native-LOD thumbnail
layer/cache fix and the Gallery/List / whole-tile filename-hover enhancement.
Rebuild both jackdaw and jd in the shared /home/buddha/src/jackdaw checkout; the
existing ~/.cargo/bin symlinks continue to point at that checkout's target/debug.
Bevy 0.20.0 and Rust 1.99.0 stay unchanged. Update the local binary hash receipt
after the build and run the compatibility guard; do not repeat broad tests.
The feature already passed its focused regression and bounded UI reviews.

Promotion verification: the shared-source `cargo +1.99.0 build -p jackdaw -p jd
--locked --offline -j 4` passed. Both system symlinks resolve to the shared target;
`jackdaw --version` and `jd --version` report 0.20.1-rc.1 / Bevy 0.20. Actual source
HEAD is ee0ea338, the checkout is clean, binary hash receipts were refreshed, and
the promoted source/compiler/manifests/lock/binary guard passed. No graphical
relaunch or broad suite was needed after the already-validated feature review.
The live game checkout's tracked pin remains untouched; update it from main before
using its guarded launcher with the new system editor.

## Embedded Play speed fix promotion (2026-11-01)

*Replaced on 2026-11-06 by upstream's #788; see the sync below.*

User asked to fix embedded Play's frame rate in the fork. Select fork dev/0.20 at
f2a1cf207b14ec28116720f5dcb84faa44b86f13 (buddha314/jackdaw#4). The game-side PIE
link (`jackdaw_runtime` `stream_state`) reflect-serialized every streamed entity's
every component each frame, and `build_snapshot` walked the whole type registry per
entity; in the desert opening (~1,600 entities) that held Play to ~10 fps while the
standalone game ran at 60. Removing the frame readback changed nothing. The fix walks
each entity's own components and, after the initial snapshot, re-serializes only
entities changed since the last scan (Bevy change ticks), scanning at most every
50 ms. Measured in embedded Play: ~9-13 fps to ~35-46 fps; a 250 ms interval did not
raise it further (the rest is likely rendering at the stream size). Upstream has the
same per-frame scan; no upstream PR or push.

Promotion: the shared checkout was idle and clean; fast-forwarded to f2a1cf20,
rebuilt with `tools/jackdaw.sh prepare` (receipts refreshed) and the guard passed.

## Move to Jackdaw main (2026-11-03)

Fork main merged upstream main #736–#757 (buddha314/jackdaw#5); our dev/0.20 fixes were
ported to main (#6: embedded Play speed, asset list view, LOD thumbnails, retired dock
rows, read-only policy; the light-probe fix was already there). The shared checkout moved
from dev/0.20 (f2a1cf20) to main (4ff3eddc). Bevy main c9c397ba as Jackdaw locks it.
Avian 0.8 and its helpers built against Bevy main with only their manifests rewritten;
the game and adapter built without code changes. Rollback: shared checkout back to
dev/0.20 f2a1cf20 and revert the game PR.

## Sync with upstream main (2026-11-06)

Fork main moved to 3c891ed1, containing upstream ed63ef10; Bevy stays on c9c397ba. No upstream
issue or PR was filed: as of this date AGENTS.md forbids both. `tools/jackdaw.sh sync` stopped on
three conflicts in Play code, resolved by hand in buddha314/jackdaw#12:

- `crates/jackdaw_runtime/src/pie.rs`: took upstream's. Our only change there was #4 (embedded
  Play at 10 fps); upstream's #788 rewrites the same streaming with a per-frame budget.
- `crates/jackdaw_pie_protocol/src/snapshot.rs`: took upstream's side. Our light-probe skip
  stays, since `snapshot_columns` still calls `should_skip`.
- `editor/jackdaw_editor_core/src/pie_projection.rs`: kept both our brush face material fix
  (#8) and upstream's handle keeping.

Checked: the brush regression test, game, adapter and editor builds, prefab tests, CI, and one
20-second Play test. Not measured: Play's frame rate on the large scene without #4. To check a
merged runtime, build the game: `cargo check -p jackdaw_runtime --features pie` alone fails on
Bevy features the game turns on (`winit`, gizmos). Rollback: shared checkout to 706f2437 and
revert stubby-music#110.

## Bevy main c9c397ba → 526f9e40, the avian ceiling (2026-11-26)

Jackdaw's fork moved to Bevy `526f9e40` in buddha314/jackdaw#15 (merge `39af09e3`), which
also adds Jackdaw's `docs/upgrading-bevy.md` and `scripts/bevy_ceiling.py`. **Bevy upgrades
now start from avian:** the newest Bevy main commit that avian and its helpers build
against is the ceiling, and nothing pins past it. `526f9e40` is that ceiling today. Bevy's
glam 0.34 bump (`098a4bfb1`) breaks `glam_matrix_extras` and parry/glamx. To check this
game's forks against a Bevy commit, run
`scripts/bevy_ceiling.py probe <rev> --forks ../stubby-music/bevy_main_forks.json` from
the Jackdaw checkout.

`tools/jackdaw.sh sync` stopped once, as designed. The game used Bevy's renamed animation
graph: `AnimationGraph`, `AnimationGraphHandle` and `AnimationNodeIndex` are now
`BlendGraph`, `BlendGraphHandle` and `BlendNodeIndex` (bevy#26367), in
`stubby_world::prefab_presentation`, `stubby_game::glue` and the `prefab_runtime` test.
After the rename the sync completed. The buddha314 forks needed no change ("current"),
and upstream had no new commits to merge.

Checked: `cargo check --workspace --all-targets` with no warnings; `prefab_runtime` 2/2 and
`stubby_world` 33/33; one 20-second 60 Hz Play reached `running`, served and spawned the
scene, and logged no panics, errors or warnings. The first attempt only reached
`building`, because Play compiles the game when pre-build is off. Run
`tools/jackdaw.sh build` before the timed test after a re-pin. Rollback: shared checkout to
`b6e169ad` and revert this PR.

## Engine tools shared with the game template (2026-11-26)

The update mechanism now comes from the game template, VerdantAI/us-outpost-31, which
generalised it from this repository's scripts. `tools/jackdaw.sh`, `engine_sync.py` (was
`jackdaw_sync.py`), `check_engine_pins.py` + `test_engine_pins.py` (were
`check_jackdaw_versions.py` + `test_jackdaw_versions.py`), `bevy_main_forks.py`,
`timed_play.py`, `update_engine_tools.sh` and `docs/ENGINE-UPDATES.md` are byte-identical
copies. Improve them in the template and run `tools/update_engine_tools.sh` here. Never
edit them in this repository. This game's own steps moved into `tools/game_hooks.sh`:
`game_env` sets up Steam Audio, `game_prepare` exports the mudflat preview, and
`game_ready` makes `open` prepare first when the preview is missing.

What changed in behaviour:

- `sync` probes upstream's Bevy against our avian forks before merging upstream Jackdaw,
  and stops past the avian ceiling.
- `bevy_main_forks.py ensure` refuses to force-push over a fork branch generated from
  another `base`, which would mean another game's manifest disagrees.
  `bevy_main_forks.json` is now the template's file (same forks, generic comment).
- The pin check requires one avian in `Cargo.lock`, rather than forbidding Jackdaw's
  Physics module, which `add-prefab-colliders` may adopt once its avian is patched to ours.
- New commands: `tools/jackdaw.sh ceiling` and `tools/jackdaw.sh smoke` (a generic bounded
  Play). `jackdaw_timed_test.py` stays for this game's reviews.

Checked: a no-op `sync` end to end, with the hooks firing (Steam Audio, the mudflat
export); `tools/ci_local.sh` (cargo-deny, one Bevy, clippy, tests, `jd doctor`);
`jackdaw.sh build` (628 components); one 20 s Play via `jackdaw_timed_test.py --play`,
which reached `running` with no panics. Pins unchanged: Jackdaw `39af09e3`, Bevy
`526f9e40`.

## Bevy main's tip, `12d8cb54` (2026-12-19)

Jackdaw `39af09e3` → `0f887f57`, Bevy `526f9e40` → `12d8cb54`, Rust 1.99 → 1.100. The glam
0.34 wall is gone: `buddha314/glamx` is new, and `glam_matrix_extras`, `avian`,
`lightyear` and `bevy_mod_outline` carry ports on `bevy-main-base`. All our forks build at
Bevy's tip, so there is no avian ceiling below it today. Jackdaw's
`docs/upgrading-bevy.md` log has the details.

Ported here:

- glTF nodes and meshes are values in `Gltf`, linked by index
  (`stubby_jackdaw::model_part_bindings`), and so are named animations
  (`stubby_world::prefab_presentation`).
- Animated models are posed in the new `AnimationApply` schedule, before `PostUpdate`. Our
  posing and clock seeking moved there; left in `PostUpdate` they would lag a frame.
- Bevy picks an asset loader by file extension alone, so the recorder's `SampleLoader`
  now claims `.wav`. It can because the game has no `bevy_audio`.

Checked: `cargo check --workspace --all-targets`; `cargo test --workspace`. Six tests fail,
identically on `main` before this change: three in `stubby_game::resources`,
`the_whole_game_assembles`, `saved_prefabs_become_live_runtime_assets` (`city_agave`) and
`model_owned_lod_metadata_resolves_after_asset_moves` (the city kit has no `.glb.meta`).
`tools/ci_local.sh` passes, and one 20-second Play reached `running` with no panics.

Rust 1.100's cargo lays build folders out differently, so `steam_api_lib.rs` and
`build_release.sh` look for `libsteam_api.so` in both layouts. `serde_json` moved to
1.0.157 for three advisories (RUSTSEC-2026-0649, -0650, -0659).

Rollback: revert this PR and put the shared checkout back on `39af09e3`. The forks' old
commits are tagged `bevy-526f9e40`.
