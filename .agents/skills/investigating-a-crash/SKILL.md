---
name: investigating-a-crash
description: "Investigates a player's crash or bug report from the game's crash report and log files: where they are, matching the build to a commit, symbolising a release's frames, and reproducing it. Use when a player reports a crash or sends a crash-*.txt or log file."
---

# Investigating a crash

> **Stub**, from the template (us-outpost-31) on 2026-12-02; tighten it the first time it is used, and add evaluations (see *To do*).

## When
Crash and bug reports.

## Steps
1. Ask for the files: `~/.local/share/com.github.buddha314.stubby-music/` (Linux, or under `$XDG_DATA_HOME`) or `%LocalAppData%\com.github.buddha314.stubby-music\` (Windows): `crashes/crash-*.txt` and the log it names under `logs/`.
2. `Build:` is `<version>-<commit>`: check out that commit to read the same code.
3. A release build's backtrace names nothing (it ships stripped): `tools/symbolize_crash.sh <crash-*.txt> [symbols]` reads its `Frame offsets` with the symbols kept for that very build (`target/dist/symbols/linux/stubby_jackdaw.debug`, or the copy kept with the release).
4. Read the panic, location and frames; the log's last lines show what the game was doing.
5. Reproduce, ideally as a test; fix; note the commit in the reply.

## Pitfalls (seen in this project)
- Nothing is sent automatically: the player must send the files.
- Symbols from another build, even of the same commit, give wrong lines.
- Development builds (`cargo run`, the editor's Play) carry full backtraces; only releases need symbolising.

## Done when
The reproduction fails before the fix and passes after.

## Files
- `crates/stubby_game/src/diagnostics.rs`
- `tools/symbolize_crash.sh`

## To do
- [ ] Evaluations: a panic in a system, a panic on a worker thread, a hang.
