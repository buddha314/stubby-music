# Engine updates: Bevy, avian and Jackdaw as one set

*Shared by every game made from the template (VerdantAI/us-outpost-31), like the
tools it describes. Change it there and copy it out with
`tools/update_engine_tools.sh`.*

A game made from the template runs on three things that must move together:

- **Bevy**, from its git `main` branch;
- **avian** physics (plus its helpers), which has **no release for Bevy main**, so
  it comes from generated forks under buddha314;
- **Jackdaw**, the editor and its runtime, from our fork `buddha314/jackdaw`.

They are pinned as one set, recorded in `compatibility.json`. **Never change one of
them alone.** A Bevy that avian cannot build against leaves a game without physics,
and two Bevys in one graph do not link.

```
Bevy main ──▶ avian forks ──▶ buddha314/jackdaw main ──▶ this game
             (the ceiling)   (its Cargo.lock = the     (compatibility.json,
                              one Bevy revision)        Cargo.lock, jackdaw.toml)
```

The Jackdaw fork decides the Bevy revision, and it never pins past the newest
commit the avian forks build against (the **avian ceiling**). The full process for
moving that pin lives in the Jackdaw checkout: `docs/upgrading-bevy.md`. This game
only follows it.

## The files

| File | What it holds | Who writes it |
| --- | --- | --- |
| `compatibility.json` | Jackdaw fork revision, its Bevy source and revision, Rust | `sync` |
| `Cargo.toml` `[workspace.dependencies]` | Bevy (git main), avian3d, `jackdaw_*` at the fork `rev` | `sync` rewrites the `rev` |
| `Cargo.toml` `[patch.crates-io]` | the avian forks this game uses | by hand, from `tools/bevy_main_forks.py patch` |
| `Cargo.lock` | the exact Bevy, fork and Jackdaw commits | `sync` |
| `jackdaw.toml` `[jackdaw]` | the editor's version and `bevy_rev` | `sync` |
| `rust-toolchain.toml` | Jackdaw's compiler | `sync` |
| `bevy_main_forks.json` | which crates are forked, from which release (`base`) | by hand, **identical in every game** |

`tools/check_engine_pins.py` fails if any of these disagree. CI runs it, and every
`tools/jackdaw.sh` command runs it first.

## Everyday commands

```bash
tools/jackdaw.sh open      # the shared editor (../jackdaw) on this project
tools/jackdaw.sh build     # jd build: the game, plus the component schema the editor reads
tools/jackdaw.sh smoke     # one bounded 20 s Play; passes when Play reaches `running` with no panic
tools/jackdaw.sh check     # pins + shared checkout agree (changes nothing)
tools/ci_local.sh          # everything, before pushing
```

The shared editor lives in one checkout beside the games (`../jackdaw`, or
`$JACKDAW_SOURCE`) and serves every game. Never install a per-game editor.

## Following a Jackdaw/Bevy move: `tools/jackdaw.sh sync`

Run it when the Jackdaw fork has moved (or to pull upstream Jackdaw in), with the
editor closed and this repo clean:

1. **Upstream, avian first.** It merges new upstream Jackdaw (jbuehler23, read-only)
   into the fork through a PR on buddha314. If upstream moved Bevy, it first probes
   that commit against this game's avian forks (`scripts/bevy_ceiling.py probe` in
   the Jackdaw checkout). If they don't build there, it stops and merges nothing.
2. It fast-forwards the shared checkout to the fork's `main`.
3. It regenerates the avian forks (`tools/bevy_main_forks.py ensure`). That is a no-op
   unless `bevy_main_forks.json` changed.
4. It re-pins this game: every file in the table above.
5. It verifies the pins, builds the `jackdaw.toml` package, checks every workspace
   target, then rebuilds the shared editor (`prepare`).

**If the game stops compiling**, Bevy changed an API. Bevy's migration guides say
exactly what changed:

```bash
B=~/.cache/bevy-ceiling/bevy.git      # created by bevy_ceiling.py
git -C $B diff --name-only --diff-filter=A <old rev> <new rev> -- _release-content/migration-guides
git -C $B show <new rev>:_release-content/migration-guides/<file>.md
```

