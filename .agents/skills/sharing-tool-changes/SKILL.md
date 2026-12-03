---
name: sharing-tool-changes
description: "Carries improvements to the shared engine tools from the us-outpost-31 template into each game (and back), keeping them byte-identical. Use when editing tools/jackdaw.sh, the pin checks, the fork generator or docs/ENGINE-UPDATES.md, in the template or in a game."
---

# Sharing tool changes

> **Stub.** Shared by every game on this stack (`tools/update_engine_tools.sh` copies it from the template): improve it in the template. Add evaluations (see *To do*).

## When
Any edit to a file in the shared list of `tools/update_engine_tools.sh`.

## Steps
1. Make the change in the template (VerdantAI/us-outpost-31), merged first.
2. In each game: `tools/update_engine_tools.sh`, review the diff, commit, PR (or a full `updating-from-the-template`). It copies from the template's merged `origin/main`, never its working tree, so merge first. `tools/update_engine_tools.sh --check` lists what differs without changing anything; `ci_local.sh` and `tools/jackdaw.sh open|prepare|check` run it, and in a terminal offer the update.
3. Game-specific steps go in that game's `tools/game_hooks.sh`, never in a shared file.

## Pitfalls (seen in this project)
- A shared file edited in a game is overwritten by the next update: move the change to the template. `--check` labels such files ("changed here since the last sync", "edited here, uncommitted") before you copy.
- Before 2026-12-03 the script copied the template's working tree, so an unmerged branch could leak into a game (stubby-music took us-outpost-31#41 before it merged).
- `bevy_main_forks.json` must match in every game.

## Done when
The shared files are byte-identical (`diff` against the template) and each game's `tools/ci_local.sh` passes.

## Files
- `tools/update_engine_tools.sh`
- `tools/game_hooks.sh`

## To do
- [ ] List the games built from the template and their paths.
- [x] The stack-level skills and `tools/check_skills.py` are in the shared list (2026-11-27).
