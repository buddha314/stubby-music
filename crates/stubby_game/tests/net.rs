//! Multiplayer in one process (add-multiplayer-and-menus 2.2–2.4), as the us-outpost-31
//! template tests it: a server app and client apps joined by in-process crossbeam links
//! (netcode on top, as over UDP), each with stubby's movement and the game's multiplayer
//! glue. Time is simulated, as lightyear's own test stepper does it: every frame moves
//! one shared instant a tick on, for Bevy (`TimeUpdateStrategy::ManualInstant`) and for
//! lightyear (`mock_instant`'s global clock, through its `test_utils` feature), so a busy
//! machine cannot stretch a frame and nothing waits on the wall clock.
//!
//! What they check: a joining client gets its own body, predicted and bound to its keys;
//! its inputs move the server's copy and prediction agrees, also over a laggy, lossy link;
//! a host plays on its own server and each sees the other's body; the host's world and
//! shared entities reach clients; collecting goes through the host (3.1); the host keeps
//! each player's inventory and the shared storage (3.2).

use core::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use avian3d::prelude::*;
use bevy::{ecs::relationship::Relationship, prelude::*, state::app::StatesPlugin};
use bevy_ahoy::prelude::*;
use bevy_enhanced_input::prelude::*;
use stubby_core::{GroundHeight, LookCapture, PlacedAsset, ScreenMode};
use stubby_game::{
    build::BuildRequest,
    controls::Player,
    movement::{MoveBody, MoveControls, MovementPlugin, NetworkedMovement, Sprint},
    multiplayer::{
        ClientPlayersPlugin, ProtocolPlugin, ServerPlayersPlugin, WorldHandshakePlugin,
        WorldMismatch,
        building::BuildingPlugin,
        collecting::CollectingPlugin,
        inventory::{InventoriesPlugin, Pack},
        joining::{CatchingUp, JoiningPlugin},
        music::{MusicPlugin, MusicSync},
        racks::{Racks, RacksPlugin},
        streams::StreamsPlugin,
        time::{HostClock, TimePlugin},
    },
    net::{
        self, NetMode, NetPlayer,
        lightyear::{crossbeam::CrossbeamIo, link::RecvLinkConditioner, prelude::*},
    },
    resources::{
        CraftCompleted, CraftRequest, HarvestRequest, PlayerInventory, RecipesPlugin, ResourceNode,
        SourceLedger, StorageMove, StorageRequest, Store, lightning_bug_node,
    },
    world_generation::WorldConfig,
};

const SERVER_ADDR: SocketAddr = SocketAddr::new(core::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 5888);
const TICK: Duration = Duration::from_micros(15_625); // 64 Hz

/// The racks of the campfire and the burbler, as their assets describe them.
fn campfire_profiles() -> stubby_game::machine_config::Profiles {
    let rack = |asset: &str| {
        let asset: serde_json::Value = serde_json::from_str(asset).unwrap();
        serde_json::from_value(asset["configure"].clone()).unwrap()
    };
    std::collections::HashMap::from([
        (
            "campfire".to_owned(),
            rack(include_str!(
                "../../../assets/structures/campfire/asset.json"
            )),
        ),
        (
            "mudpit_burbler".to_owned(),
            rack(include_str!(
                "../../../assets/machines/mudpit_burbler/asset.json"
            )),
        ),
    ])
    .into()
}

/// The shipped world with `seed`.
fn world(seed: u64) -> WorldConfig {
    let mut config = WorldConfig::shipped();
    config.seed = seed.to_string();
    config
}

/// What every peer has: headless Bevy, networked physics, a camera to look through, and
/// stubby's movement with the game's protocol. The world is seed 42 unless a test changes it.
fn peer(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        StatesPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::input::InputPlugin,
        bevy::scene::ScenePlugin,
        net::physics_plugins(mode),
    ))
    // Built things load their model as a world asset.
    .init_asset::<bevy::world_serialization::WorldAsset>()
    // The stream tools' icons, materials and labels.
    .init_asset::<Image>()
    .init_asset::<StandardMaterial>()
    .init_asset::<Font>()
    // A segment costs 6 reeds, as the rules say.
    .insert_resource(stubby_streams::SegmentCost(vec![("reed".into(), 6)]))
    // The campfire's rack, as its asset describes it.
    .insert_resource(campfire_profiles())
    // The calendar, the speed keys and the game's speed.
    .add_plugins(stubby_game::calendar::CalendarPlugin)
    .init_resource::<GlobalAmbientLight>()
    .init_resource::<GroundHeight>()
    .insert_resource(LookCapture(true))
    .init_resource::<ScreenMode>()
    .insert_resource(NetworkedMovement)
    .insert_resource(world(42));
    let ground = GroundHeight::default();
    app.world_mut().spawn((
        Player::on(&ground),
        stubby_game::controls::spawn_transform(&ground),
    ));
    app
}

struct Session {
    server: App,
    clients: Vec<App>,
    server_entity: Entity,
    /// One session at a time: lightyear's mock clock is one for the whole process.
    /// Held until the session ends.
    _serial: std::sync::MutexGuard<'static, ()>,
    /// The simulated instant every app is at.
    now: bevy::platform::time::Instant,
}

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

thread_local! {
    /// This thread has a session alive: a second would wait on the lock forever.
    static IN_SESSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Drop for Session {
    fn drop(&mut self) {
        IN_SESSION.with(|alive| alive.set(false));
    }
}

impl Session {
    /// A server app with the game's networking, before it listens.
    fn server_app(host: bool) -> App {
        let mut server = peer(NetMode::Host { port: 0 });
        server.add_plugins(net::ServerSessionPlugin);
        if host {
            server.add_plugins(net::ClientSessionPlugin);
        }
        server.add_plugins((
            net::PhysicsReplicationPlugin,
            net::SharedEntitiesPlugin,
            ProtocolPlugin,
            WorldHandshakePlugin,
            ServerPlayersPlugin,
            MovementPlugin,
            RecipesPlugin::default(),
            CollectingPlugin,
            InventoriesPlugin,
            BuildingPlugin,
            StreamsPlugin,
            (
                RacksPlugin,
                TimePlugin,
                JoiningPlugin,
                MusicPlugin,
                // The pause menu, the lobby in a session (6.1).
                stubby_game::pause_menu::PauseMenuPlugin,
                stubby_game::multiplayer::growth::GrowthPlugin,
            ),
            // The stream tools, which lay locally unless the host decides.
            stubby_streams::StreamBuildPlugin::<PlayerInventory>::default(),
            // Each machine's rack plays into this peer's own engine (4.1).
            stubby_game::rack::RackEnginePlugin,
            // The host's saves: every player's pack and place (add-per-player-saves).
            (
                stubby_game::saves::SavesPlugin,
                stubby_game::save_sections::SaveSectionsPlugin,
            ),
        ));
        server
    }

    /// A client app with the game's networking, before it connects.
    fn client_app(seed: u64) -> App {
        let mut client = peer(NetMode::Join {
            server: SERVER_ADDR,
        });
        client.insert_resource(world(seed));
        client.add_plugins((
            net::ClientSessionPlugin,
            net::PhysicsReplicationPlugin,
            net::SharedEntitiesPlugin,
            ProtocolPlugin,
            WorldHandshakePlugin,
            ClientPlayersPlugin,
            MovementPlugin,
            RecipesPlugin::default(),
            CollectingPlugin,
            InventoriesPlugin,
            BuildingPlugin,
            StreamsPlugin,
            (
                RacksPlugin,
                TimePlugin,
                JoiningPlugin,
                MusicPlugin,
                // The pause menu, the lobby in a session (6.1).
                stubby_game::pause_menu::PauseMenuPlugin,
                stubby_game::multiplayer::growth::GrowthPlugin,
            ),
            // The stream tools, which lay locally unless the host decides.
            stubby_streams::StreamBuildPlugin::<PlayerInventory>::default(),
            // Each machine's rack plays into this peer's own engine (4.1).
            stubby_game::rack::RackEnginePlugin,
        ));
        client.finish();
        client.cleanup();
        client
    }

    /// A server, plus (with `host`) a player of its own.
    fn new(host: bool) -> Self {
        assert!(
            !IN_SESSION.with(|alive| alive.replace(true)),
            "one Session per test at a time: drop the first (or split the test) before \
             starting another, or it waits on the lock forever"
        );
        // A failed test poisons the lock; the next session still runs.
        let serial = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut server = Self::server_app(host);
        let server_entity = server.world_mut().spawn(net::server_endpoint(false)).id();
        server.finish();
        server.cleanup();
        server.world_mut().trigger(server::Start {
            entity: server_entity,
        });
        if host {
            let local = server
                .world_mut()
                .spawn((
                    client::Client,
                    LinkOf {
                        endpoint: server_entity,
                    },
                    Link::default(),
                    Linked,
                ))
                .id();
            server
                .world_mut()
                .trigger(client::Connect { entity: local });
        }
        Self {
            server,
            clients: Vec::new(),
            server_entity,
            _serial: serial,
            now: bevy::platform::time::Instant::now(),
        }
    }

    /// A client joining over an in-process link, optionally laggy and lossy.
    fn join(&mut self, conditions: Option<LinkConditionerConfig>) -> usize {
        self.join_with_seed(conditions, 42)
    }

    fn join_with_seed(&mut self, conditions: Option<LinkConditionerConfig>, seed: u64) -> usize {
        let client_id = 100 + self.clients.len() as u64;
        self.join_as(conditions, seed, client_id)
    }

    /// A client joining as netcode client `client_id`: the same id is the same player to
    /// the host's saves.
    fn join_as(
        &mut self,
        conditions: Option<LinkConditionerConfig>,
        seed: u64,
        client_id: u64,
    ) -> usize {
        let id = self.clients.len();
        let mut client = Self::client_app(seed);
        let (client_io, server_io) = CrossbeamIo::new_pair();
        let link = || match &conditions {
            Some(c) => Link::default().with_conditioner(RecvLinkConditioner::new(c.clone())),
            None => Link::default(),
        };
        let entity = client
            .world_mut()
            .spawn((net::client_endpoint(SERVER_ADDR, client_id), client_io))
            .insert(link())
            .id();
        self.server.world_mut().spawn((
            LinkOf {
                endpoint: self.server_entity,
            },
            link(),
            PeerAddr(SocketAddr::new(
                Ipv4Addr::LOCALHOST.into(),
                6000 + id as u16,
            )),
            Linked,
            server_io,
        ));
        client.world_mut().trigger(client::Connect { entity });
        self.clients.push(client);
        id
    }

    /// `n` frames, each a tick of simulated time for every app and for lightyear.
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.now += TICK;
            mock_instant::global::MockClock::advance(TICK);
            let at = || bevy::time::TimeUpdateStrategy::ManualInstant(self.now);
            for client in &mut self.clients {
                client.insert_resource(at());
                client.update();
            }
            self.server.insert_resource(at());
            self.server.update();
        }
    }
    /// Simulated seconds in which only the clients run: a host that is not answering.
    fn clients_alone(&mut self, seconds: f32) {
        for _ in 0..(seconds / TICK.as_secs_f32()).round() as usize {
            self.now += TICK;
            mock_instant::global::MockClock::advance(TICK);
            for client in &mut self.clients {
                client.insert_resource(bevy::time::TimeUpdateStrategy::ManualInstant(self.now));
                client.update();
            }
        }
    }

    /// Frames until `done`, for at most `seconds` of simulated time.
    fn until(&mut self, seconds: f32, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let frames = (seconds / TICK.as_secs_f32()).ceil() as usize;
        for _ in 0..frames {
            if done(self) {
                return;
            }
            self.frames(1);
        }
        assert!(done(self), "timed out waiting for {what}");
    }
    fn seconds(&mut self, s: f32) {
        self.frames((s / TICK.as_secs_f32()).round() as usize);
    }
}

