//! The game's multiplayer glue (add-multiplayer-and-menus 2.2–2.4), ported from the
//! us-outpost-31 template: what stubby's systems replicate, and players' bodies.
//!
//! - Every peer registers the movement inputs (`stubby_player::movement`'s actions on
//!   `MoveControls`) and the player marker, and rolls ahoy's own state back with
//!   `Position` on a misprediction.
//! - The server gives every client that connects a body at the opening, in a ring when
//!   several join. The host's own body is controlled right there; a remote one is
//!   predicted by its owner and interpolated by everyone else.
//! - A client completes its own predicted body (controller, collider) and the camera
//!   follows it; other players' bodies are drawn.
//!
//! The session itself is `stubby_net`. Offline (`NetMode::Offline`) none of this runs.

pub mod building;
pub mod collecting;
pub mod growth;
pub mod inventory;
pub mod joining;
pub mod music;
pub mod racks;
pub mod steam;
pub mod streams;
pub mod time;
use bevy::{ecs::relationship::Relationship, prelude::*};
use bevy_ahoy::{CharacterControllerState, CharacterLook, input::AccumulatedInput, prelude::*};
use bevy_enhanced_input::prelude::{Action, ActionOf};
use serde::{Deserialize, Serialize};
use stubby_net::{
    NetMode, NetPlayer,
    lightyear::prelude::{
        input::{
            InputConfig, InputRegistryExt,
            bei::{InputMarker, InputPlugin as BeiInputPlugin},
        },
        *,
    },
};
use stubby_player::{
    controls::{Player, floor},
    movement::{self, Look, MoveBody, MoveControls, NetworkedMovement, Sprint},
};
use stubby_world::world_generation::WorldConfig;

pub struct MultiplayerPlugin;

impl Plugin for MultiplayerPlugin {
    fn build(&self, app: &mut App) {
        let mode = app
            .world()
            .get_resource::<NetMode>()
            .copied()
            .unwrap_or_default();
        if !mode.is_networked() {
            return;
        }
        info!("Multiplayer: {mode:?}");
        app.insert_resource(NetworkedMovement)
            .add_plugins((
                stubby_net::SessionPlugin,
                ProtocolPlugin,
                ClientPlayersPlugin,
                WorldHandshakePlugin,
                collecting::CollectingPlugin,
                inventory::InventoriesPlugin,
                building::BuildingPlugin,
                streams::StreamsPlugin,
                racks::RacksPlugin,
                time::TimePlugin,
                joining::JoiningPlugin,
                music::MusicPlugin,
                steam::SteamPlugin,
                growth::GrowthPlugin,
            ))
            .add_systems(
                Update,
                rejoin_with_hosts_world.run_if(resource_added::<WorldMismatch>),
            );
        if matches!(
            mode,
            NetMode::Host { .. } | NetMode::Menu | NetMode::Steam { .. }
        ) {
            app.add_plugins(ServerPlayersPlugin);
        }
    }
}

// --- The host's world (design D3) --- //

/// The host's world configuration, replicated to every client: each peer generates the
/// world from it, so only what changes is sent. Sent as its JSON: `WorldConfig` skips
/// empty fields when serialized, which only self-describing formats survive (lightyear's
/// binary one does not; found 2026-11-27, when every client stopped receiving anything).
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostWorld(pub String);

/// This client's world is not the host's: it must regenerate from `host` (the game
/// restarts with it and rejoins; tests only read it).
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct WorldMismatch {
    pub host: WorldConfig,
    /// Where the host is, to rejoin it.
    pub server: Option<core::net::SocketAddr>,
}

/// Every peer: the host publishes its world when its server starts; a client checks it.
pub struct WorldHandshakePlugin;

impl Plugin for WorldHandshakePlugin {
    fn build(&self, app: &mut App) {
        app.component::<HostWorld>().replicate();
        app.add_observer(publish_world).add_observer(check_world);
    }
}

fn publish_world(
    _started: On<Add<server::Started>>,
    config: Option<Res<WorldConfig>>,
    mut commands: Commands,
) {
    let Some(config) = config else {
        return;
    };
    let Ok(json) = serde_json::to_string(&*config) else {
        error!("The world configuration does not serialize; clients cannot check it");
        return;
    };
    commands.spawn((
        Name::new("Host world"),
        HostWorld(json),
        Replicate::to_clients(NetworkTarget::All),
    ));
}

