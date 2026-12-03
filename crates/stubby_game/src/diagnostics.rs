//! Logs and crash reports, kept on the player's machine. Nothing is ever sent
//! anywhere: when a player reports a problem, ask them for these files.
//!
//! - Every run logs to `logs/<time>.log` as well as the terminal; the last
//!   [`KEEP_LOGS`] runs are kept.
//! - A panic writes `crashes/crash-<time>.txt` (build id, OS, the panic, its location,
//!   a backtrace, and which log file holds the run), and the next launch tells the
//!   player where it is (the main menu, `crate::menus`).
//!
//! The folder ([`data_dir`]) is per user, the one saves use:
//!
//! - Linux: `$XDG_DATA_HOME/<APP_ID>/` (`~/.local/share/<APP_ID>/`)
//! - Windows: `%LocalAppData%\<APP_ID>\`
//!
//! The game's `main` installs both (stubby_jackdaw and stubby_game): [`install_crash_reports`]
//! first thing, and [`file_log_layer`] as Bevy's `LogPlugin::custom_layer`.
//!
//! From the template (us-outpost-31's `crates/game/src/diagnostics.rs`); only the glue
//! block ([`data_dir`], the build id) differs.

use std::{
    fs,
    io::Write,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use bevy::{
    log::{
        BoxedLayer,
        tracing_subscriber::{self, Layer},
    },
    prelude::*,
};

/// How many runs' logs to keep.
pub const KEEP_LOGS: usize = 10;
/// How many crash reports to keep.
pub const KEEP_CRASHES: usize = 10;

/// This run's log file, once logging to a file has started.
static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();

// --- Glue: what the module needs from its crate --- //

/// The game's per-user data folder. Where stubby kept saves before adopting the
/// template's modules, so a player's quicksave stays found.
pub fn data_dir() -> Option<PathBuf> {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.map(|base| base.join(crate::settings::APP_ID))
}

/// This build: version and commit (the game's build script stamps it).
const BUILD: &str = env!("STUBBY_BUILD");

// --- End of glue --- //

pub fn log_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("logs"))
}

pub fn crash_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("crashes"))
}

/// This run's log file, if logging to a file started.
pub fn log_file() -> Option<&'static Path> {
    LOG_FILE.get().map(PathBuf::as_path)
}

/// Milliseconds since 1970: file names that sort in time order.
fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

/// Delete the oldest files in `dir` whose names end in `suffix`, keeping `keep`.
fn prune(dir: &Path, suffix: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(suffix))
        .collect();
    files.sort();
    let excess = files.len().saturating_sub(keep);
    for old in &files[..excess] {
        let _ = fs::remove_file(old);
    }
}

/// Bevy's `LogPlugin::custom_layer`: also write the log to this run's file, without
/// colour codes. Logging stays on the terminal if the folder cannot be written.
pub fn file_log_layer(_app: &mut App) -> Option<BoxedLayer> {
    let dir = log_dir()?;
    fs::create_dir_all(&dir).ok()?;
    prune(&dir, ".log", KEEP_LOGS.saturating_sub(1));
    let path = dir.join(format!("{}.log", now_ms()));
    let file = fs::File::create(&path).ok()?;
    let _ = LOG_FILE.set(path);
    Some(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .boxed(),
    )
}

/// On a panic, write a crash report before the usual panic output. Call it first
/// thing in `main`, before the app is built.
pub fn install_crash_reports() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = write_crash_report(info) {
            eprintln!("A crash report was written to {}", path.display());
        }
        previous(info);
    }));
}

fn write_crash_report(info: &PanicHookInfo) -> Option<PathBuf> {
    let dir = crash_dir()?;
    fs::create_dir_all(&dir).ok()?;
    prune(&dir, ".txt", KEEP_CRASHES.saturating_sub(1));
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into());
    let location = info
        .location()
        .map_or_else(|| "(unknown)".into(), |at| at.to_string());
    let thread = std::thread::current()
        .name()
        .unwrap_or("(unnamed)")
        .to_string();
    let report = crash_report(&CrashFacts {
        message: &message,
        location: &location,
        thread: &thread,
        backtrace: &std::backtrace::Backtrace::force_capture().to_string(),
        offsets: &frame_offsets(),
        log: log_file(),
    });
    let path = dir.join(format!("crash-{}.txt", now_ms()));
    let mut file = fs::File::create(&path).ok()?;
    file.write_all(report.as_bytes()).ok()?;
    Some(path)
}

/// What a crash report says.
struct CrashFacts<'a> {
    message: &'a str,
    location: &'a str,
    thread: &'a str,
    backtrace: &'a str,
    offsets: &'a str,
    log: Option<&'a Path>,
}

/// Each frame of the crash as an offset into the executable. A release ships without
/// symbols (they stay in `target/dist/symbols/`, reduce-release-size), so its backtrace
/// names nothing; `tools/symbolize_crash.sh` turns these offsets back into functions and
/// lines with that symbols file.
fn frame_offsets() -> String {
    let executable = executable_mappings();
    let mut offsets = Vec::new();
    backtrace::trace(|frame| {
        let ip = frame.ip() as usize;
        // Linux: only frames inside the executable's own mappings have an offset that
        // its symbols can read; Windows frames carry their module's base themselves.
        let base = match &executable {
            Some((base, ranges)) => ranges
                .iter()
                .any(|(start, end)| (*start..*end).contains(&ip))
                .then_some(*base),
            None => frame.module_base_address().map(|b| b as usize),
        };
        offsets.push(match base {
            Some(base) if ip >= base => format!("{:#x}", ip - base),
            _ => format!("?{ip:#x}"),
        });
        true
    });
    offsets.join(" ")
}