/// The body `app` controls, once it has one.
fn local_body(app: &mut App) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, (With<MoveBody>, With<CharacterController>)>()
        .iter(world)
        .next()
}

fn position(app: &App, entity: Entity) -> Vec3 {
    app.world().get::<Position>(entity).unwrap().0
}

fn server_body(server: &mut App, peer: PeerId) -> Entity {
    let world = server.world_mut();
    world
        .query::<(Entity, &NetPlayer)>()
        .iter(world)
        .find(|(_, p)| p.0 == peer)
        .map(|(e, _)| e)
        .expect("the server has the player")
}

fn peer_of(app: &App, body: Entity) -> PeerId {
    app.world().get::<NetPlayer>(body).unwrap().0
}

/// Hold `A` on `body`'s action (as if a key were held), or release it.
fn hold<A: InputAction>(app: &mut App, body: Entity, value: Option<impl Into<ActionValue>>) {
    let world = app.world_mut();
    let action = world
        .query::<(Entity, &ActionOf<MoveControls>, Has<Action<A>>)>()
        .iter(world)
        .find(|(_, of, is_a)| *is_a && of.get() == body)
        .map(|(e, _, _)| e)
        .expect("the body has the action");
    let mock = match value {
        Some(v) => ActionMock::new(TriggerState::Fired, v, MockSpan::Manual),
        None => ActionMock::new(
            TriggerState::None,
            ActionValue::zero(A::Output::DIM),
            MockSpan::Manual,
        ),
    };
    world.entity_mut(action).insert(mock);
}

fn joined(session: &mut Session, client: usize) -> Entity {
    session.until(5.0, "the client's predicted body", |s| {
        local_body(&mut s.clients[client]).is_some()
    });
    local_body(&mut session.clients[client]).unwrap()
}

#[test]
fn a_joining_client_gets_its_own_predicted_bound_body() {
    let mut session = Session::new(false);
    session.join(None);
    let body = joined(&mut session, 0);
    session.seconds(0.3);
    let client = &mut session.clients[0];
    assert!(client.world().get::<Predicted>(body).is_some(), "predicted");
    let world = client.world_mut();
    let bound = world
        .query_filtered::<&ActionOf<MoveControls>, With<Bindings>>()
        .iter(world)
        .filter(|of| of.get() == body)
        .count();
    assert_eq!(
        bound, 4,
        "Movement, Jump, Crouch and Sprint are bound (Look is fed from the camera)"
    );
    let peer = peer_of(client, body);
    let on_server = server_body(&mut session.server, peer);
    assert!(
        session.server.world().get::<MoveBody>(on_server).is_none(),
        "the server does not steer a remote player's body"
    );
}

#[test]
fn client_input_moves_the_server_body_and_prediction_agrees() {
    let mut session = Session::new(false);
    session.join(None);
    let body = joined(&mut session, 0);
    session.seconds(0.5); // stand still while the timelines sync
    let peer = peer_of(&session.clients[0], body);
    let on_server = server_body(&mut session.server, peer);
    let start = position(&session.server, on_server);

    // The camera faces 75 degrees from -Z at spawn: the server agrees only if the client's
    // Look reaches it (it once did not; see multiplayer::send_look).
    hold::<Movement>(&mut session.clients[0], body, Some(Vec2::Y));
    hold::<Sprint>(&mut session.clients[0], body, Some(true));
    session.seconds(1.0);
    hold::<Movement>(&mut session.clients[0], body, None::<Vec2>);
    hold::<Sprint>(&mut session.clients[0], body, None::<bool>);
    session.seconds(1.5); // stop, and let the server's last state arrive

    let server_at = position(&session.server, on_server);
    let client_at = position(&session.clients[0], body);
    let moved = server_at - start;
    assert!(
        Vec2::new(moved.x, moved.z).length() > 5.0,
        "the server ran it (sprint arrives too): {moved:?}"
    );
    assert!(
        server_at.distance(client_at) < 0.1,
        "prediction agrees: server {server_at:?}, client {client_at:?}"
    );
}

#[test]
fn prediction_converges_over_a_laggy_lossy_link() {
    let mut session = Session::new(false);
    session.join(Some(LinkConditionerConfig {
        incoming_latency: Duration::from_millis(50),
        incoming_jitter: Duration::from_millis(10),
        good_loss: 0.03,
        ..default()
    }));
    let body = joined(&mut session, 0);
    session.seconds(0.8);
    let peer = peer_of(&session.clients[0], body);
    let on_server = server_body(&mut session.server, peer);
    let start = position(&session.server, on_server);

    hold::<Movement>(&mut session.clients[0], body, Some(Vec2::new(0.6, 0.8)));
    session.seconds(0.6);
    hold::<Jump>(&mut session.clients[0], body, Some(true));
    session.seconds(0.1);
    hold::<Jump>(&mut session.clients[0], body, None::<bool>);
    session.seconds(0.6);
    hold::<Movement>(&mut session.clients[0], body, None::<Vec2>);
    session.seconds(2.0);

    let server_at = position(&session.server, on_server);
    let client_at = position(&session.clients[0], body);
    assert!(
        server_at.distance(start) > 3.0,
        "it moved: {start:?} -> {server_at:?}"
    );
    assert!(
        server_at.distance(client_at) < 0.1,
        "converged: server {server_at:?}, client {client_at:?}"
    );
}

