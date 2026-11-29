//! What stubby keeps in a saved game (add-save-slots), as sections of the template's save
//! file (`crate::saves`, copied from us-outpost-31):
//!
//! - `player`: where the player stands (feet) and faces ([`PlayerPlace`]).
//! - `world`: the scene, seed and whether the seeded layout spawns ([`WorldSection`]).
//!   Read at launch, before the app exists: the binary builds that world.
//! - `calendar`: the time of day ([`CalendarSection`]).
//! - `players` (the template's): every player's own, by key (add-per-player-saves). In
//!   a shared world the host keeps each player's `pack` (inventory and recipe book,
//!   [`PackSection`]) and, for players other than its own, their `place`
//!   ([`RemotePlace`]); this machine's own place is `player` above. Keys: the Steam ID in
//!   a Steam session, else the id each machine keeps ([`key_players`]).
//!
//! Saves from before the template's format (version 1 of stubby's own) are read by
//! [`read_first_saves`]. The roadmap's full save (laid streams, racks, packs) adds
//! sections here.
use std::time::Duration;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stubby_player::{
    controls::{EYE_HEIGHT, Player},
    movement::{MoveBody, body_centre},
};

use stubby_net::{
    JoinedHost, NetPlayer,
    lightyear::prelude::{NetworkTarget, Replicate},
};
use stubby_recipes::{Inventory, RecipeBook};

use crate::multiplayer::inventory::Pack;
use crate::recipes_plugin::PlayerInventory;
use crate::saves::{
    PlayerKey, PlayerSaveSection, RestoreSave, SaveFile, SaveSection, SavedSection, SavesAppExt,
};

/// How long after the world is up a save is restored: the scene's colliders must exist
/// (they are built the frame after the models appear) before the body stands on them.
pub const SETTLE_SECONDS: f32 = 0.75;

/// The opening's seeded layout is off for this run (a save of an authored place).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SkipSeededLayout;

pub struct SaveSectionsPlugin;

impl Plugin for SaveSectionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_save_section::<WorldSection>()
            .add_save_section::<PlayerPlace>()
            .add_save_section::<CalendarSection>()
            .add_player_save_section::<PackSection>()
            .add_player_save_section::<RemotePlace>()
            .configure_sets(Update, RestoreSave.run_if(world_settled))
            // A UDP join uses the id this machine keeps, so the host knows it next time.
            .insert_resource(stubby_net::ClientId(crate::saves::local_player_id()))
            .add_systems(Update, key_players.before(RestoreSave));
    }
}

/// The world is up and has stood for [`SETTLE_SECONDS`].
fn world_settled(
    ready: Option<Res<crate::menus::WorldReady>>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f32>>,
) -> bool {
    if ready.is_none() {
        return false;
    }
    let now = time.elapsed_secs();
    now - *since.get_or_insert(now) >= SETTLE_SECONDS
}

// --- player --- //

/// Where the player stood: feet position in the world (Bevy axes, metres) and facing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SavedPlayer {
    pub feet: [f32; 3],
    pub yaw_degrees: f32,
    #[serde(default)]
    pub pitch_degrees: f32,
}

pub struct PlayerPlace;

impl SaveSection for PlayerPlace {
    const KEY: &'static str = "player";
    const VERSION: u32 = 1;
    type Data = SavedPlayer;

    fn save(world: &mut World) -> Option<SavedPlayer> {
        let mut cameras = world.query_filtered::<&Transform, With<Player>>();
        let camera = *cameras.iter(world).next()?;
        let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
        let feet = camera.translation - Vec3::Y * EYE_HEIGHT;
        Some(SavedPlayer {
            feet: feet.to_array(),
            yaw_degrees: yaw.to_degrees(),
            pitch_degrees: pitch.to_degrees(),
        })
    }