/// Where the executable is loaded, and every range it is mapped at (Linux,
/// /proc/self/maps; `None` elsewhere).
fn executable_mappings() -> Option<(usize, Vec<(usize, usize)>)> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    let mut base = None;
    let mut ranges = Vec::new();
    for line in maps.lines() {
        let mut fields = line.split_whitespace();
        let (Some(range), Some(offset), Some(path)) = (fields.next(), fields.nth(1), fields.nth(2))
        else {
            continue;
        };
        if Path::new(path) != exe {
            continue;
        }
        let Some((start, end)) = range.split_once('-') else {
            continue;
        };
        let (Ok(start), Ok(end)) = (
            usize::from_str_radix(start, 16),
            usize::from_str_radix(end, 16),
        ) else {
            continue;
        };
        if base.is_none() && u64::from_str_radix(offset, 16) == Ok(0) {
            base = Some(start);
        }
        ranges.push((start, end));
    }
    Some((base?, ranges))
}

fn crash_report(facts: &CrashFacts) -> String {
    let log = facts
        .log
        .map_or_else(|| "(none)".into(), |path| path.display().to_string());
    format!(
        "Crash report\n\
         Build: {build}\n\
         OS: {os} {arch}\n\
         Thread: {thread}\n\
         Panic: {message}\n\
         At: {location}\n\
         Log of this run: {log}\n\
         \n\
         Backtrace:\n{backtrace}\n\
         \n\
         Frame offsets (tools/symbolize_crash.sh): {offsets}\n",
        build = BUILD,
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        thread = facts.thread,
        message = facts.message,
        location = facts.location,
        backtrace = facts.backtrace,
        offsets = facts.offsets,
    )
}

/// The newest crash report the player has not been told about yet, if any. Calling
/// it counts as telling them: the next call returns `None` until another crash.
pub fn take_unreported_crash() -> Option<PathBuf> {
    take_unreported_crash_in(&crash_dir()?)
}

fn take_unreported_crash_in(dir: &Path) -> Option<PathBuf> {
    let mut reports: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("crash-"))
        })
        .collect();
    reports.sort();
    let newest = reports.pop()?;
    let name = newest.file_name()?.to_string_lossy().into_owned();
    let marker = dir.join("reported");
    if fs::read_to_string(&marker).is_ok_and(|told| told.trim() == name) {
        return None;
    }
    let _ = fs::write(&marker, &name);
    Some(newest)
}

/// The crash report from a previous run that the player has not been told about.
#[derive(Resource, Clone, Debug)]
pub struct LastCrash(pub PathBuf);

/// Look for a crash report from an earlier run, and say so in the log; the main
/// menu shows it too. Added by `main.rs`.
pub struct DiagnosticsPlugin;

impl Plugin for DiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        if let Some(log) = log_file() {
            info!("Logging to {}", log.display());
        }
        if let Some(report) = take_unreported_crash() {
            warn!(
                "The game crashed last time; the report is at {}",
                report.display()
            );
            app.insert_resource(LastCrash(report));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stubby-diag-{name}-{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn old_logs_are_pruned() {
        let dir = scratch("prune");
        for i in 0..5 {
            fs::write(dir.join(format!("{i}.log")), "").unwrap();
        }
        prune(&dir, ".log", 2);
        let mut left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["3.log", "4.log"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_crash_is_reported_once() {
        let dir = scratch("crash");
        assert_eq!(take_unreported_crash_in(&dir), None);
        fs::write(dir.join("crash-100.txt"), "").unwrap();
        assert_eq!(
            take_unreported_crash_in(&dir),
            Some(dir.join("crash-100.txt"))
        );
        assert_eq!(take_unreported_crash_in(&dir), None, "already told");
        fs::write(dir.join("crash-200.txt"), "").unwrap();
        assert_eq!(
            take_unreported_crash_in(&dir),
            Some(dir.join("crash-200.txt"))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    /// Offsets are relative to the executable (what addr2line takes with the symbols
    /// file), not absolute addresses, which change with every run.
    #[test]
    fn frames_are_offsets_into_the_executable() {
        let offsets = frame_offsets();
        assert!(!offsets.is_empty());
        let relative = offsets.split(' ').filter(|o| !o.starts_with('?')).count();
        assert!(
            relative > 0,
            "some frames are in this executable: {offsets}"
        );
        assert!(
            offsets.split(' ').any(|o| o.starts_with('?')),
            "the C library's frames are marked as outside the game: {offsets}"
        );
    }

    #[test]
    fn a_report_names_the_build_and_the_panic() {
        let report = crash_report(&CrashFacts {
            message: "boom",
            location: "src/lib.rs:1:1",
            thread: "main",
            backtrace: "frames",
            offsets: "0x1234 0x5678",
            log: Some(Path::new("/tmp/1.log")),
        });
        assert!(report.contains("Frame offsets (tools/symbolize_crash.sh): 0x1234 0x5678"));
        assert!(report.contains(BUILD));
        assert!(report.contains("Panic: boom"));
        assert!(report.contains("At: src/lib.rs:1:1"));
        assert!(report.contains("/tmp/1.log"));
    }
}