#[test]
fn a_host_plays_on_its_own_server_while_a_client_joins() {
    let mut session = Session::new(true);
    session.until(3.0, "the host's own body", |s| {
        local_body(&mut s.server).is_some()
    });
    let host_body = local_body(&mut session.server).unwrap();
    session.join(None);
    let client_body = joined(&mut session, 0);
    session.seconds(0.5);

    let start = position(&session.server, host_body);
    hold::<Movement>(&mut session.server, host_body, Some(Vec2::Y));
    session.seconds(0.8);
    hold::<Movement>(&mut session.server, host_body, None::<Vec2>);
    session.seconds(1.0);
    assert!(
        position(&session.server, host_body).distance(start) > 2.0,
        "the host walks"
    );

    // The client sees the host's body (interpolated), and the host the client's.
    let host_peer = peer_of(&session.server, host_body);
    let world = session.clients[0].world_mut();
    let seen = world
        .query::<(Entity, &NetPlayer)>()
        .iter(world)
        .find(|(_, p)| p.0 == host_peer)
        .map(|(e, _)| e)
        .expect("the client sees the host's body");
    assert!(
        session.clients[0]
            .world()
            .get::<Interpolated>(seen)
            .is_some()
    );
    let client_peer = peer_of(&session.clients[0], client_body);
    server_body(&mut session.server, client_peer);

    // The camera follows each player's own body.
    let camera_of = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, With<Player>>()
            .iter(world)
            .next()
            .unwrap()
            .translation
    };
    let host_camera = camera_of(&mut session.server);
    let host_at = position(&session.server, host_body);
    assert!(
        Vec2::new(host_camera.x - host_at.x, host_camera.z - host_at.z).length() < 0.05,
        "the host's camera is at its body"
    );
}

#[test]
fn a_client_learns_the_hosts_world_and_notices_when_it_differs() {
    let mut session = Session::new(false);
    session.join(None); // seed 42, as the host
    session.join_with_seed(None, 7);
    joined(&mut session, 0);
    joined(&mut session, 1);
    session.until(3.0, "the host's world at the second client", |s| {
        s.clients[1].world().contains_resource::<WorldMismatch>()
    });
    let mismatch = session.clients[1].world().resource::<WorldMismatch>();
    assert_eq!(mismatch.host.seed, "42", "the host's world, to rejoin with");
    assert!(
        !session.clients[0]
            .world()
            .contains_resource::<WorldMismatch>(),
        "the same world needs nothing"
    );
}

/// Something only a peer's own copy has, to see that adoption moved it over. Adoption
/// clones components, so it must be `Clone`: one that is not is silently left behind.
#[derive(Component, Clone)]
struct Looks;

fn spawn_shared_cube(app: &mut App, interpolated: bool) {
    app.world_mut().spawn((
        net::Shared { interpolated },
        net::NetKey(1),
        Looks,
        RigidBody::Dynamic,
        Collider::cuboid(1.0, 1.0, 1.0),
        Transform::from_xyz(3.0, 4.0, 0.0),
    ));
}

#[test]
fn a_shared_entity_is_simulated_by_the_host_and_adopted_by_clients() {
    for interpolated in [false, true] {
        let mut session = Session::new(false);
        spawn_shared_cube(&mut session.server, interpolated);
        let client = session.join(None);
        spawn_shared_cube(&mut session.clients[client], interpolated);
        joined(&mut session, client);
        session.seconds(2.0); // it falls and lands

        let world = session.clients[client].world_mut();
        let cubes: Vec<(Vec3, bool, bool, Option<RigidBody>)> = world
            .query::<(
                &net::NetKey,
                &Position,
                Has<Looks>,
                Has<Collider>,
                Option<&RigidBody>,
            )>()
            .iter(world)
            .map(|(_, p, looks, collider, body)| (p.0, looks, collider, body.copied()))
            .collect();
        assert_eq!(cubes.len(), 1, "one cube on the client, not two: {cubes:?}");
        let (at, looks, collider, body) = cubes[0];
        assert!(looks && collider, "the local copy's components moved over");
        let expected = if interpolated {
            RigidBody::Kinematic
        } else {
            RigidBody::Dynamic
        };
        assert_eq!(body, Some(expected));

        let world = session.server.world_mut();
        let on_server = world
            .query_filtered::<&Position, With<net::NetKey>>()
            .single(world)
            .unwrap()
            .0;
        assert!(on_server.y < 1.5, "it fell on the host: {on_server:?}");
        assert!(
            at.distance(on_server) < 0.1,
            "interpolated={interpolated}: client {at:?}, host {on_server:?}"
        );
    }
}

/// A host that also has the client role (the main menu's launch) keeps simulating its own
/// shared entities: they are the original, not a copy waiting for a host.
#[test]
fn a_host_keeps_simulating_its_own_shared_entities() {
    let mut session = Session::new(true);
    spawn_shared_cube(&mut session.server, false);
    session.until(3.0, "the host's own body", |s| {
        local_body(&mut s.server).is_some()
    });
    session.join(None);
    joined(&mut session, 0);
    session.seconds(2.0);
    let world = session.server.world_mut();
    let (at, disabled) = world
        .query_filtered::<(&Position, Has<RigidBodyDisabled>), With<net::NetKey>>()
        .single(world)
        .unwrap();
    assert!(!disabled, "the host's own cube is not frozen");
    assert!(at.0.y < 1.5, "it fell on the host: {:?}", at.0);
}

/// Every peer generates the world itself (design D3), so generation must be exact: the
/// same configuration gives the same placements and the same keys, and another seed does
/// not.
#[test]
fn the_same_world_generates_the_same_placements_and_keys() {
    let layout = |seed: u64| {
        world(seed)
            .resolve_layout(&[])
            .expect("the opening resolves")
    };
    let keys = |seed: u64| -> Vec<net::NetKey> {
        layout(seed)
            .placements
            .iter()
            .map(|p| net::NetKey::of(serde_json::to_string(&p.key).unwrap().as_bytes()))
            .collect()
    };
    let (a, b) = (layout(42), layout(42));
    assert!(!a.placements.is_empty(), "the opening places things");
    assert_eq!(a, b, "two generations from one configuration agree");
    assert_eq!(keys(42), keys(42), "and so do their keys");
    let distinct: std::collections::HashSet<_> = keys(42).into_iter().collect();
    assert_eq!(
        distinct.len(),
        a.placements.len(),
        "every placement has its own key"
    );
    assert_ne!(
        layout(42).placements,
        layout(7).placements,
        "another seed, another world"
    );
}

/// The opening's lightning bug `index` at `at`, on one peer (every peer builds its own
/// copy of the world; the instance name pairs them).
fn spawn_bug(app: &mut App, index: usize, at: Vec3) {
    app.world_mut()
        .spawn((lightning_bug_node(index), Transform::from_translation(at)));
}

fn bug(app: &mut App, index: usize) -> ResourceNode {
    let name = lightning_bug_node(index).instance;
    let world = app.world_mut();
    world
        .query::<&ResourceNode>()
        .iter(world)
        .find(|node| node.instance == name)
        .cloned()
        .expect("the bug is in this world")
}

fn square_waves(app: &App) -> u32 {
    app.world()
        .resource::<PlayerInventory>()
        .items
        .quantity("square_wave")
}

/// Collecting in a shared world (3.1): a client's harvest is the host's decision. In
/// reach, the source is depleted for everyone (a late joiner too) and only the collector
/// gets the yields; out of reach, nothing happens; the host returns it to everyone.
#[test]
fn a_client_collects_through_the_host() {
    let mut session = Session::new(false);
    session.join(None);
    let body = joined(&mut session, 0);
    let peer = peer_of(&session.clients[0], body);
    let on_host = server_body(&mut session.server, peer);
    let at = position(&session.server, on_host);
    for app in [&mut session.server, &mut session.clients[0]] {
        spawn_bug(app, 0, at + Vec3::X);
        spawn_bug(app, 1, at + Vec3::X * 50.0);
    }
    let (client_before, host_before) = (
        square_waves(&session.clients[0]),
        square_waves(&session.server),
    );

    for index in [0, 1] {
        let source = bug(&mut session.clients[0], index).source_object();
        session.clients[0]
            .world_mut()
            .write_message(HarvestRequest {
                source,
                now: Default::default(),
            });
    }
    session.until(3.0, "the bug's yields at the client", |s| {
        square_waves(&s.clients[0]) == client_before + 2
    });
    session.seconds(0.5);
    assert_eq!(
        square_waves(&session.clients[0]),
        client_before + 2,
        "once, and not the far bug"
    );
    assert_eq!(
        square_waves(&session.server),
        host_before,
        "the yields are the collector's"
    );
    assert!(
        bug(&mut session.server, 0).collected,
        "depleted in the host's world"
    );
    assert!(
        !bug(&mut session.server, 1).collected,
        "out of reach: refused"
    );
    assert!(
        bug(&mut session.clients[0], 0).collected,
        "and in the client's"
    );

    let late = session.join(None);
    joined(&mut session, late);
    spawn_bug(&mut session.clients[late], 0, at + Vec3::X);
    session.until(3.0, "the depleted bug at a late joiner", |s| {
        bug(&mut s.clients[late], 0).collected
    });

    // The host's clock returns it (here, by hand): everyone sees it back.
    session.server.world_mut().resource_mut::<SourceLedger>().0 = Default::default();
    session.until(3.0, "the bug back at every client", |s| {
        !bug(&mut s.clients[0], 0).collected && !bug(&mut s.clients[late], 0).collected
    });
}

