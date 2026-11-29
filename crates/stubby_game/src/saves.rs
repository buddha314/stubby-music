//! Saved games (add-saved-settings-and-saves 1.1-1.3 and 2.2): the container every game
//! built on the template saves into. What goes in it is in named sections the game
//! registers ([`SaveSection`]); the template's own is the player's place
//! (`character::PlayerPlace`).
//!
//! - A save is one JSON file: a format version, a name, when it was saved, and sections
//!   by key, each with its own version. A section from an older build is migrated to the
//!   current version ([`SaveSection::migrate`]); a newer one is refused.
//! - Slots live in the player's data folder (`saves/` beside the logs, see
//!   [`crate::diagnostics::data_dir`]); a game may ship slots in `assets/saves/`.
//!   A slot is a name (`quicksave`) or a path.
//! - A player's file that cannot be read is set aside (renamed
//!   `<slot>.json.corrupt-<time>`), never overwritten, and the log says where it went. A
//!   shipped one is only reported: it belongs to the game.
//! - A game that saved before adopting this format reads its old files through
//!   [`read_older_saves_with`].
//! - `--load=<slot>` starts the game in a save, single player: the binary reads it before
//!   the app is built ([`SaveFile::from_args`]), so a game can choose its world from a
//!   section at launch ([`SaveFile::read_section`]); the sections are restored once the
//!   scene is up and the player stands in it ([`PendingLoad`]; the [`RestoreSave`] set
//!   waits for whatever the game says is ready, the template's for its player).
//! - The main menu's Continue relaunches into the newest save ([`newest`],
//!   [`relaunch_into`]); the pause menu's Save game writes `quicksave`
//!   ([`write_slot`]). In a shared world only the host saves.
//!
//! Why not an ECS snapshot crate (moonshine-save, say): a snapshot of reflected entities
//! does not migrate between builds, and what a game must keep (a world's seed, a
//! player's place) is a little data, not its entities. The template owns the file; games
//! own their sections.
//!
//! The module asks three things of its crate, in *Glue* below: the player's data folder,
//! the asset folder, and saving settings before a relaunch. A game that copies it in
//! (rather than starting from the template) changes only those.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use bevy::prelude::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// The file's own format (the envelope around the sections).
pub const FORMAT: u32 = 1;
/// The slot Save game writes.
pub const QUICKSAVE: &str = "quicksave";

// --- Glue: what the module needs from its crate --- //
// (stubby-music: copied from the template, us-outpost-31; only this block differs.)

/// The player's data folder (saves go in its `saves/`). Where stubby kept saves before
/// adopting the template's module, so a player's quicksave stays found.
fn data_dir() -> Option<PathBuf> {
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

/// The game's asset folder (shipped saves are in its `saves/`).
fn asset_root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
}

/// Before a relaunch: keep the player's settings.
fn save_settings(commands: &mut Commands) {
    crate::settings::save_now(commands);
}

/// A saved game.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveFile {
    pub format: u32,
    /// What the player sees it as.
    pub name: String,
    /// Seconds since the Unix epoch: Continue opens the newest. A shipped save has 0.
    #[serde(default)]
    pub saved_at: u64,
    #[serde(default)]
    pub sections: BTreeMap<String, SavedSection>,
}

/// One section of a save, at the version its game wrote it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedSection {
    pub version: u32,
    pub data: Value,
}

/// Something a game saves: its key in the file, its current version, and how it is taken
/// from the world and put back. Register it with [`SavesAppExt::add_save_section`].
pub trait SaveSection: 'static {
    /// Its key in the file (`player`, `world`, `inventory`).
    const KEY: &'static str;
    /// Raise it when [`Self::Data`] changes, and teach [`Self::migrate`] the step.
    const VERSION: u32;
    type Data: Serialize + DeserializeOwned;
    /// What to save now (`None`: nothing, and the section is left out).
    fn save(world: &mut World) -> Option<Self::Data>;
    /// Put it back, once the scene is up and the player stands in it.
    fn restore(world: &mut World, data: Self::Data);
    /// Data written at version `from`, brought to `from + 1`.
    fn migrate(from: u32, data: Value) -> Result<Value, String> {
        let _ = data;
        Err(format!("{}: no migration from version {from}", Self::KEY))
    }
}