    fn restore(world: &mut World, player: SavedPlayer) {
        let feet = Vec3::from_array(player.feet);
        let centre = body_centre(feet);
        let mut bodies = world.query::<(
            &MoveBody,
            &mut Transform,
            Option<&mut avian3d::prelude::Position>,
            Option<&mut avian3d::prelude::LinearVelocity>,
        )>();
        let Some((body, mut transform, position, velocity)) = bodies.iter_mut(world).next() else {
            warn!("A save's player place, but no player body to put there");
            return;
        };
        let camera = body.camera;
        transform.translation = centre;
        if let Some(mut position) = position {
            position.0 = centre;
        }
        if let Some(mut velocity) = velocity {
            velocity.0 = Vec3::ZERO;
        }
        if let Some(mut camera) = world.get_mut::<Transform>(camera) {
            camera.translation = feet + Vec3::Y * EYE_HEIGHT;
            camera.rotation = Quat::from_euler(
                EulerRot::YXZ,
                player.yaw_degrees.to_radians(),
                player.pitch_degrees.to_radians(),
                0.,
            );
        }
    }
}

// --- every player's (add-per-player-saves) --- //

/// Key every player in this machine's world (single player, or the host's) by the
/// template's rules (`saves::key_player`): its own body (`MoveBody`) by its own key, the
/// others by their connection. A joined client keeps nothing: the host saves.
#[allow(clippy::type_complexity)]
pub fn key_players(
    players: Query<
        (Entity, Option<&NetPlayer>, Has<MoveBody>),
        (
            Without<PlayerKey>,
            Without<crate::saves::NotSaved>,
            Or<(With<MoveBody>, With<NetPlayer>)>,
        ),
    >,
    keyed: Query<&PlayerKey>,
    joined: Option<Res<JoinedHost>>,
    steam: Option<Res<crate::multiplayer::steam::SteamSession>>,
    mut commands: Commands,
) {
    if joined.is_some() {
        return;
    }
    let steam_id = steam
        .filter(|session| session.lobby.is_some())
        .map(|session| session.steam.me().raw());
    let own_key = crate::saves::own_player_key(steam_id);
    let mut taken: Vec<PlayerKey> = keyed.iter().copied().collect();
    for (player, net, own) in &players {
        let peer = net.map(|NetPlayer(peer)| *peer);
        crate::saves::key_player(&mut commands, player, own, peer, own_key, &mut taken);
    }
}

/// What a player carries.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedPack {
    pub items: Inventory,
    pub book: RecipeBook,
}

/// The per-player section `pack`: this machine's player's `PlayerInventory`, or a remote
/// player's `Pack` on the host.
pub struct PackSection;

impl PlayerSaveSection for PackSection {
    const KEY: &'static str = "pack";
    const VERSION: u32 = 1;
    type Data = SavedPack;

    fn save(world: &mut World, player: Entity) -> Option<SavedPack> {
        if world.get::<MoveBody>(player).is_some() {
            let own = world.get_resource::<PlayerInventory>()?;
            return Some(SavedPack {
                items: own.items.clone(),
                book: own.book.clone(),
            });
        }
        let owner = world.get::<NetPlayer>(player)?.0;
        let mut packs = world.query::<&Pack>();
        let pack = packs.iter(world).find(|pack| pack.owner == owner)?;
        Some(SavedPack {
            items: pack.items.clone(),
            book: pack.book.clone(),
        })
    }

    fn restore(world: &mut World, player: Entity, saved: SavedPack) {
        if world.get::<MoveBody>(player).is_some() {
            if let Some(mut own) = world.get_resource_mut::<PlayerInventory>() {
                own.items = saved.items;
                own.book = saved.book;
            }
            return;
        }
        let Some(&NetPlayer(owner)) = world.get::<NetPlayer>(player) else {
            return;
        };
        let mut packs = world.query::<&mut Pack>();
        if let Some(mut pack) = packs.iter_mut(world).find(|pack| pack.owner == owner) {
            pack.items = saved.items;
            pack.book = saved.book;
            return;
        }
        world.spawn((
            Name::new(format!("Pack of {owner:?}")),
            Pack {
                owner,
                items: saved.items,
                book: saved.book,
            },
            Replicate::to_clients(NetworkTarget::Single(owner)),
        ));
    }
}

/// Where a remote player stood (their body's centre).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SavedSpot {
    pub centre: [f32; 3],
}

