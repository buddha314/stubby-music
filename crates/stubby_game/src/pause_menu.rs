//! The pause menu, Satisfactory's escape menu (user, 2026-11-17): in the world, the
//! first Escape frees the cursor and a second opens it (`controls::toggle_screens`). The
//! world dims behind it, and a column on the left offers Resume Game and Exit to Desktop
//! Settings and Exit to Main Menu (add-multiplayer-and-menus). Escape or Resume Game
//! closes it.
//! The world keeps running behind it, as Satisfactory's does in multiplayer.
//!
//! In a shared world it is the lobby (add-multiplayer-and-menus 6.1, design D8, from the
//! template's): who is playing (Steam names in a Steam lobby; otherwise the host and each
//! player's number, you marked), Invite Friends while in a Steam lobby, and Leave Game,
//! which leaves the lobby and restarts into the main menu. Only the host saves a shared
//! world (until the saves question is settled), so a joined player sees why not.
use bevy::picking::events::{PointerClick, PointerOut, PointerOver};
use bevy::prelude::*;
use stubby_core::{Screen, ScreenMode};
use stubby_ui::style::{AMBER, BACKDROP, EDGE, INK, MUTED, PANEL};

const BUTTON: Color = Color::srgba(0.09, 0.085, 0.075, 1.0);

pub struct PauseMenuPlugin;
impl Plugin for PauseMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SessionPlayers>()
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                (
                    show,
                    who_is_here,
                    (list_players, show_session_choices).after(who_is_here),
                ),
            );
    }
}

#[derive(Component)]
struct PauseRoot;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Resume,
    Invite,
    Save,
    Settings,
    ExitToMainMenu,
    ExitToDesktop,
}

/// Who is in this session, as the lobby lists them: empty when playing alone.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionPlayers(pub Vec<String>);

/// The lobby's player list, its heading, and the line saying who saves.
#[derive(Component)]
struct PlayerList;
#[derive(Component)]
struct PlayersHeading;
#[derive(Component)]
struct HostSaves;
/// The Exit to Main Menu button's label: Leave Game in a session.
#[derive(Component)]
struct ExitLabel;

/// A player as the lobby lists them without Steam: the host, or a short number.
pub fn player_name(peer: stubby_net::lightyear::prelude::PeerId) -> String {
    use stubby_net::lightyear::prelude::PeerId;
    match peer {
        PeerId::Local(_) | PeerId::Server => "Host".into(),
        PeerId::Netcode(id) | PeerId::Entity(id) => format!("Player {}", id % 10_000),
        PeerId::Steam(id) => format!("Steam player {}", id % 10_000),
        other => format!("{other:?}"),
    }
}

/// Who is here: the Steam lobby's members (its owner the host), or every player's body
/// (this player's is the one it moves).
fn who_is_here(
    players: Query<(&stubby_net::NetPlayer, Has<crate::movement::MoveBody>)>,
    steam: Option<Res<crate::multiplayer::steam::SteamSession>>,
    mut here: ResMut<SessionPlayers>,
) {
    let mut names: Vec<String> = match steam.as_ref().and_then(|s| Some((s, s.lobby?))) {
        Some((session, lobby)) => session
            .steam
            .members(lobby)
            .into_iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let host = if i == 0 { " (host)" } else { "" };
                let you = if id == session.steam.me() {
                    " (you)"
                } else {
                    ""
                };
                format!("{name}{host}{you}")
            })
            .collect(),
        None => players
            .iter()
            .map(|(player, mine)| {
                let you = if mine { " (you)" } else { "" };
                format!("{}{you}", player_name(player.0))
            })
            .collect(),
    };
    names.sort();
    if here.0 != names {
        here.0 = names;
    }
}

fn text(value: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            PauseRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                padding: UiRect::left(px(96)),
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(150),
            Visibility::Hidden,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(10),
                    width: px(340),
                    padding: UiRect::all(px(20)),
                    border: UiRect::left(px(3)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(AMBER),
            ))
            .with_children(|panel| {
                panel.spawn(text("PAUSED", 30., INK));
                panel.spawn(text("The world keeps time while you are away.", 14., MUTED));
                panel.spawn((PlayersHeading, text("PLAYERS", 14., AMBER)));
                panel.spawn((
                    PlayerList,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4),
                        ..default()
                    },
                ));
                panel.spawn((
                    Node {
                        height: px(1),
                        margin: UiRect::vertical(px(8)),
                        ..default()
                    },
                    BackgroundColor(EDGE),
                ));
                for (choice, label) in [
                    (Choice::Resume, "Resume Game"),
                    (Choice::Invite, "Invite Friends"),
                    (Choice::Save, "Save Game"),
                    (Choice::Settings, "Settings"),
                    (Choice::ExitToMainMenu, "Exit to Main Menu"),
                    (Choice::ExitToDesktop, "Exit to Desktop"),
                ] {
                    let mut button = panel.spawn((
                        choice,
                        Node {
                            padding: UiRect::axes(px(16), px(12)),
                            border: UiRect::all(px(1)),
                            ..default()
                        },
                        BackgroundColor(BUTTON),
                        BorderColor::all(EDGE),
                    ));
                    if choice == Choice::ExitToMainMenu {
                        button.with_child((ExitLabel, text(label, 20., INK)));
                    } else {
                        button.with_child(text(label, 20., INK));
                    }
                    button
                        .insert(stubby_core::MenuControl)
                        .observe(hover)
                        .observe(unhover)
                        .observe(choose);
                    if choice == Choice::Save {
                        panel.spawn((HostSaves, text("The host saves this world.", 14., MUTED)));
                    }
                }
            });
        });
}