/// Why a save cannot be used.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    /// Not there, or not readable.
    Missing(String),
    /// Not a save this game understands: set aside, never overwritten.
    Corrupt(String),
    /// Written by a newer build.
    Newer(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(why) | Self::Corrupt(why) | Self::Newer(why) => f.write_str(why),
        }
    }
}

impl SaveFile {
    /// A new, empty save called `name`, saved now.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format: FORMAT,
            name: name.into(),
            saved_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            sections: BTreeMap::new(),
        }
    }

    /// Read a save; one from before this format through the game's reader
    /// ([`read_older_saves_with`]).
    pub fn read(path: &Path) -> Result<Self, LoadError> {
        Self::read_with(path, OLDER_SAVES.get().copied())
    }

    /// Read a save, with `older` reading one from before this format (tests pass their
    /// own; the game registers one with [`read_older_saves_with`]).
    pub fn read_with(path: &Path, older: Option<OlderSaves>) -> Result<Self, LoadError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| LoadError::Missing(format!("{}: {e}", path.display())))?;
        let corrupt = |e: String| LoadError::Corrupt(format!("{}: {e}", path.display()));
        let value: Value = serde_json::from_str(&text).map_err(|e| corrupt(e.to_string()))?;
        let save: Self = if value.get("format").is_some() {
            serde_json::from_value(value).map_err(|e| corrupt(e.to_string()))?
        } else {
            // From before this format: the game's own reader, if it has one.
            let older = older.ok_or_else(|| corrupt("not a save (no format)".into()))?;
            older(value).map_err(corrupt)?
        };
        if save.format > FORMAT {
            return Err(LoadError::Newer(format!(
                "{}: save format {} is newer than this game's {FORMAT}",
                path.display(),
                save.format
            )));
        }
        Ok(save)
    }

    /// Write it, replacing the slot only once the new file is whole (a crash mid-write
    /// leaves the old save).
    pub fn write(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, text + "\n").map_err(|e| format!("{}: {e}", partial.display()))?;
        std::fs::rename(&partial, path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The save named by `--load=<slot>`, if any.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Option<Result<Self, LoadError>> {
        let slot = args
            .into_iter()
            .find_map(|arg| arg.strip_prefix("--load=").map(str::to_owned))?;
        Some(resolve(&slot).and_then(|path| Self::read(&path)))
    }

    /// Put `S`'s data in the file at its current version.
    pub fn put<S: SaveSection>(&mut self, data: &S::Data) -> Result<(), String> {
        let data = serde_json::to_value(data).map_err(|e| format!("{}: {e}", S::KEY))?;
        self.sections.insert(
            S::KEY.into(),
            SavedSection {
                version: S::VERSION,
                data,
            },
        );
        Ok(())
    }

    /// `S`'s data, migrated to its current version: `None` without the section. Usable
    /// before the app exists (a game choosing its world at launch).
    pub fn read_section<S: SaveSection>(&self) -> Option<Result<S::Data, String>> {
        let saved = self.sections.get(S::KEY)?;
        Some(migrated::<S>(saved))
    }
}

/// How a game reads its files from before this format, if it has any.
static OLDER_SAVES: OnceLock<OlderSaves> = OnceLock::new();

/// Turns a file from before this format into a [`SaveFile`].
pub type OlderSaves = fn(Value) -> Result<SaveFile, String>;

/// Read files without a `format` (a game's saves from before it used this module) with
/// `read`, which turns one into a [`SaveFile`]: its old fields become sections at their
/// first versions. Call it first thing in `main`, before `--load` is read.
pub fn read_older_saves_with(read: OlderSaves) {
    OLDER_SAVES.set(read).ok();
}

/// A section's data at `S`'s version.
fn migrated<S: SaveSection>(saved: &SavedSection) -> Result<S::Data, String> {
    if saved.version > S::VERSION {
        return Err(format!(
            "{}: saved at version {}, newer than this game's {}",
            S::KEY,
            saved.version,
            S::VERSION
        ));
    }
    let mut data = saved.data.clone();
    for from in saved.version..S::VERSION {
        data = S::migrate(from, data)?;
    }
    serde_json::from_value(data).map_err(|e| format!("{}: {e}", S::KEY))
}

// --- Slots on disk --- //

/// The player's saves folder.
pub fn saves_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("saves"))
}