Port the game on a branch and rerun `sync`; the rerun is cheap. The sync prints a
rollback command if you'd rather back out.

**Then verify, in proportion:** `tools/ci_local.sh` (the template's includes a
headless physics test: a dropped cube must come to rest), then `tools/jackdaw.sh
build` and one `tools/jackdaw.sh smoke`. Commit the pins and any port on a branch, and open a PR.

## Asking how far Bevy can go: `tools/jackdaw.sh ceiling`

This bisects Bevy main for the newest commit at which this game's avian forks still
compile, and names the commit and crate that break past it. It takes minutes and
changes nothing. Use it before asking for a Jackdaw re-pin, or to check whether
upstream avian or parry has caught up. Moving the Jackdaw fork itself is done in the
Jackdaw checkout (its `docs/upgrading-bevy.md`), never from a game.

## The Bevy-main forks

`bevy_main_forks.json` lists the crates with no Bevy-main release: avian and its
helpers, the character controller, and the networking stack. For each one,
`tools/bevy_main_forks.py ensure` takes the published release (`base`), points its
Bevy dependencies at Bevy's git main in one generated commit, and **force-pushes**
the fork's `bevy-main` branch. Those branches are **shared by every buddha314 game**
(stubby-music, this template, every game made from it).

- **Keep every game's `bevy_main_forks.json` identical.** `ensure` refuses to
  replace a branch that was generated from a different `base`, because that means
  two games disagree, and one would silently change the other's physics. To move
  every game to a new release on purpose, update the JSON in all of them and run
  `ensure --rebase-shared` once.
- **Patch only what the game uses.** `[patch.crates-io]` lists the forks in this
  game's graph. An unused patch makes Cargo warn on every command (the template
  leaves out `bevy_mod_outline`).
- **One avian.** The game takes `avian3d` from the workspace. Jackdaw's own Physics
  module (`jackdaw.toml` `[modules]`) depends on buddha314/avian's `jackdaw-module`
  branch, a second avian, so the pin check fails while `Cargo.lock` holds two. Keep the
  module off in a game that uses avian itself.
- **A fork that needs a real code change** (a port when Bevy moves glam, a bug fix)
  is done once, for every game, on the fork's `bevy-main-base` branch: see *Our forks*
  below. Never commit by hand on `bevy-main`; the next `ensure` replaces it.