/// The client's pack, on the host.
fn pack_on_host(session: &mut Session, client: usize) -> Entity {
    let world = session.clients[client].world_mut();
    let me = world
        .query_filtered::<&LocalId, With<client::Client>>()
        .single(world)
        .unwrap()
        .0;
    let world = session.server.world_mut();
    world
        .query::<(Entity, &Pack)>()
        .iter(world)
        .find(|(_, pack)| pack.owner == me)
        .map(|(e, _)| e)
        .expect("the host keeps the client's pack")
}

fn held(app: &App, item: &str) -> u32 {
    app.world()
        .resource::<PlayerInventory>()
        .items
        .quantity(item)
}

/// The barrel a test builds, everywhere.
fn barrel(app: &mut App) -> Option<(Entity, String)> {
    let world = app.world_mut();
    world
        .query::<(Entity, &PlacedAsset, Has<Store>)>()
        .iter(world)
        .find(|(_, placed, store)| placed.asset == "storage_barrel" && *store)
        .map(|(e, placed, _)| (e, placed.instance.clone()))
}

fn stored(app: &mut App, item: &str) -> u32 {
    barrel(app).map_or(0, |(e, _)| {
        app.world().get::<Store>(e).unwrap().0.quantity(item)
    })
}

fn moving(store: &str, direction: StorageMove, quantity: u32) -> StorageRequest {
    StorageRequest {
        store: store.into(),
        item: "square_wave".into(),
        quantity,
        direction,
    }
}

/// Each player carries their own inventory, kept by the host and seen only by its owner.
/// A client builds a storage barrel through the host (paid from its pack, shown to
/// everyone, a late joiner too), and anyone may store in it and take from it; the host
/// decides every move (3.2, 3.3).
#[test]
fn a_built_barrel_is_shared_storage_the_host_keeps() {
    let mut session = Session::new(true);
    let (a, b) = (session.join(None), session.join(None));
    let body = joined(&mut session, a);
    joined(&mut session, b);
    session.seconds(0.5);
    for client in [a, b] {
        let world = session.clients[client].world_mut();
        let packs = world.query::<&Pack>().iter(world).count();
        assert_eq!(packs, 1, "a client sees its own pack, no one else's");
    }

    // A builds a barrel beside itself, paid with its reeds.
    let on_host = server_body(&mut session.server, peer_of(&session.clients[a], body));
    let at = position(&session.server, on_host) + Vec3::X * 2.0;
    let reeds = held(&session.clients[a], "reed");
    session.clients[a].world_mut().write_message(BuildRequest {
        buildable: "storage_barrel".into(),
        place: Transform::from_translation(at),
        segment: None,
    });
    session.until(3.0, "the barrel everywhere", |s| {
        barrel(&mut s.server).is_some()
            && barrel(&mut s.clients[a]).is_some()
            && barrel(&mut s.clients[b]).is_some()
    });
    assert_eq!(
        held(&session.clients[a], "reed"),
        reeds - 15,
        "paid from A's pack"
    );
    let (_, store) = barrel(&mut session.server).unwrap();

    // The host gives A three square waves (a harvest, say): A sees them.
    let pack = pack_on_host(&mut session, a);
    let before = held(&session.clients[a], "square_wave");
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&[stubby_recipes::Stack {
            item: "square_wave".into(),
            quantity: 3,
        }])
        .unwrap();
    session.until(3.0, "A's new square waves", |s| {
        held(&s.clients[a], "square_wave") == before + 3
    });

    // A stores two: everyone sees them in the barrel.
    session.clients[a]
        .world_mut()
        .write_message(moving(&store, StorageMove::Store, 2));
    session.until(3.0, "the stored square waves everywhere", |s| {
        stored(&mut s.server, "square_wave") == 2
            && stored(&mut s.clients[a], "square_wave") == 2
            && stored(&mut s.clients[b], "square_wave") == 2
            && held(&s.clients[a], "square_wave") == before + 1
    });

    // The host's own player takes one. B, sent off 15 m on the host, is out of reach:
    // refused.
    let b_body = local_body(&mut session.clients[b]).unwrap();
    let b_on_host = server_body(&mut session.server, peer_of(&session.clients[b], b_body));
    session
        .server
        .world_mut()
        .get_mut::<Position>(b_on_host)
        .unwrap()
        .0 += Vec3::NEG_X * 15.0;
    session
        .server
        .world_mut()
        .write_message(moving(&store, StorageMove::Take, 1));
    session.clients[b]
        .world_mut()
        .write_message(moving(&store, StorageMove::Take, 1));
    session.until(3.0, "the host's take, and B's refusal", |s| {
        stored(&mut s.clients[a], "square_wave") == 1
            && s.clients[b]
                .world()
                .resource::<PlayerInventory>()
                .feedback
                .contains("Too far")
    });

    // Taking what is not there is refused, and nothing moves.
    session.clients[a]
        .world_mut()
        .write_message(moving(&store, StorageMove::Take, 5));
    session.until(3.0, "the host's refusal at A", |s| {
        s.clients[a]
            .world()
            .resource::<PlayerInventory>()
            .feedback
            .contains("need 5")
    });
    assert_eq!(held(&session.clients[a], "square_wave"), before + 1);
    assert_eq!(stored(&mut session.server, "square_wave"), 1);

    // A late joiner finds the barrel and what is in it.
    let late = session.join(None);
    joined(&mut session, late);
    session.until(3.0, "the barrel at a late joiner", |s| {
        stored(&mut s.clients[late], "square_wave") == 1
    });
}

/// Crafts reported at a peer.
#[derive(Resource, Default)]
struct Crafts(usize);

fn count_crafts(mut done: MessageReader<CraftCompleted>, mut crafts: ResMut<Crafts>) {
    crafts.0 += done.read().count();
}