/// Saves shipped with the game.
pub fn shipped_dir() -> PathBuf {
    asset_root().join("saves")
}

/// Where saves are looked for: the player's, then the shipped ones.
fn save_dirs() -> Vec<PathBuf> {
    saves_dir().into_iter().chain([shipped_dir()]).collect()
}

/// A slot's file: a path as given, else `<slot>.json` in the player's saves, else shipped.
pub fn resolve(slot: &str) -> Result<PathBuf, LoadError> {
    resolve_in(slot, &save_dirs())
}

fn resolve_in(slot: &str, dirs: &[PathBuf]) -> Result<PathBuf, LoadError> {
    let given = PathBuf::from(slot);
    if given.extension().is_some() && given.is_file() {
        return Ok(given);
    }
    dirs.iter()
        .map(|dir| dir.join(format!("{slot}.json")))
        .find(|path| path.is_file())
        .ok_or_else(|| LoadError::Missing(format!("no save named {slot:?}")))
}

/// Every readable save, newest first. One that is corrupt is left out, and set aside if
/// it is the player's.
pub fn list() -> Vec<(PathBuf, SaveFile)> {
    list_in(&save_dirs(), saves_dir().as_deref())
}

fn list_in(dirs: &[PathBuf], players: Option<&Path>) -> Vec<(PathBuf, SaveFile)> {
    let mut found: Vec<(PathBuf, SaveFile)> = dirs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| match SaveFile::read(&path) {
            Ok(save) => Some((path, save)),
            Err(LoadError::Corrupt(why)) => {
                if players.is_some_and(|dir| path.starts_with(dir)) {
                    set_aside(&path, &why);
                } else {
                    error!("A shipped save could not be read: {why}");
                }
                None
            }
            Err(error) => {
                warn!("Skipping a save: {error}");
                None
            }
        })
        .collect();
    found.sort_by_key(|(_, save)| std::cmp::Reverse(save.saved_at));
    found
}

/// The newest save, the player's own or shipped: what Continue opens.
pub fn newest() -> Option<(PathBuf, SaveFile)> {
    list().into_iter().next()
}

/// Keep a bad file beside its slot under a new name, so nothing overwrites it.
fn set_aside(path: &Path, why: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let aside = PathBuf::from(format!("{}.corrupt-{stamp}", path.display()));
    match std::fs::rename(path, &aside) {
        Ok(()) => error!(
            "A save could not be read ({why}); kept it as {}",
            aside.display()
        ),
        Err(error) => error!("A save could not be read ({why}), nor set aside: {error}"),
    }
}

/// Relaunch the game into a save: the sure way to start a different world (as leaving a
/// session restarts). Under the editor's Play it just says so.
pub fn relaunch_into(path: &Path, exit: &mut MessageWriter<AppExit>, commands: &mut Commands) {
    save_settings(commands);
    if std::env::var_os("JACKDAW_PIE").is_some() {
        info!(
            "Continue: run the game with --load={} (the editor's Play starts afresh)",
            path.display()
        );
    } else if let Err(error) = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg(format!("--load={}", path.display()))
            .spawn()
    }) {
        error!("Could not open the save {}: {error}", path.display());
        return;
    }
    exit.write(AppExit::Success);
}

// --- In the app --- //

/// The save the game was started in, waiting to be restored once the game is ready for
/// it ([`RestoreSave`]).
#[derive(Resource, Clone, Debug)]
pub struct PendingLoad(pub SaveFile);

/// Restoring the pending save, in `Update`. Gate it on what your sections need to exist
/// (`app.configure_sets(Update, RestoreSave.run_if(...))`): the template's character waits
/// for the local player; a game whose scene builds its colliders later waits longer.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RestoreSave;

/// Every registered section: how to save and restore it, in registration order.
#[derive(Resource, Default)]
pub struct SaveSections(Vec<SectionEntry>);

struct SectionEntry {
    key: &'static str,
    save: fn(&mut World) -> Result<Option<SavedSection>, String>,
    restore: fn(&mut World, &SavedSection) -> Result<(), String>,
}

pub trait SavesAppExt {
    /// Save and restore `S` with every save.
    fn add_save_section<S: SaveSection>(&mut self) -> &mut Self;
}