- **A fork with no Bevy dependency** (`glamx`, forked only because parry needs it on
  Bevy's glam) has nothing to generate. Mark it `"generated": false`: its `bevy-main` is
  pushed by hand, `base` is that branch's commit, and `ensure` only checks they agree.
- **Several crates from one repository** (lightyear's 21) are one entry each, with
  the same `fork`, `upstream` and `base`. `ensure` builds each repository once and
  refuses entries that disagree. They are separate entries only so that `patch`
  prints a line for each crate.
- **An optional dependency still counts.** Cargo locks every optional dependency of
  the crates in the graph, compiled or not, and the pin check wants one Bevy in
  `Cargo.lock`. A crate on released Bevy that only appears that way still needs its
  fork and patch line (`avian2d`, `leafwing-input-manager`).
- **Adding a dependency can move Bevy.** The game takes Bevy from git `main`, so
  when Cargo re-resolves (a new crate from the Jackdaw fork, say) it may lock a
  newer Bevy commit than the pin, which then needs a newer compiler. Put it back:
  `cargo update -p bevy@0.20.0-dev --precise <compatibility.json bevy rev>`.

## Our forks: fixes, and upstream releases

Like the Jackdaw fork (`buddha314/jackdaw`, which merges `jbuehler23/jackdaw`), every
forked crate has an upstream we only read and a fork we own. **We never file issues or
pull requests upstream, and never push there** (user, 2026-11-29): we fix things in our
forks. Each fork repository has:

| Where | What | Who writes it |
| --- | --- | --- |
| upstream (`origin` in the clone) | the crate's own repository | them; our clones cannot push to it |
| `buddha314/<repo>` `bevy-main-base` | the release we are on, plus **our commits** (ports, fixes) | us, by hand, reviewed |
| `buddha314/<repo>` `bevy-main` | `bevy-main-base` (or the release) + one generated commit pointing Bevy at git main | `ensure`, force-pushed |
| `bevy_main_forks.json` `base` | the commit `bevy-main` is generated from | us, identical in every game |
| `../forks/<repo>` | the local clone | `clones`, `status`, `ensure` |

**See where things stand** (read-only; fetches):

```bash
tools/bevy_main_forks.py status   # per fork: our release, the newest on crates.io,
                                  # our own commits, whether bevy-main is current
tools/bevy_main_forks.py clones   # just make/refresh the local clones
```

**Fix a bug in a fork** (lightyear's rollback fix, 2026-11-29, is the example):

1. In `../forks/<repo>`, work on `bevy-main-base` (create it from the release tag the
   first time: `git switch -c bevy-main-base <tag>`). A worktree keeps the clone free:
   `git worktree add ../<repo>-fix bevy-main-base`.
2. Make the fix with a test that fails without it. To build it against the games' pins,
   temporarily apply the generated manifest rewrite and the game's `[patch.crates-io]`
   (and its `rust-toolchain.toml` and `Cargo.lock`); commit only the fix.
3. Prove it in a game: point the game's `[patch.crates-io]` lines for that repository at
   the worktree (`path = ...`), and run the game's tests, with any workaround removed.
4. Push `bevy-main-base` to the fork, set that fork's `base` to the new commit in
   **every** game's `bevy_main_forks.json`, and run `ensure --rebase-shared` once.
5. In each game: `cargo update -p <crate>` for that repository's crates, check
   `Cargo.lock` moved nothing else (`Adding a dependency can move Bevy` above), remove
   the game's workaround, and run its tests.

**Move a fork to a new upstream release** (when `status` reports one and we want it):

1. Check the release builds at our Bevy pin before deciding: Bevy main moves faster
   than releases, and a release on a newer Bevy may need porting.
2. With our own commits: rebase them onto the new release tag
   (`git rebase --onto <new tag> <old tag> bevy-main-base`), keep only what upstream
   does not now do itself, and push. Without: the new tag is the base.
3. Update `version` and `base` in every game's JSON, `ensure --rebase-shared`, then
   each game re-pins and runs its tests, as above.

## Game-specific steps: `tools/game_hooks.sh`

The tools are identical in every game, so a game's own steps go in an optional
`tools/game_hooks.sh`, which `tools/jackdaw.sh` sources. It may define
`game_env` (run before anything builds or runs the game, e.g. exporting a native
SDK's path), `game_prepare` (in `prepare`, before the editor build, e.g.
generating assets) and `game_ready` (in `open`; return non-zero to force a
`prepare`). A game without special steps needs no hooks file.

## Updating the tools themselves

Improve the tools in the template, then run `tools/update_engine_tools.sh` in each
game. It copies the shared files unchanged, never touches `game_hooks.sh`, and
runs the pin-check tests against the game. Never edit a shared tool in one game
only.

## Working on the editor and the game together: `link`

`tools/jackdaw.sh link` points the game's `jackdaw_*` crates at the shared checkout
(an untracked `.cargo/config.toml`), so an unpushed Jackdaw fix can be tried in the
game. `tools/jackdaw.sh unlink` returns to the pin. The pin check fails while
linked, so a linked lockfile cannot be committed by accident.

## Rules

- Never push to jbuehler23 (Jackdaw or avian), by any route. All publication goes to
  buddha314 (forks) or this game's own remote.
- Never pin a game to a Bevy the Jackdaw fork has not pinned, and never edit the
  `bevy` / `avian3d` / `jackdaw_*` lines in a member crate: members inherit them
  from the workspace (`*.workspace = true`).
- We are prototyping. Verify enough to be sure and no more: `ci_local.sh`, one
  `build`, one `smoke`. Do not run Bevy's or Jackdaw's full suites for a game sync.