/// A client's craft is the host's: it is made from the client's pack on the host.
#[test]
fn a_client_crafts_from_the_pack_the_host_keeps() {
    let mut session = Session::new(false);
    session.join(None);
    joined(&mut session, 0);
    let catalog = stubby_recipes::rules::shipped_catalog().unwrap();
    let recipe = catalog.recipes().next().unwrap().clone();
    let bpm = recipe.bpm.map(|range| (range.min + range.max) as f32 / 2.0);
    let pack = pack_on_host(&mut session, 0);
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&recipe.inputs)
        .unwrap();
    let output = recipe.outputs[0].item.clone();
    session.until(3.0, "the ingredients at the client", |s| {
        recipe
            .inputs
            .iter()
            .all(|stack| held(&s.clients[0], &stack.item) >= stack.quantity)
    });
    let before = held(&session.clients[0], &output);
    let host_before = held(&session.server, &output);
    // A campfire beside the player, on both peers.
    let body = local_body(&mut session.clients[0]).unwrap();
    let on_host = server_body(&mut session.server, peer_of(&session.clients[0], body));
    let fire_at = position(&session.server, on_host) + Vec3::X * 2.;
    for app in [&mut session.server, &mut session.clients[0]] {
        app.world_mut().spawn((
            PlacedAsset {
                asset: "campfire".into(),
                model: String::new(),
                instance: "campfire-built-1".into(),
            },
            Transform::from_translation(fire_at),
        ));
    }
    // Without a bench, or away from it, the host refuses.
    session.clients[0].world_mut().write_message(CraftRequest {
        recipe: recipe.id.clone(),
        bpm,
        bench: None,
    });
    session.until(3.0, "the refusal without a bench", |s| {
        s.clients[0]
            .world()
            .resource::<PlayerInventory>()
            .feedback
            .contains("bench")
    });
    session.clients[0]
        .init_resource::<Crafts>()
        .add_systems(Update, count_crafts);

    // At the bench, but its fire is out on the host: refused.
    session.clients[0].world_mut().write_message(CraftRequest {
        recipe: recipe.id.clone(),
        bpm,
        bench: Some("campfire-built-1".into()),
    });
    session.until(3.0, "the refusal at a cold bench", |s| {
        s.clients[0]
            .world()
            .resource::<PlayerInventory>()
            .feedback
            .contains("fire is out")
    });
    // Lit on the host, at a tempo in range: made at the host's tempo, whatever the client
    // reports (here, none).
    let fire = {
        let world = session.server.world_mut();
        world
            .query::<(Entity, &PlacedAsset)>()
            .iter(world)
            .find(|(_, p)| p.instance == "campfire-built-1")
            .unwrap()
            .0
    };
    session.server.world_mut().entity_mut(fire).insert((
        stubby_core::CraftBench,
        stubby_core::AssetClock {
            engine: stubby_audio::ModuleId(0),
            clock: 0,
            bpm: bpm.unwrap_or(120.),
        },
    ));
    session.clients[0].world_mut().write_message(CraftRequest {
        recipe: recipe.id.clone(),
        bpm: None,
        bench: Some("campfire-built-1".into()),
    });
    session.until(3.0, "the craft at the client", |s| {
        held(&s.clients[0], &output) == before + recipe.outputs[0].quantity
    });
    let on_host = session.server.world().get::<Pack>(pack).unwrap();
    assert_eq!(
        on_host.items.quantity(&output),
        before + recipe.outputs[0].quantity,
        "made on the host, from the pack it keeps"
    );
    assert_eq!(
        held(&session.server, &output),
        host_before,
        "not in the host player's own inventory"
    );
    session.seconds(0.5);
    assert_eq!(
        session.clients[0].world().resource::<Crafts>().0,
        1,
        "one craft, the host's: the client does not also craft locally"
    );
    assert!(
        session.clients[0]
            .world()
            .resource::<PlayerInventory>()
            .feedback
            .starts_with("Crafted"),
        "the host's word reaches the player"
    );
}

/// The opening's burbler, on one peer.
fn spawn_burbler(app: &mut App, at: Vec3) {
    app.world_mut().spawn((
        PlacedAsset {
            asset: "mudpit_burbler".into(),
            model: String::new(),
            instance: "mudpit_burbler-1".into(),
        },
        stubby_core::AssetState::default(),
        Transform::from_translation(at),
    ));
}

fn burbler(app: &mut App) -> (Entity, bool) {
    let world = app.world_mut();
    world
        .query::<(Entity, &PlacedAsset, &stubby_core::AssetState)>()
        .iter(world)
        .find(|(_, p, _)| p.asset == "mudpit_burbler")
        .map(|(e, _, s)| (e, s.stream_connected))
        .unwrap()
}

/// The streams on a peer: (key, first, last, laid from a burbler, laid from a stream,
/// end used), in key order.
fn streams(app: &mut App) -> Vec<(u64, u32, u32, bool, bool, bool)> {
    let world = app.world_mut();
    let mut found: Vec<_> = world
        .query::<&stubby_streams::LaidStream>()
        .iter(world)
        .map(|s| {
            (
                s.key(),
                s.first,
                s.last,
                matches!(s.upstream, Some(stubby_streams::PortOwner::Burbler(_))),
                matches!(s.upstream, Some(stubby_streams::PortOwner::Stream(_))),
                s.end_used,
            )
        })
        .collect();
    found.sort();
    found
}

fn straight(from: Vec3, to: Vec3) -> stubby_streams::Path {
    stubby_streams::Path::from_points([from, from.lerp(to, 1. / 3.), from.lerp(to, 2. / 3.), to])
}

/// Streams are laid and dismantled through the host (3.3): paid from and refunded to the
/// player's pack, laid on from a burbler and from a stream's end, the same on every peer
/// (a late joiner too), and split by a dismantle everywhere.
#[test]
fn streams_are_laid_and_dismantled_through_the_host() {
    let mut session = Session::new(false);
    let a = session.join(None);
    let body = joined(&mut session, a);
    let on_host = server_body(&mut session.server, peer_of(&session.clients[a], body));
    let at = position(&session.server, on_host) + Vec3::X;
    for app in [&mut session.server, &mut session.clients[a]] {
        spawn_burbler(app, at);
    }
    let reeds = held(&session.clients[a], "reed");

    // Two segments from the burbler, then two more from that stream's end.
    let (from_burbler, _) = burbler(&mut session.clients[a]);
    session.clients[a]
        .world_mut()
        .write_message(stubby_streams::LayRequest {
            path: straight(at, at + Vec3::X * 8.),
            segments: 2,
            upstream: stubby_streams::PortOwner::Burbler(from_burbler),
            joins: false,
        });
    session.until(3.0, "the first stream at A", |s| {
        streams(&mut s.clients[a]).len() == 1
    });
    let first = {
        let world = session.clients[a].world_mut();
        world
            .query_filtered::<Entity, With<stubby_streams::LaidStream>>()
            .single(world)
            .unwrap()
    };
    session.clients[a]
        .world_mut()
        .write_message(stubby_streams::LayRequest {
            path: straight(at + Vec3::X * 8., at + Vec3::X * 16.),
            segments: 2,
            upstream: stubby_streams::PortOwner::Stream(first),
            joins: false,
        });
    session.until(3.0, "both streams at A", |s| {
        streams(&mut s.clients[a]).len() == 2
    });
    session.seconds(0.3);
    let laid = streams(&mut session.server);
    assert_eq!(
        streams(&mut session.clients[a]),
        laid,
        "A's streams are the host's"
    );
    assert_eq!(
        laid.iter().filter(|s| s.3).count(),
        1,
        "one from the burbler"
    );
    assert_eq!(laid.iter().filter(|s| s.4).count(), 1, "one from a stream");
    assert_eq!(
        laid.iter().filter(|s| s.5).count(),
        1,
        "the first's end is used"
    );
    assert!(burbler(&mut session.server).1 && burbler(&mut session.clients[a]).1);
    assert_eq!(
        held(&session.clients[a], "reed"),
        reeds - 24,
        "four segments from A's pack"
    );

    // A late joiner sees them as they are.
    let late = session.join(None);
    joined(&mut session, late);
    spawn_burbler(&mut session.clients[late], at);
    session.until(3.0, "the streams at the late joiner", |s| {
        streams(&mut s.clients[late]) == laid
    });
    assert!(
        burbler(&mut session.clients[late]).1,
        "its burbler is taken"
    );

    // A dismantles the first stream's first segment: the burbler is free, the rest of
    // that stream is cut off, and A gets its reeds back.
    session.clients[a]
        .world_mut()
        .write_message(stubby_streams::Dismantle {
            stream: first,
            segment: 0,
        });
    session.until(3.0, "the dismantle everywhere", |s| {
        !burbler(&mut s.server).1
            && !burbler(&mut s.clients[a]).1
            && !burbler(&mut s.clients[late]).1
            && streams(&mut s.clients[late]).iter().all(|s| !s.3)
    });
    session.seconds(0.3);
    let split = streams(&mut session.server);
    assert_eq!(
        split.len(),
        2,
        "the cut-off part and the stream laid from it"
    );
    assert_eq!(streams(&mut session.clients[a]), split);
    assert_eq!(streams(&mut session.clients[late]), split);
    assert_eq!(
        held(&session.clients[a], "reed"),
        reeds - 18,
        "one segment back"
    );
}

/// The campfire's rack, on one peer.
fn spawn_campfire(app: &mut App, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((
            PlacedAsset {
                asset: "campfire".into(),
                model: String::new(),
                instance: "campfire-1".into(),
            },
            Transform::from_translation(at),
            stubby_game::rack::RackState::default(),
            stubby_game::rack::RackKnobs::default(),
            bevy_stubby_rack::samples::RackSamples::default(),
        ))
        .id()
}

/// The campfire's rack on a peer.
fn rack(app: &mut App) -> bevy_stubby_rack::record::RackRecord {
    let world = app.world_mut();
    let (_, state, knobs, samples) = world
        .query::<(
            &PlacedAsset,
            &stubby_game::rack::RackState,
            &stubby_game::rack::RackKnobs,
            Option<&bevy_stubby_rack::samples::RackSamples>,
        )>()
        .iter(world)
        .find(|(p, ..)| p.asset == "campfire")
        .unwrap();
    bevy_stubby_rack::record::RackRecord::of(state, knobs, samples)
}