/// The per-player section `place`, for players other than this machine's (whose own is
/// `player`, with its facing): the host stands a returning friend where they were. Their
/// facing follows their own input.
pub struct RemotePlace;

impl PlayerSaveSection for RemotePlace {
    const KEY: &'static str = "place";
    const VERSION: u32 = 1;
    type Data = SavedSpot;

    fn save(world: &mut World, player: Entity) -> Option<SavedSpot> {
        if world.get::<MoveBody>(player).is_some() {
            return None;
        }
        let at = world.get::<avian3d::prelude::Position>(player)?.0;
        Some(SavedSpot {
            centre: at.to_array(),
        })
    }

    fn restore(world: &mut World, player: Entity, spot: SavedSpot) {
        if world.get::<MoveBody>(player).is_some() {
            return;
        }
        let at = Vec3::from_array(spot.centre);
        let Ok(mut body) = world.get_entity_mut(player) else {
            return;
        };
        if let Some(mut position) = body.get_mut::<avian3d::prelude::Position>() {
            position.0 = at;
        }
        if let Some(mut transform) = body.get_mut::<Transform>() {
            transform.translation = at;
        }
        if let Some(mut velocity) = body.get_mut::<avian3d::prelude::LinearVelocity>() {
            velocity.0 = Vec3::ZERO;
        }
    }
}

// --- world --- //

/// Which world: what the binary builds before anything else runs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedWorld {
    /// The scene, as `--scene` takes it (`world/asset_reviews/city_neighbourhood.bsn`).
    pub scene: String,
    /// The world seed, as `--seed` takes it.
    pub seed: String,
    /// Whether the opening's seeded layout spawns around the scene (off for authored
    /// places).
    #[serde(default = "yes")]
    pub seeded_layout: bool,
}

fn yes() -> bool {
    true
}

impl SavedWorld {
    /// The launch arguments that build this world.
    pub fn world_args(&self) -> Vec<String> {
        let mut args = vec![
            format!("--scene={}", self.scene),
            format!("--seed={}", self.seed),
        ];
        if !self.seeded_layout {
            args.push("--no-seeded-layout".into());
        }
        args
    }
}

pub struct WorldSection;

impl SaveSection for WorldSection {
    const KEY: &'static str = "world";
    const VERSION: u32 = 1;
    type Data = SavedWorld;

    fn save(world: &mut World) -> Option<SavedWorld> {
        let config = world.get_resource::<crate::world_generation::WorldConfig>()?;
        Some(SavedWorld {
            scene: config.scene.clone(),
            seed: config.seed.clone(),
            seeded_layout: !world.contains_resource::<SkipSeededLayout>(),
        })
    }

    /// Nothing to do: the world was built from it at launch.
    fn restore(_: &mut World, _: SavedWorld) {}
}

// --- calendar --- //

/// The calendar's simulation time.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SavedCalendar {
    pub seconds: f32,
}

pub struct CalendarSection;

impl SaveSection for CalendarSection {
    const KEY: &'static str = "calendar";
    const VERSION: u32 = 1;
    type Data = SavedCalendar;

    fn save(world: &mut World) -> Option<SavedCalendar> {
        let calendar = world.get_resource::<crate::calendar::Calendar>()?;
        Some(SavedCalendar {
            seconds: calendar.elapsed.as_secs_f32(),
        })
    }

    fn restore(world: &mut World, saved: SavedCalendar) {
        if let Some(mut calendar) = world.get_resource_mut::<crate::calendar::Calendar>() {
            calendar.elapsed = Duration::from_secs_f32(saved.seconds.max(0.));
        }
    }
}

// --- stubby's first saves --- //