fn check_world(
    added: On<Add<HostWorld>>,
    worlds: Query<&HostWorld, With<client::Remote>>,
    ours: Option<Res<WorldConfig>>,
    clients: Query<&PeerAddr, (With<client::Client>, Without<LinkOf>)>,
    mut commands: Commands,
) {
    let (Ok(HostWorld(json)), Some(ours)) = (worlds.get(added.entity), ours) else {
        return;
    };
    let host: WorldConfig = match serde_json::from_str(json) {
        Ok(host) => host,
        Err(error) => {
            error!("The host's world configuration does not parse: {error}");
            return;
        }
    };
    if host == *ours {
        info!("The host's world is ours (seed {})", host.seed);
        return;
    }
    warn!(
        "The host's world (seed {}) is not ours (seed {}): rejoining with it",
        host.seed, ours.seed
    );
    commands.insert_resource(WorldMismatch {
        host,
        server: clients.iter().next().map(|addr| addr.0),
    });
}

/// Regenerate the host's world by starting afresh with its configuration and rejoining:
/// a fresh process is the one sure way to build a different world.
fn rejoin_with_hosts_world(
    mismatch: Res<WorldMismatch>,
    steam: Option<Res<steam::SteamSession>>,
    mut exit: MessageWriter<AppExit>,
) {
    // Over UDP, by the host's address; over Steam, by its lobby.
    let target = match (mismatch.server, steam::rejoin_lobby(steam.as_deref())) {
        (_, Some(lobby)) => Rejoin::Lobby(lobby),
        (Some(server), None) => Rejoin::Server(server),
        (None, None) => {
            error!("The host's world differs, and how to reach it is unknown: cannot rejoin");
            return;
        }
    };
    let path = std::env::temp_dir().join(format!("stubby-host-world-{}.json", std::process::id()));
    if let Err(error) = mismatch.host.write(&path) {
        error!(
            "Could not save the host's world to {}: {error}",
            path.display()
        );
        return;
    }
    let args = rejoin_args(std::env::args().skip(1), &path, target);
    match std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).args(&args).spawn())
    {
        Ok(_) => {
            info!("Rejoining {target:?} with the host's world");
            exit.write(AppExit::Success);
        }
        Err(error) => error!("Could not restart to rejoin: {error}"),
    }
}

/// The arguments to rejoin `server` with the world saved at `world`: this run's own, less
/// whatever chose the world or the session.
/// Where to rejoin the host: its address (UDP) or its Steam lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejoin {
    Server(core::net::SocketAddr),
    Lobby(u64),
}

pub fn rejoin_args(
    args: impl IntoIterator<Item = String>,
    world: &std::path::Path,
    target: Rejoin,
) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        if arg == "--join" || arg == "--host" || arg == "+connect_lobby" {
            // Their value (an address or port), if one follows, goes too.
            if args.peek().is_some_and(|next| !next.starts_with("--")) {
                args.next();
            }
            continue;
        }
        if ["--seed=", "--scene=", "--world-config="]
            .iter()
            .any(|flag| arg.starts_with(flag))
            || arg == "--steam"
            || arg == "--steam-host"
        {
            continue;
        }
        kept.push(arg);
    }
    kept.push(format!("--world-config={}", world.display()));
    match target {
        Rejoin::Server(server) => {
            kept.push("--join".into());
            kept.push(server.to_string());
        }
        Rejoin::Lobby(lobby) => {
            kept.push("+connect_lobby".into());
            kept.push(lobby.to_string());
        }
    }
    kept
}

/// The server's players: a body for every client that connects.
pub struct ServerPlayersPlugin;

impl Plugin for ServerPlayersPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_connected_player)
            .add_systems(PreUpdate, bind_hosts_body);
    }
}

/// A client's players: its own body predicted and followed, the others drawn.
pub struct ClientPlayersPlugin;

impl Plugin for ClientPlayersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, (bind_predicted_body, send_look).chain())
            .add_systems(Update, show_other_players);
    }
}

/// What every peer registers identically: the inputs, the replicated marker, and the
/// character state rolled back on a mismatch.
pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(BeiInputPlugin::<MoveControls>::new(InputConfig {
            // Other players are interpolated, not predicted: they need no inputs.
            rebroadcast_inputs: false,
            ..default()
        }));
        app.register_input_action::<Movement>()
            .register_input_action::<Jump>()
            .register_input_action::<Crouch>()
            .register_input_action::<Sprint>()
            .register_input_action::<Look>();
        app.component::<NetPlayer>().replicate();
        // ahoy's own state is not sent, but must rewind with Position on rollback.
        app.local_rollback::<CharacterControllerState>();
        app.local_rollback::<AccumulatedInput>();
        app.local_rollback::<CharacterLook>();
    }
}

/// Players beyond the first stand in a ring this far from the opening spot.
const RING_RADIUS_M: f32 = 1.5;

/// Where the `index`th player stands: the opening spot, then a ring around it.
pub fn spawn_spot(index: usize) -> Vec2 {
    let opening = stubby_core::OPENING_SPAWN_XZ;
    if index == 0 {
        return opening;
    }
    let angle = index as f32 * 1.3;
    opening + Vec2::new(angle.cos(), angle.sin()) * RING_RADIUS_M
}

