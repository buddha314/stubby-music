// Where Steam Audio's library is, for build scripts (`include!`d by stubby_audio,
// stubby_game and stubby_jackdaw). The library is built from pinned source by
// `tools/build_steam_audio_sdk.sh` into a per-user cache,
// `~/.cache/steam-audio-source/<commit>/` (or `$STEAMAUDIO_CACHE_DIR/<commit>/`), so it
// survives `cargo clean` and serves every clone and worktree. stubby_audio's build script
// runs that script when the library is missing (`build_steam_audio_if_missing`), so a
// plain `cargo build` works on a fresh machine; Cargo builds stubby_audio first, so the
// other two find it ready. The build scripts point the linker at the cache and record it
// in the binaries' run path, so `cargo run` needs neither `STEAMAUDIO_LIB_DIR` nor
// `LD_LIBRARY_PATH`. Setting `STEAMAUDIO_LIB_DIR` still wins, and never builds.

/// Where the library is or will be: `STEAMAUDIO_LIB_DIR` (the bool is then true), or the
/// cache for the pinned commit.
#[allow(dead_code)]
fn steam_audio_expected_dir() -> Option<(std::path::PathBuf, bool)> {
    use std::path::PathBuf;
    println!("cargo::rerun-if-env-changed=STEAMAUDIO_LIB_DIR");
    println!("cargo::rerun-if-env-changed=STEAMAUDIO_CACHE_DIR");
    println!("cargo::rerun-if-env-changed=XDG_CACHE_HOME");
    if let Some(dir) = std::env::var_os("STEAMAUDIO_LIB_DIR") {
        return Some((dir.into(), true));
    }
    let workspace = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR")?).join("../..");
    let workspace = workspace.canonicalize().ok()?;
    let lock = workspace.join("tools/steam-audio-sdk.lock");
    println!("cargo::rerun-if-changed={}", lock.display());
    let lock = std::fs::read_to_string(lock).ok()?;
    let commit = lock
        .lines()
        .find_map(|line| line.trim().strip_prefix("\"commit\": \""))?
        .split('"')
        .next()?
        .to_owned();
    // Must agree with tools/build_steam_audio_sdk.sh.
    let cache = match std::env::var_os("STEAMAUDIO_CACHE_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?
            .join("steam-audio-source"),
    };
    Some((cache.join(commit).join("lib/linux-x64"), false))
}

/// The directory holding `libphonon.so`, if it is there.
#[allow(dead_code)]
fn steam_audio_lib_dir() -> Option<std::path::PathBuf> {
    let (dir, _) = steam_audio_expected_dir()?;
    let library = dir.join("libphonon.so");
    println!("cargo::rerun-if-changed={}", library.display());
    if library.is_file() {
        Some(dir)
    } else {
        println!(
            "cargo::warning=Steam Audio is not built; run tools/build_steam_audio_sdk.sh (linking will fail until it is)"
        );
        None
    }
}

/// Build the library with `tools/build_steam_audio_sdk.sh` when the cache lacks it (the
/// first build on a machine, or after the pin moves). When that fails, the build stops
/// here with what to do, rather than later at the link.
#[allow(dead_code)]
fn build_steam_audio_if_missing() {
    let Some((dir, from_env)) = steam_audio_expected_dir() else {
        return;
    };
    if from_env || dir.join("libphonon.so").is_file() {
        return;
    }
    let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return;
    };
    let script = std::path::PathBuf::from(manifest).join("../../tools/build_steam_audio_sdk.sh");
    let failure = match std::process::Command::new("bash").arg(&script).output() {
        Ok(output) if output.status.success() => return,
        Ok(output) => {
            let log = String::from_utf8_lossy(&output.stderr).into_owned();
            let lines: Vec<&str> = log.lines().collect();
            lines[lines.len().saturating_sub(30)..].join("\n")
        }
        Err(error) => format!("could not run {}: {error}", script.display()),
    };
    // Cargo shows a failed build script's stderr. Not a panic: stubby_audio denies them.
    eprintln!(
        "Steam Audio is not built yet, and building it from source failed:\n{failure}\n\n\
         Run tools/build_steam_audio_sdk.sh to see the whole build (the first time it needs \
         cmake, a C++ compiler, git and network), or set STEAMAUDIO_LIB_DIR to a directory \
         holding libphonon.so."
    );
    std::process::exit(1);
}

/// Record the library's directory in this package's binaries and tests, so they find it
/// at run time. Release builds (`shipping` too) carry no machine path: they find
/// `libphonon.so` beside the executable (`$ORIGIN`, steam_api_lib.rs), as
/// `tools/build_release.sh` lays it out.
#[allow(dead_code)]
fn steam_audio_run_path() {
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        return;
    }
    if let Some(dir) = steam_audio_lib_dir() {
        println!("cargo::rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}
