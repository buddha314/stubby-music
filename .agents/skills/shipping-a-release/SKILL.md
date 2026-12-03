---
name: shipping-a-release
description: "Builds the Linux (and, with an IPP-free Steam Audio, Windows) release folders with notices and licences, keeps their symbols for crash reports, and prepares a Steam build. Use when making a build for players, testers or Steam."
---

# Shipping a release

> **Stub**, from the template (us-outpost-31) on 2026-12-02; tighten it the first time it is used, and add evaluations (see *To do*).

## When
Any build that leaves the machine.

## Steps
1. `tools/ci_local.sh` (includes `cargo deny`).
2. `tools/build_release.sh linux`: `target/dist/linux/` with `stubby_jackdaw`, `assets/`, `libphonon.so`, `libsteam_api.so`, `licenses/` and `THIRD-PARTY-NOTICES.html` (cargo-about; install once: `cargo install cargo-about --locked --features cli`). The `shipping` profile takes about 15 minutes from cold.
3. Windows needs an IPP-free `phonon.dll`/`phonon.lib` (`STEAMAUDIO_WINDOWS_LIB_DIR`), which does not exist yet: stubby never ships Valve's prebuilt Steam Audio. Then `XWIN_ACCEPT_LICENSE=1` (the user accepts Microsoft's licence themselves) and `tools/build_release.sh windows`.
4. Run the folder's executable once on each OS, from outside the checkout (it must read `assets/` beside itself: `stubby_game::asset_root`).
5. Keep `target/dist/symbols/<os>/` for every build that leaves the machine (stripped executables ship; their symbols never do). Check once per build: run the shipped executable with `--crash-test` (point `XDG_DATA_HOME` at a scratch folder), then `tools/symbolize_crash.sh <the crash-*.txt it wrote>`.
6. Steam upload: not built yet.

## Pitfalls (seen in this project)
- Symbols are per build: a rebuild, even of the same commit, needs its own symbols to read its crash reports.
- Never accept a licence on the user's behalf.
- `licenses/steam-audio-THIRDPARTY.md` is Steam Audio's whole list, including back ends this build leaves out (IPP, Embree); a notice list for exactly the minimal configuration is still to do.
- Anything the game reads by `CARGO_MANIFEST_DIR` at run time breaks in a release: read it under `stubby_game::asset_root()` (tests and dev-only tools may keep the checkout path).

## Done when
Each dist folder runs from outside the checkout; `THIRD-PARTY-NOTICES.html` and `licenses/` are present; the symbols are kept.

## Files
- `tools/build_release.sh`, `tools/symbolize_crash.sh`
- `tools/build_steam_audio_sdk.sh`, `tools/steam-audio-sdk.lock`
- `deny.toml`, `about.toml`, `about.hbs`
- `crates/stubby_game/src/diagnostics.rs`

## To do
- [ ] An IPP-free Windows Steam Audio build.
- [ ] The steamcmd upload steps once they exist.
- [ ] Evaluations: a Linux build, a Windows build, a build with a new dependency licence.