fn show(screens: Res<ScreenMode>, mut roots: Query<&mut Visibility, With<PauseRoot>>) {
    let open = screens.open == Some(Screen::Pause);
    for mut visibility in &mut roots {
        visibility.set_if_neq(if open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The player list, shown in a session.
fn list_players(
    here: Res<SessionPlayers>,
    lists: Query<Entity, With<PlayerList>>,
    mut headings: Query<&mut Node, (With<PlayersHeading>, Without<PlayerList>)>,
    mut list_nodes: Query<&mut Node, With<PlayerList>>,
    mut commands: Commands,
) {
    if !here.is_changed() {
        return;
    }
    let display = if here.0.is_empty() {
        Display::None
    } else {
        Display::Flex
    };
    for mut node in headings.iter_mut().chain(list_nodes.iter_mut()) {
        node.display = display;
    }
    for list in &lists {
        commands.entity(list).despawn_related::<Children>();
        commands.entity(list).with_children(|list| {
            for name in &here.0 {
                list.spawn(text(name.clone(), 16., INK));
            }
        });
    }
}

/// What a session changes: Invite Friends in a Steam lobby, Leave Game for Exit to Main
/// Menu, and on a joined player the host's saving instead of Save Game.
#[allow(clippy::type_complexity)]
fn show_session_choices(
    steam: Option<Res<crate::multiplayer::steam::SteamSession>>,
    joined: Option<Res<stubby_net::JoinedHost>>,
    here: Res<SessionPlayers>,
    mut buttons: Query<(&Choice, &mut Node), Without<HostSaves>>,
    mut host_saves: Query<&mut Node, With<HostSaves>>,
    mut exit_labels: Query<&mut Text, With<ExitLabel>>,
) {
    let in_lobby = steam.as_ref().is_some_and(|s| s.lobby.is_some());
    let shown = |yes: bool| if yes { Display::Flex } else { Display::None };
    for (choice, mut node) in &mut buttons {
        let display = match choice {
            Choice::Invite => shown(in_lobby),
            Choice::Save => shown(joined.is_none()),
            _ => continue,
        };
        if node.display != display {
            node.display = display;
        }
    }
    for mut node in &mut host_saves {
        let display = shown(joined.is_some());
        if node.display != display {
            node.display = display;
        }
    }
    let exit = if here.0.is_empty() {
        "Exit to Main Menu"
    } else {
        "Leave Game"
    };
    for mut label in &mut exit_labels {
        if label.0 != exit {
            label.0 = exit.into();
        }
    }
}

fn hover(over: On<PointerOver>, mut buttons: Query<&mut BorderColor, With<Choice>>) {
    if let Ok(mut border) = buttons.get_mut(over.entity) {
        *border = BorderColor::all(AMBER);
    }
}

fn unhover(out: On<PointerOut>, mut buttons: Query<&mut BorderColor, With<Choice>>) {
    if let Ok(mut border) = buttons.get_mut(out.entity) {
        *border = BorderColor::all(EDGE);
    }
}

fn choose(
    click: On<PointerClick>,
    choices: Query<&Choice>,
    mut screens: ResMut<ScreenMode>,
    mut exit: MessageWriter<AppExit>,
    steam: Option<ResMut<crate::multiplayer::steam::SteamSession>>,
    mut commands: Commands,
) {
    if screens.open != Some(Screen::Pause) {
        return;
    }
    match choices.get(click.entity) {
        Ok(Choice::Resume) => screens.close(),
        Ok(Choice::Invite) => {
            if let Some(session) = &steam
                && let Some(lobby) = session.lobby
            {
                session.steam.invite(lobby);
            }
        }
        Ok(Choice::Save) => commands.queue(|world: &mut World| {
            match crate::saves::write_slot(world, crate::saves::QUICKSAVE) {
                Ok(path) => info!("Saved the game to {}", path.display()),
                Err(error) => error!("Could not save the game: {error}"),
            }
        }),
        Ok(Choice::Settings) => {
            crate::menus::open_settings(&mut screens, Screen::Pause, &mut commands);
        }
        Ok(Choice::ExitToMainMenu) => {
            info!("Exit to Main Menu chosen from the pause menu");
            // Leave the Steam lobby first, so friends stop seeing it.
            if let Some(mut session) = steam
                && let Some(lobby) = session.lobby.take()
            {
                session.steam.leave(lobby);
            }
            crate::menus::restart_to_menu(&mut exit, &mut commands);
        }
        Ok(Choice::ExitToDesktop) => {
            info!("Exit to Desktop chosen from the pause menu");
            crate::settings::save_now(&mut commands);
            exit.write(AppExit::Success);
        }
        Err(_) => {}
    }
}