fn json(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// A save in stubby's first format (before the template's): every field at the top
/// level, `version` 1. Its fields become the sections at their first versions. Register
/// with `saves::read_older_saves_with` before `--load` is read.
pub fn read_first_saves(old: Value) -> Result<SaveFile, String> {
    #[derive(Deserialize)]
    struct First {
        version: u32,
        name: String,
        scene: String,
        seed: String,
        #[serde(default = "yes")]
        seeded_layout: bool,
        player: SavedPlayer,
        calendar_seconds: f32,
        #[serde(default)]
        saved_at: u64,
    }
    let first: First = serde_json::from_value(old).map_err(|e| e.to_string())?;
    if first.version != 1 {
        return Err(format!("unknown save version {}", first.version));
    }
    let mut save = SaveFile::new(first.name);
    save.saved_at = first.saved_at;
    let section = |data: Value| SavedSection { version: 1, data };

    save.sections.insert(
        WorldSection::KEY.into(),
        section(json(&SavedWorld {
            scene: first.scene,
            seed: first.seed,
            seeded_layout: first.seeded_layout,
        })?),
    );
    save.sections
        .insert(PlayerPlace::KEY.into(), section(json(&first.player)?));
    save.sections.insert(
        CalendarSection::KEY.into(),
        section(json(&SavedCalendar {
            seconds: first.calendar_seconds,
        })?),
    );
    Ok(save)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped City save opens: it names its world before the app exists.
    #[test]
    fn the_shipped_city_save_reads() {
        let save =
            SaveFile::read(&crate::saves::shipped_dir().join("city_neighbourhood.json")).unwrap();
        let world = save.read_section::<WorldSection>().unwrap().unwrap();
        assert!(!world.seeded_layout);
        assert!(world.scene.ends_with(".bsn"));
        assert!(save.read_section::<PlayerPlace>().unwrap().is_ok());
        assert!(save.read_section::<CalendarSection>().unwrap().is_ok());
        assert_eq!(
            world.world_args(),
            [
                format!("--scene={}", world.scene),
                format!("--seed={}", world.seed),
                "--no-seeded-layout".into()
            ]
        );
    }

    /// A player's quicksave from before the template's format still opens, with
    /// everything it held.
    #[test]
    fn a_first_format_save_still_opens() {
        let dir = std::env::temp_dir().join(format!("stubby-first-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("quicksave.json");
        std::fs::write(
            &path,
            r#"{ "version": 1, "name": "Quicksave",
                 "scene": "world/asset_reviews/city_neighbourhood.bsn", "seed": "42",
                 "seeded_layout": false,
                 "player": { "feet": [46.0, 2.4, 6.0], "yaw_degrees": -15.0, "pitch_degrees": 0.0 },
                 "calendar_seconds": 2137.5, "saved_at": 9 }"#,
        )
        .unwrap();
        let save = SaveFile::read_with(&path, Some(read_first_saves)).unwrap();
        assert_eq!((save.name.as_str(), save.saved_at), ("Quicksave", 9));
        let world = save.read_section::<WorldSection>().unwrap().unwrap();
        assert_eq!(
            (
                world.scene.as_str(),
                world.seed.as_str(),
                world.seeded_layout
            ),
            ("world/asset_reviews/city_neighbourhood.bsn", "42", false)
        );
        let player = save.read_section::<PlayerPlace>().unwrap().unwrap();
        assert_eq!((player.feet, player.yaw_degrees), ([46.0, 2.4, 6.0], -15.0));
        let calendar = save.read_section::<CalendarSection>().unwrap().unwrap();
        assert_eq!(calendar.seconds, 2137.5);
        std::fs::remove_dir_all(dir).ok();
    }

    /// The sections round-trip through a file in a game's world.
    #[test]
    fn the_calendar_saves_and_restores() {
        let mut game = App::new();
        game.add_plugins(crate::saves::SavesPlugin)
            .add_save_section::<CalendarSection>()
            .insert_resource(crate::calendar::Calendar {
                elapsed: Duration::from_secs(2610),
            });
        let save = crate::saves::capture(game.world_mut(), "Test").unwrap();
        let mut later = App::new();
        later
            .add_plugins(crate::saves::SavesPlugin)
            .add_save_section::<CalendarSection>()
            .insert_resource(crate::calendar::Calendar::default());
        crate::saves::restore(later.world_mut(), &save);
        assert_eq!(
            later
                .world()
                .resource::<crate::calendar::Calendar>()
                .elapsed,
            Duration::from_secs(2610)
        );
    }
}