/// Anyone may configure any machine's rack (3.5): a client's edit, made on its own screen,
/// is the host's to charge (the snail shell, a patch cable) and apply, everyone (a late
/// joiner too) gets it, and taking a module out is refused and put back.
#[test]
fn a_rack_configured_by_a_client_is_everyones() {
    let mut session = Session::new(false);
    let a = session.join(None);
    let body = joined(&mut session, a);
    let on_host = server_body(&mut session.server, peer_of(&session.clients[a], body));
    let at = position(&session.server, on_host) + Vec3::X * 2.;
    let fire = spawn_campfire(&mut session.clients[a], at);
    spawn_campfire(&mut session.server, at);
    let pack = pack_on_host(&mut session, a);
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&[stubby_recipes::Stack {
            item: "snail_shell".into(),
            quantity: 1,
        }])
        .unwrap();
    session.until(3.0, "A's snail shell", |s| {
        held(&s.clients[a], "snail_shell") == 1
    });
    let cables = held(&session.clients[a], "patch_cable");

    // A opens the rack, mounts the shell as a sequencer, patches the clock to it, sets a
    // gate, and closes it.
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .open = Some(stubby_core::Screen::MachineConfiguration(fire));
    session.frames(2);
    {
        let world = session.clients[a].world_mut();
        let mut player = world.remove_resource::<PlayerInventory>().unwrap();
        let mut entity = world.entity_mut(fire);
        let mut state = entity.get_mut::<stubby_game::rack::RackState>().unwrap();
        assert!(state.mount(&mut player, "seq", "snail_shell", "snail_sequencer"));
        assert!(player.items.take("patch_cable", 1).is_ok());
        let jack = |place: &str, port: &str| stubby_game::machine_config::JackRef {
            place: place.into(),
            port: port.into(),
        };
        state
            .own
            .push((jack("clock", "gate"), jack("seq", "clock")));
        entity
            .get_mut::<stubby_game::rack::RackKnobs>()
            .unwrap()
            .0
            .insert(("seq".into(), "gate_2".into()), 1.);
        world.insert_resource(player);
    }
    session.frames(2);
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .close();
    let configured = rack(&mut session.clients[a]);
    session.until(3.0, "the rack at the host", |s| {
        rack(&mut s.server) == configured
    });
    session.until(3.0, "the host's charge at A", |s| {
        held(&s.clients[a], "snail_shell") == 0 && held(&s.clients[a], "patch_cable") == cables - 1
    });

    // A late joiner hears the same rack.
    let late = session.join(None);
    joined(&mut session, late);
    spawn_campfire(&mut session.clients[late], at);
    session.until(3.0, "the rack at the late joiner", |s| {
        rack(&mut s.clients[late]) == configured
    });
    assert_eq!(
        session.clients[late]
            .world_mut()
            .query::<&Racks>()
            .iter(session.clients[late].world())
            .count(),
        1
    );

    // Taking the module out is refused, and the rack is put back.
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .open = Some(stubby_core::Screen::MachineConfiguration(fire));
    session.frames(2);
    session.clients[a]
        .world_mut()
        .get_mut::<stubby_game::rack::RackState>(fire)
        .unwrap()
        .mounted
        .clear();
    session.until(3.0, "the refusal at A", |s| {
        s.clients[a]
            .world()
            .resource::<PlayerInventory>()
            .feedback
            .contains("cannot be taken out")
    });
    session.until(3.0, "the rack put back at A", |s| {
        rack(&mut s.clients[a]) == configured
    });
    assert_eq!(rack(&mut session.server), configured);
}

fn calendar_s(app: &App) -> f64 {
    app.world()
        .resource::<stubby_game::calendar::Calendar>()
        .elapsed()
        .as_secs_f64()
}

/// A key pressed and let go, as the keyboard sends it (`ButtonInput::press` alone is
/// cleared before systems see it).
fn tap(app: &mut App, key: KeyCode) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        if state == ButtonState::Pressed {
            app.update();
        }
    }
}

fn sim_speed(app: &App) -> f32 {
    app.world()
        .get_resource::<stubby_core::SimSpeed>()
        .map_or(1., |sim| sim.0)
}

/// The host keeps time (3.6): its calendar is everyone's, a late joiner's too. Speeding
/// time is for a world of one: alone the host's calendar runs at 4x; a player joining
/// slows it to 1x, and the speed keys are off in company.
#[test]
fn the_host_keeps_time_and_company_runs_at_one() {
    let mut session = Session::new(true);
    session
        .server
        .world_mut()
        .resource_mut::<stubby_game::calendar::Calendar>()
        .elapsed = Duration::from_secs(3600);
    // Alone, the speed keys speed the world up (] twice: 2x, then 4x).
    for _ in 0..2 {
        tap(&mut session.server, KeyCode::BracketRight);
        session.frames(2);
    }
    assert_eq!(sim_speed(&session.server), 4., "alone, the host runs at 4x");
    let before = calendar_s(&session.server);
    session.seconds(1.0);
    assert!(
        calendar_s(&session.server) - before > 2.5,
        "the calendar runs at 4x: {} s in a second",
        calendar_s(&session.server) - before
    );

    let a = session.join(None);
    joined(&mut session, a);
    session.until(3.0, "the host's calendar at A, at 1x", |s| {
        (calendar_s(&s.clients[a]) - calendar_s(&s.server)).abs() < 1.5
            && sim_speed(&s.server) == 1.
    });
    assert_eq!(
        session
            .server
            .world()
            .resource::<Time<Virtual>>()
            .relative_speed(),
        1.,
        "company slowed the host"
    );
    assert_eq!(
        sim_speed(&session.clients[a]),
        1.,
        "the client's game runs at 1x"
    );

    // The speed keys are off in company.
    tap(&mut session.server, KeyCode::BracketRight);
    session.frames(2);
    assert_eq!(sim_speed(&session.server), 1.);

    // A late joiner takes the host's calendar too.
    let late = session.join(None);
    joined(&mut session, late);
    session.until(3.0, "the host's calendar at the late joiner", |s| {
        (calendar_s(&s.clients[late]) - calendar_s(&s.server)).abs() < 1.5
    });
    assert_eq!(
        session
            .server
            .world_mut()
            .query::<&HostClock>()
            .iter(session.server.world())
            .count(),
        1
    );
}

fn lossy() -> LinkConditionerConfig {
    LinkConditionerConfig {
        incoming_latency: Duration::from_millis(50),
        incoming_jitter: Duration::from_millis(10),
        good_loss: 0.03,
        ..default()
    }
}