impl SavesAppExt for App {
    fn add_save_section<S: SaveSection>(&mut self) -> &mut Self {
        let mut sections = self
            .world_mut()
            .get_resource_or_insert_with(SaveSections::default);
        if sections.0.iter().any(|entry| entry.key == S::KEY) {
            return self;
        }
        sections.0.push(SectionEntry {
            key: S::KEY,
            save: |world| {
                let Some(data) = S::save(world) else {
                    return Ok(None);
                };
                Ok(Some(SavedSection {
                    version: S::VERSION,
                    data: serde_json::to_value(&data).map_err(|e| format!("{}: {e}", S::KEY))?,
                }))
            },
            restore: |world, saved| {
                S::restore(world, migrated::<S>(saved)?);
                Ok(())
            },
        });
        self
    }
}

/// The game as it is now, as a save called `name`.
pub fn capture(world: &mut World, name: &str) -> Result<SaveFile, String> {
    let mut save = SaveFile::new(name);
    let entries: Vec<_> = world
        .get_resource::<SaveSections>()
        .map(|sections| sections.0.iter().map(|e| (e.key, e.save)).collect())
        .unwrap_or_default();
    for (key, take) in entries {
        if let Some(section) = take(world)? {
            save.sections.insert(key.into(), section);
        }
    }
    Ok(save)
}

/// Put every registered section of `save` back. A section this build does not know is
/// kept in the file but ignored; one that fails is reported and skipped.
pub fn restore(world: &mut World, save: &SaveFile) {
    let entries: Vec<_> = world
        .get_resource::<SaveSections>()
        .map(|sections| sections.0.iter().map(|e| (e.key, e.restore)).collect())
        .unwrap_or_default();
    for (key, put) in entries {
        if let Some(section) = save.sections.get(key)
            && let Err(error) = put(world, section)
        {
            error!("The save's {key} could not be restored: {error}");
        }
    }
}

/// Write the game as it is now to `slot` in the player's saves folder.
pub fn write_slot(world: &mut World, slot: &str) -> Result<PathBuf, String> {
    let dir = saves_dir().ok_or("no folder for saves on this system")?;
    let name = if slot == QUICKSAVE { "Quicksave" } else { slot };
    let save = capture(world, name)?;
    let path = dir.join(format!("{slot}.json"));
    save.write(&path)?;
    info!("Saved the game to {}", path.display());
    Ok(path)
}

/// Saves: the sections' registry, and restoring a save the game started in.
pub struct SavesPlugin;

impl Plugin for SavesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveSections>().add_systems(
            Update,
            restore_pending
                .in_set(RestoreSave)
                .run_if(resource_exists::<PendingLoad>),
        );
    }
}