/// A client finished connecting: give it a body. The host's own is controlled here (its
/// camera follows it); a remote one is predicted by its client and interpolated by the
/// others.
fn spawn_connected_player(
    connected: On<Add<Connected>>,
    links: Query<&RemoteId, With<server::ClientOf>>,
    players: Query<(), With<NetPlayer>>,
    ground: Res<stubby_core::GroundHeight>,
    mut commands: Commands,
) {
    let link = connected.entity;
    let Ok(remote) = links.get(link) else {
        return;
    };
    let peer = remote.0;
    let spot = spawn_spot(players.iter().count());
    let feet = floor(&ground, spot.x, spot.y);
    let body = commands.spawn((
        Name::new(format!("Player {peer:?}")),
        NetPlayer(peer),
        movement::body(spot, feet),
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
        ControlledBy {
            owner: link,
            lifetime: Lifetime::SessionBased,
        },
    ));
    let body = body.id();
    movement::spawn_actions(&mut commands, body);
    info!("player {peer:?} joined as {body:?}");
}

/// This client's own body arrived: simulate it here too (predicted), and follow it.
/// The host's own body (its own link's), bound to the camera that drives it once both
/// exist. Either may come first: a `--host` launch connects at startup, before the camera
/// is spawned (found 2026-11-28: such a host had a body it could not move).
fn bind_hosts_body(
    bodies: Query<(Entity, &ControlledBy), (With<NetPlayer>, Without<MoveBody>)>,
    host_links: Query<(), (With<client::Client>, With<server::ClientOf>)>,
    cameras: Query<Entity, With<Player>>,
    mut commands: Commands,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    for (body, owner) in &bodies {
        if host_links.contains(owner.owner) {
            commands.entity(body).insert(MoveBody { camera });
        }
    }
}

/// A client's own (predicted) body, completed and bound to its camera once both exist.
fn bind_predicted_body(
    bodies: Query<Entity, (With<NetPlayer>, With<Predicted>, Without<MoveBody>)>,
    cameras: Query<Entity, With<Player>>,
    mut commands: Commands,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    for body in &bodies {
        commands
            .entity(body)
            .insert((movement::body_parts(), MoveBody { camera }));
    }
}

/// lightyear sends an action's state only once it carries `InputMarker`, which it adds
/// when keys are bound. `Look` has no keys (it is fed from the camera), so the body this
/// machine controls gets the marker here; without it the host never learns where a remote
/// player faces (found 2026-11-27: the client ran toward its camera, the host along -Z).
#[allow(clippy::type_complexity)]
fn send_look(
    looks: Query<
        (Entity, &ActionOf<MoveControls>),
        (With<Action<Look>>, Without<InputMarker<MoveControls>>),
    >,
    local: Query<(), With<MoveBody>>,
    mut commands: Commands,
) {
    for (look, of) in &looks {
        if local.contains(of.get()) {
            commands
                .entity(look)
                .insert(InputMarker::<MoveControls>::default());
        }
    }
}

/// Other players are drawn as a body their size, on hosts and clients alike. (Omar's
/// model replaces it when it exists; today only his gloves and shadow do.)
pub fn show_other_players(
    players: Query<Entity, (With<NetPlayer>, Without<MoveBody>, Without<Mesh3d>)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut commands: Commands,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (radius, height) = movement::BODY_SIZE;
    for player in &players {
        commands.entity(player).insert((
            Mesh3d(meshes.add(Capsule3d::new(radius, height - 2. * radius))),
            MeshMaterial3d(materials.add(Color::srgb(0.55, 0.4, 0.28))),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejoining_over_steam_goes_back_to_the_lobby() {
        let args = ["--steam", "+connect_lobby", "42", "--seed=7"].map(String::from);
        let got = rejoin_args(args, std::path::Path::new("/tmp/w.json"), Rejoin::Lobby(42));
        assert_eq!(got, ["--world-config=/tmp/w.json", "+connect_lobby", "42"]);
    }

    #[test]
    fn rejoining_keeps_this_runs_flags_and_takes_the_hosts_world() {
        let args = [
            "--seed=7",
            "--join",
            "10.0.0.2",
            "--audio-demo",
            "--scene=x.bsn",
        ]
        .map(String::from);
        let server: core::net::SocketAddr = "10.0.0.2:5888".parse().unwrap();
        let got = rejoin_args(
            args,
            std::path::Path::new("/tmp/w.json"),
            Rejoin::Server(server),
        );
        assert_eq!(
            got,
            [
                "--audio-demo",
                "--world-config=/tmp/w.json",
                "--join",
                "10.0.0.2:5888"
            ]
        );
    }
}