/// 3.7: everything a player shares, over a laggy, lossy link, and a late joiner (lossy
/// too) who waits on the loading screen until the world so far is in, then finds it as it
/// is: a depleted bug, a barrel and what is in it, a stream from the burbler, a configured
/// rack and the host's calendar.
#[test]
fn a_shared_world_survives_a_lossy_link_and_a_late_joiner_finds_it_all() {
    let mut session = Session::new(false);
    let a = session.join(Some(lossy()));
    let body = joined(&mut session, a);
    session.seconds(0.8);
    let on_host = server_body(&mut session.server, peer_of(&session.clients[a], body));
    let at = position(&session.server, on_host);
    let fire = spawn_campfire(&mut session.clients[a], at - Vec3::X * 2.);
    spawn_campfire(&mut session.server, at - Vec3::X * 2.);
    for app in [&mut session.server, &mut session.clients[a]] {
        spawn_bug(app, 0, at + Vec3::X);
        spawn_burbler(app, at + Vec3::Z * 2.);
    }
    let pack = pack_on_host(&mut session, a);
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&[
            stubby_recipes::Stack {
                item: "snail_shell".into(),
                quantity: 1,
            },
            // The barrel (15) and two segments (12) are more than the 25 a player starts with.
            stubby_recipes::Stack {
                item: "reed".into(),
                quantity: 20,
            },
        ])
        .unwrap();
    session.until(3.0, "A's snail shell", |s| {
        held(&s.clients[a], "snail_shell") == 1
    });

    // Collect the bug.
    let source = bug(&mut session.clients[a], 0).source_object();
    session.clients[a]
        .world_mut()
        .write_message(HarvestRequest {
            source,
            now: Default::default(),
        });
    session.until(5.0, "the bug collected", |s| {
        bug(&mut s.server, 0).collected
    });

    // Build a barrel and store a square wave in it.
    session.clients[a].world_mut().write_message(BuildRequest {
        buildable: "storage_barrel".into(),
        place: Transform::from_translation(at + Vec3::X * 2.),
        segment: None,
    });
    session.until(5.0, "the barrel at A", |s| {
        barrel(&mut s.clients[a]).is_some()
    });
    let (_, store) = barrel(&mut session.clients[a]).unwrap();
    session.clients[a]
        .world_mut()
        .write_message(moving(&store, StorageMove::Store, 1));
    session.until(5.0, "the square wave stored", |s| {
        stored(&mut s.server, "square_wave") == 1
    });

    // Lay a stream from the burbler.
    let (from_burbler, _) = burbler(&mut session.clients[a]);
    session.clients[a]
        .world_mut()
        .write_message(stubby_streams::LayRequest {
            path: straight(at + Vec3::Z * 2., at + Vec3::Z * 10.),
            segments: 2,
            upstream: stubby_streams::PortOwner::Burbler(from_burbler),
            joins: false,
        });
    session.until(5.0, "the stream at the host", |s| {
        streams(&mut s.server).len() == 1
    });

    // Configure the campfire's rack.
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .open = Some(stubby_core::Screen::MachineConfiguration(fire));
    session.frames(2);
    {
        let world = session.clients[a].world_mut();
        let mut player = world.remove_resource::<PlayerInventory>().unwrap();
        let mut state = world.get_mut::<stubby_game::rack::RackState>(fire).unwrap();
        assert!(state.mount(&mut player, "seq", "snail_shell", "snail_sequencer"));
        world.insert_resource(player);
    }
    session.frames(2);
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .close();
    let configured = rack(&mut session.clients[a]);
    session.until(5.0, "the rack at the host", |s| {
        rack(&mut s.server) == configured
    });

    // A late joiner, over a lossy link, waits on the loading screen, then finds it all.
    let late = session.join(Some(lossy()));
    spawn_campfire(&mut session.clients[late], at - Vec3::X * 2.);
    spawn_bug(&mut session.clients[late], 0, at + Vec3::X);
    spawn_burbler(&mut session.clients[late], at + Vec3::Z * 2.);
    session.until(5.0, "the late joiner on the loading screen", |s| {
        s.clients[late].world().contains_resource::<CatchingUp>()
            && s.clients[late].world().resource::<ScreenMode>().open
                == Some(stubby_core::Screen::Loading)
    });
    session.until(8.0, "the late joiner caught up", |s| {
        !s.clients[late].world().contains_resource::<CatchingUp>()
    });
    assert_eq!(
        session.clients[late].world().resource::<ScreenMode>().open,
        None,
        "it plays"
    );
    assert!(
        bug(&mut session.clients[late], 0).collected,
        "the bug is gone"
    );
    assert_eq!(
        stored(&mut session.clients[late], "square_wave"),
        1,
        "the barrel and its wave"
    );
    assert_eq!(
        streams(&mut session.clients[late]),
        streams(&mut session.server)
    );
    assert!(
        burbler(&mut session.clients[late]).1,
        "the burbler is taken"
    );
    assert_eq!(rack(&mut session.clients[late]), configured, "the rack");
    assert!((calendar_s(&session.clients[late]) - calendar_s(&session.server)).abs() < 1.5);
}

/// A peer's audio engine, faked: its master clock is the session's time from where this engine
/// started, plus the peer's master offset, as `bevy_stubby_audio` reads it.
#[derive(Resource)]
struct FakeEngine {
    started_at_beats: f64,
}

fn fake_master_clock(
    engine: Res<FakeEngine>,
    time: Res<Time<Real>>,
    offset: Res<bevy_stubby_audio::MasterOffset>,
    mut clock: ResMut<bevy_stubby_audio::MasterClock>,
) {
    *clock = bevy_stubby_audio::MasterClock::at_beats(
        engine.started_at_beats + (time.elapsed_secs_f64() + offset.0) / 60.,
    );
}

fn with_engine(app: &mut App, started_at_beats: f64) {
    app.insert_resource(FakeEngine { started_at_beats })
        .init_resource::<bevy_stubby_audio::MasterClock>()
        .add_systems(
            PreUpdate,
            fake_master_clock.in_set(bevy_stubby_audio::MasterClockRead),
        );
}

fn master_beats(app: &App) -> f64 {
    app.world()
        .resource::<bevy_stubby_audio::MasterClock>()
        .beats()
        .unwrap()
}

/// Music together (4.2): engines started an hour apart; after joining, a client's master
/// clock (which every machine's clock derives from) is the host's to within 2 ms, over a
/// clean link and a laggy, lossy one. The measured drift is printed: this is the report.
#[test]
fn a_clients_music_follows_the_hosts_clock() {
    for conditions in [None, Some(lossy())] {
        let lossy = conditions.is_some();
        let mut session = Session::new(false);
        with_engine(&mut session.server, 100.);
        let a = session.join(conditions);
        with_engine(&mut session.clients[a], 37.3);
        joined(&mut session, a);
        session.seconds(4.0);
        let error_ms =
            (master_beats(&session.server) - master_beats(&session.clients[a])) * 60_000.;
        let sync = *session.clients[a].world().resource::<MusicSync>();
        eprintln!(
            "music drift, lossy={lossy}: now {error_ms:+.2} ms; last measured {:+.2} ms, \
             worst after the first correction {:.2} ms, {} measurements, {} corrections",
            sync.error_s * 1000.,
            sync.worst_s * 1000.,
            sync.measurements,
            sync.corrections
        );
        assert!(sync.corrections >= 1 && sync.measurements >= 4);
        // On simulated time the clocks agree exactly (0.00 ms, clean and lossy, also with
        // every core busy): this checks the sync, not the machine. Two real games measure
        // about 5 ms (add-multiplayer-and-menus 4.2).
        assert!(error_ms.abs() < 2., "lossy={lossy}: {error_ms} ms apart");
    }
}

/// Whether the burbler sounds on this peer: its engine patch plans a voice, every needed
/// cable patched.
fn burbler_sounds(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query::<(&PlacedAsset, &stubby_game::rack::RackEngine)>()
        .iter(world)
        .any(|(p, engine)| p.asset == "mudpit_burbler" && engine.sounding && engine.voice.is_some())
}

/// Music together (4.1): a burbler configured by one client sounds in every peer's own
/// engine (the host's, the client's, a late joiner's): each plans the same patch from the
/// shared rack. Audio never crosses the network.
#[test]
fn a_machine_configured_by_one_player_plays_for_everyone() {
    let mut session = Session::new(false);
    let a = session.join(None);
    let body = joined(&mut session, a);
    let on_host = server_body(&mut session.server, peer_of(&session.clients[a], body));
    let at = position(&session.server, on_host) + Vec3::X * 2.;
    for app in [&mut session.server, &mut session.clients[a]] {
        spawn_burbler(app, at);
    }
    let pack = pack_on_host(&mut session, a);
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&[stubby_recipes::Stack {
            item: "square_wave".into(),
            quantity: 1,
        }])
        .unwrap();
    session.until(3.0, "A's square wave and the burbler's rack", |s| {
        held(&s.clients[a], "square_wave") == 1
            && s.clients[a]
                .world_mut()
                .query::<&stubby_game::rack::RackState>()
                .iter(s.clients[a].world())
                .count()
                == 1
    });
    assert!(
        !burbler_sounds(&mut session.server),
        "silent until configured"
    );

    // A mounts the square wave as the VCO and patches the two cables the voice needs.
    let config = campfire_profiles().0["mudpit_burbler"].clone();
    let module = config
        .places
        .iter()
        .find(|p| p.place == "vco")
        .and_then(|p| p.accepts.first())
        .unwrap()
        .module
        .clone();
    let burbler = burbler(&mut session.clients[a]).0;
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .open = Some(stubby_core::Screen::MachineConfiguration(burbler));
    session.frames(2);
    {
        let world = session.clients[a].world_mut();
        let mut player = world.remove_resource::<PlayerInventory>().unwrap();
        let mut state = world
            .get_mut::<stubby_game::rack::RackState>(burbler)
            .unwrap();
        assert!(state.mount(&mut player, "vco", "square_wave", &module));
        for cable in config.cables.iter().filter(|c| !c.optional) {
            assert!(player.items.take("patch_cable", 1).is_ok());
            state.own.push((cable.from.clone(), cable.to.clone()));
        }
        world.insert_resource(player);
    }
    session.frames(2);
    session.clients[a]
        .world_mut()
        .resource_mut::<ScreenMode>()
        .close();
    session.until(3.0, "the burbler sounding at A and at the host", |s| {
        burbler_sounds(&mut s.clients[a]) && burbler_sounds(&mut s.server)
    });

    let late = session.join(None);
    joined(&mut session, late);
    spawn_burbler(&mut session.clients[late], at);
    session.until(3.0, "the burbler sounding at the late joiner", |s| {
        burbler_sounds(&mut s.clients[late])
    });
}