/// Restore the pending save, once (when [`RestoreSave`] lets it run).
fn restore_pending(world: &mut World) {
    let Some(PendingLoad(save)) = world.remove_resource::<PendingLoad>() else {
        return;
    };
    restore(world, &save);
    info!("Opened the save {:?}", save.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game's own section, for the tests: a resource.
    #[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
    struct Score {
        points: u32,
        title: String,
    }

    struct ScoreSection;

    impl SaveSection for ScoreSection {
        const KEY: &'static str = "score";
        const VERSION: u32 = 2;
        type Data = Score;
        fn save(world: &mut World) -> Option<Score> {
            world.get_resource::<Score>().cloned()
        }
        fn restore(world: &mut World, data: Score) {
            world.insert_resource(data);
        }
        /// Version 1 had only `points`; version 2 added a title.
        fn migrate(from: u32, mut data: Value) -> Result<Value, String> {
            match from {
                1 => {
                    data["title"] = Value::from("Newcomer");
                    Ok(data)
                }
                _ => Err(format!("score: no migration from {from}")),
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("outpost-saves-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<SaveSections>()
            .add_save_section::<ScoreSection>();
        app
    }

    #[test]
    fn a_game_section_saves_and_restores_through_the_file() {
        let dir = temp_dir("round-trip");
        let mut saving = app();
        saving.insert_resource(Score {
            points: 7,
            title: "Scout".into(),
        });
        let save = capture(saving.world_mut(), "Test").unwrap();
        let path = dir.join("slot.json");
        save.write(&path).unwrap();
        assert!(
            !dir.join("slot.json.partial").exists(),
            "written whole, then moved"
        );

        let read = SaveFile::read(&path).unwrap();
        assert_eq!(read, save);
        let mut loading = app();
        restore(loading.world_mut(), &read);
        assert_eq!(
            *loading.world().resource::<Score>(),
            Score {
                points: 7,
                title: "Scout".into()
            }
        );
        assert_eq!(
            read.read_section::<ScoreSection>().unwrap().unwrap().points,
            7,
            "readable before the app exists"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_old_section_is_migrated_and_a_newer_one_refused() {
        let mut save = SaveFile::new("Old");
        save.sections.insert(
            "score".into(),
            SavedSection {
                version: 1,
                data: serde_json::json!({ "points": 3 }),
            },
        );
        assert_eq!(
            save.read_section::<ScoreSection>().unwrap().unwrap(),
            Score {
                points: 3,
                title: "Newcomer".into()
            }
        );
        save.sections.get_mut("score").unwrap().version = 3;
        assert!(save.read_section::<ScoreSection>().unwrap().is_err());
    }

    #[test]
    fn a_corrupt_save_is_set_aside_and_never_listed() {
        let dir = temp_dir("corrupt");
        let mut good = SaveFile::new("Good");
        good.saved_at = 10;
        good.write(&dir.join("good.json")).unwrap();
        let mut newer = SaveFile::new("Newer");
        newer.saved_at = 20;
        newer.write(&dir.join("newer.json")).unwrap();
        std::fs::write(dir.join("broken.json"), "{ not a save").unwrap();

        let found = list_in(std::slice::from_ref(&dir), Some(&dir));
        let names: Vec<&str> = found.iter().map(|(_, s)| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Newer", "Good"],
            "newest first, the bad one left out"
        );
        assert!(!dir.join("broken.json").exists(), "moved off its slot");
        let kept = std::fs::read_dir(&dir).unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("broken.json.corrupt-")
        });
        assert!(kept, "kept beside it, not deleted");
        assert!(matches!(
            resolve_in("broken", std::slice::from_ref(&dir)),
            Err(LoadError::Missing(_))
        ));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_bad_shipped_save_is_reported_not_moved() {
        let dir = temp_dir("shipped");
        std::fs::write(dir.join("broken.json"), "{ not a save").unwrap();
        assert!(list_in(std::slice::from_ref(&dir), None).is_empty());
        assert!(
            dir.join("broken.json").exists(),
            "the game's own file stays put"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// A game's saves from before this format, read through its own reader.
    #[test]
    fn older_saves_are_read_by_the_game() {
        let dir = temp_dir("older");
        let path = dir.join("old.json");
        std::fs::write(&path, r#"{ "version": 1, "name": "Before", "points": 5 }"#).unwrap();
        let older: OlderSaves = |old| {
            let mut save = SaveFile::new(old["name"].as_str().unwrap_or("Old"));
            save.saved_at = 0;
            save.sections.insert(
                "score".into(),
                SavedSection {
                    version: 1,
                    data: serde_json::json!({ "points": old["points"] }),
                },
            );
            Ok(save)
        };
        assert!(
            matches!(SaveFile::read_with(&path, None), Err(LoadError::Corrupt(_))),
            "without a reader it is not a save"
        );
        let save = SaveFile::read_with(&path, Some(older)).unwrap();
        assert_eq!(save.name, "Before");
        assert_eq!(
            save.read_section::<ScoreSection>().unwrap().unwrap(),
            Score {
                points: 5,
                title: "Newcomer".into()
            },
            "then migrated like any section"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_newer_format_is_refused() {
        let dir = temp_dir("newer");
        let mut save = SaveFile::new("Future");
        save.format = FORMAT + 1;
        save.write(&dir.join("future.json")).unwrap();
        assert!(matches!(
            SaveFile::read(&dir.join("future.json")),
            Err(LoadError::Newer(_))
        ));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn launch_arguments_name_a_slot() {
        let dir = temp_dir("args");
        let path = dir.join("named.json");
        SaveFile::new("Named").write(&path).unwrap();
        let loaded = SaveFile::from_args(["game".into(), format!("--load={}", path.display())])
            .unwrap()
            .unwrap();
        assert_eq!(loaded.name, "Named");
        assert!(SaveFile::from_args(["game".to_string()]).is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}