fn lobby(app: &App) -> Vec<String> {
    app.world()
        .resource::<stubby_game::pause_menu::SessionPlayers>()
        .0
        .clone()
}

/// The pause menu is the lobby in a session (6.1): it lists who is playing, the host and
/// each player, this player marked; and a joined player sees that the host saves.
#[test]
fn the_lobby_lists_who_is_playing() {
    let mut session = Session::new(true);
    let a = session.join(None);
    let body = joined(&mut session, a);
    session.until(3.0, "the host's own body", |s| {
        local_body(&mut s.server).is_some()
    });
    let PeerId::Netcode(id) = peer_of(&session.clients[a], body) else {
        panic!("a netcode client");
    };
    let player = format!("Player {}", id % 10_000);
    session.until(3.0, "both lobbies listing both players", |s| {
        lobby(&s.server).len() == 2 && lobby(&s.clients[a]).len() == 2
    });
    assert_eq!(
        lobby(&session.server),
        ["Host (you)".to_string(), player.clone()]
    );
    assert_eq!(
        lobby(&session.clients[a]),
        ["Host".to_string(), format!("{player} (you)")]
    );
}

/// A host connects before its camera exists (a `--host` launch does, at startup): its
/// body waits, and is bound to the camera once there, so the host can move (found
/// 2026-11-28 checking the lobby: such a host's body was never its own).
#[test]
fn a_hosts_body_is_bound_once_its_camera_exists() {
    let mut session = Session::new(true);
    let camera = {
        let world = session.server.world_mut();
        world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap()
    };
    let parts = session
        .server
        .world_mut()
        .entity_mut(camera)
        .take::<(Player, Transform)>();
    session.seconds(0.5);
    let world = session.server.world_mut();
    let bodies = world.query::<&NetPlayer>().iter(world).count();
    assert_eq!(bodies, 1, "the host's body is there");
    assert!(
        local_body(&mut session.server).is_none(),
        "but not bound without a camera"
    );
    session
        .server
        .world_mut()
        .entity_mut(camera)
        .insert(parts.unwrap());
    session.until(1.0, "the host's body bound to its camera", |s| {
        local_body(&mut s.server).is_some()
    });
}

fn ended(app: &App) -> Option<String> {
    app.world()
        .get_resource::<net::SessionEnded>()
        .map(|ended| ended.0.clone())
}

/// A session that ends tells the player why (6.2): the host stopping its game, and a
/// host that never answers a join.
#[test]
fn a_player_is_told_when_the_session_ends() {
    let mut session = Session::new(false);
    let a = session.join(None);
    joined(&mut session, a);
    let server = session.server_entity;
    session
        .server
        .world_mut()
        .trigger(server::Stop { entity: server });
    session.until(15.0, "the session's end at the client", |s| {
        ended(&s.clients[a]).is_some()
    });
    let said = ended(&session.clients[a]).unwrap();
    assert!(
        said == "The host ended the session." || said == "The connection to the host was lost.",
        "{said}"
    );
}

/// A join nobody answers says the host could not be reached (6.2).
#[test]
fn a_join_nobody_answers_says_so() {
    let mut nobody = Session::new(false);
    let b = nobody.join(None);
    nobody.clients_alone(20.0);
    assert!(
        ended(&nobody.clients[b]).is_some_and(|said| said.starts_with("Could not reach the host")),
        "{:?}",
        ended(&nobody.clients[b])
    );
}

/// A grown tree, on one peer.
fn spawn_oak(app: &mut App, growth: f32) {
    app.world_mut().spawn((
        PlacedAsset {
            asset: "scrub_oak_0".into(),
            model: String::new(),
            instance: "scrub_oak_0-7".into(),
        },
        stubby_core::AssetState {
            growth,
            ..default()
        },
        Transform::default(),
    ));
}

fn oak_growth(app: &mut App) -> f32 {
    let world = app.world_mut();
    world
        .query::<(&PlacedAsset, &stubby_core::AssetState)>()
        .iter(world)
        .find(|(p, _)| p.instance == "scrub_oak_0-7")
        .map(|(_, s)| s.growth)
        .unwrap()
}

/// A late joiner finds trees as grown as the host has them (6.3): growth builds up on the
/// host's clock, and the host's is the world's.
#[test]
fn a_late_joiner_finds_the_trees_grown() {
    let mut session = Session::new(false);
    spawn_oak(&mut session.server, 0.7);
    session.seconds(1.5);
    let late = session.join(None);
    joined(&mut session, late);
    spawn_oak(&mut session.clients[late], 0.);
    session.until(3.0, "the grown oak at the late joiner", |s| {
        (oak_growth(&mut s.clients[late]) - 0.7).abs() < 0.01
    });
}

// --- The host's save keeps every player's own (add-per-player-saves) --- //

/// A friend gathers square waves and walks off in the host's world; the host saves; the
/// friend leaves. When the world is opened again, the friend (the same client id) comes
/// back with their pack and where they stood, and a newcomer gets neither.
#[test]
fn a_returning_friend_finds_their_pack_and_place() {
    use stubby_game::saves::{self, PlayerKey};
    let mut session = Session::new(true);
    // The world is up, so saves may be restored (after it settles).
    session
        .server
        .insert_resource(stubby_game::menus::WorldReady);
    let friend_id = 0x5eed;
    let friend = session.join_as(None, 42, friend_id);
    let body = joined(&mut session, friend);
    session.seconds(1.5);
    let peer = peer_of(&session.clients[friend], body);
    let on_host = server_body(&mut session.server, peer);
    assert_eq!(
        session.server.world().get::<PlayerKey>(on_host),
        Some(&PlayerKey(friend_id)),
        "keyed by the id their machine keeps"
    );

    // Their pack gains three square waves; they walk off to a spot; the host saves.
    let pack = pack_on_host(&mut session, friend);
    session
        .server
        .world_mut()
        .get_mut::<Pack>(pack)
        .unwrap()
        .items
        .grant(&[stubby_recipes::Stack {
            item: "square_wave".into(),
            quantity: 3,
        }])
        .unwrap();
    let spot = position(&session.server, on_host) + Vec3::new(5.0, 0.0, -3.0);
    let world = session.server.world_mut();
    world.get_mut::<Position>(on_host).unwrap().0 = spot;
    world.get_mut::<Transform>(on_host).unwrap().translation = spot;
    session.seconds(0.5);
    let saved_at = position(&session.server, on_host);
    let save = saves::capture(session.server.world_mut(), "Shared").unwrap();
    let players = save
        .read_section::<saves::PlayersSection>()
        .unwrap()
        .unwrap();
    let entry = players
        .get(&friend_id)
        .expect("the friend is in the host's save");
    assert!(entry.contains_key("pack") && entry.contains_key("place"));

    // The friend leaves; the host opens the save; the friend and a newcomer join.
    let world = session.clients[friend].world_mut();
    let client = world
        .query_filtered::<Entity, With<client::Client>>()
        .single(world)
        .unwrap();
    world.trigger(client::Disconnect { entity: client });
    session.until(5.0, "the friend's body to go", |s| {
        let world = s.server.world_mut();
        !world.query::<&NetPlayer>().iter(world).any(|p| p.0 == peer)
    });
    // A host opening a save starts with nobody's pack or entry: only the save has them.
    let world = session.server.world_mut();
    world.insert_resource(saves::SavedPlayers::default());
    let packs: Vec<Entity> = world
        .query_filtered::<Entity, With<Pack>>()
        .iter(world)
        .collect();
    for pack in packs {
        world.despawn(pack);
    }
    saves::restore(session.server.world_mut(), &save);
    let again = session.join_as(None, 42, friend_id);
    let back = joined(&mut session, again);
    let newcomer = session.join_as(None, 42, 0xfeed);
    joined(&mut session, newcomer);
    session.until(3.0, "the friend's square waves", |s| {
        held(&s.clients[again], "square_wave") == 3
    });
    let on_host = server_body(&mut session.server, peer_of(&session.clients[again], back));
    assert!(
        position(&session.server, on_host).distance(saved_at) < 0.5,
        "the friend stands where they left: {} vs {saved_at}",
        position(&session.server, on_host)
    );
    assert_eq!(
        held(&session.clients[newcomer], "square_wave"),
        0,
        "a newcomer starts with the starter pack, nobody else's"
    );
}
