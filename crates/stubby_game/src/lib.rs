#[cfg(all(feature = "dev", not(debug_assertions)))]
compile_error!("The dev feature enables dynamic linking; omit it for release builds.");

// The crafting system, as a Bevy plugin.
pub use bevy_stubby_recipes as recipes_plugin;

// The audio engine as a Bevy service (bevy_stubby_audio), under its old module names.
pub use bevy_stubby_audio as audio;
pub use bevy_stubby_audio::module_ids;
pub use stubby_world::{WorldSeed, calendar, export, prefab_presentation, world_generation};
// The player system (stubby_player), under its old module names.
pub use stubby_player::{controls, hand, interaction, movement};
/// Input names and device-aware hints (the template's prompts.rs, in stubby_ui).
pub use stubby_ui::prompts;
#[cfg(all(feature = "dev", feature = "spatial-audio"))]
mod audio_developer;
pub mod build;
mod campfire;
mod collectibles;
mod crafting_screen;
pub mod designer;
pub mod diagnostics;
mod hud;
mod inventory_screen;
pub mod menus;
pub mod multiplayer;
pub mod pipelines;
mod storage_screen;
/// The multiplayer session (`stubby_net`), for the binaries.
pub use stubby_net as net;
pub mod gamepad_ui;
pub mod pause_menu;
pub mod save_sections;
pub mod saves;
// The rack system (bevy_stubby_rack), under its old module names.
pub use bevy_stubby_rack::{machine_config, rack, synth_modules};
pub mod glue;
mod goal_banner;
mod goals_hub;
mod grotto_audio_review;
mod prefab_review;
/// The prefab lifecycle (stubby_world), plus the game's crafting view of placed sources.
pub mod prefabs {
    pub use crate::glue::{PrefabGluePlugin, WorldSources};
    pub use stubby_world::prefabs::*;
}
// The lightning bug (stubby_life), under its old module name.
pub use stubby_life::bug as pulse;
pub mod resources;
mod review;
mod sample_library;
mod sampler_review;
pub mod settings;
// Stream laying (stubby_streams), under its old module name.
pub use stubby_streams as streams;
mod purifier;
mod purifier_review;
mod sky_review;
pub mod stream_features;
mod stream_review;
mod watering;
mod waveform_audio;

use bevy::{camera::Exposure, prelude::*};

pub struct DesertPlugin {
    pub seed: u64,
}
impl Plugin for DesertPlugin {
    fn build(&self, app: &mut App) {
        // Before the player's plugins: in a session it owns the movement context.
        app.add_plugins(multiplayer::MultiplayerPlugin);
        app.add_plugins((
            pulse::LightningBugPlugin { seed: self.seed },
            resources::ResourceRecipesPlugin,
            (
                inventory_screen::InventoryScreenPlugin,
                storage_screen::StorageScreenPlugin,
            ),
            hand::HandPlugin,
            rack::RackPlugin::<resources::PlayerInventory>::default(),
            (
                glue::GluePlugin,
                collectibles::CollectiblesPlugin,
                stream_features::StreamFeaturesPlugin,
            ),
            interaction::InteractionPlugin,
            stubby_world::DesertWorldPlugin { seed: self.seed },
            prefabs::PrefabGluePlugin,
            review::ReplenishmentReviewPlugin,
            prefab_review::PrefabReviewPlugin,
            controls::PlayerControlsPlugin,
            machine_config::MachineConfigurationPlugin,
            waveform_audio::WaveformAudioPlugin,
            synth_modules::SynthModulesPlugin::default(),
        ))
        .add_plugins((
            grotto_audio_review::GrottoAudioReviewPlugin,
            sampler_review::SamplerReviewPlugin,
            sample_library::SampleLibraryPlugin,
        ))
        .add_plugins((
            streams::StreamBuildPlugin::<resources::PlayerInventory>::default(),
            stream_review::StreamReviewPlugin,
            sky_review::SkyReviewPlugin,
            goals_hub::GoalsHubPlugin,
            goal_banner::GoalBannerPlugin,
            (
                pause_menu::PauseMenuPlugin,
                gamepad_ui::GamepadUiPlugin,
                stubby_ui::prompts::PromptsPlugin,
                PromptToolsPlugin,
            ),
            (saves::SavesPlugin, save_sections::SaveSectionsPlugin),
            (settings::SettingsPlugin, menus::MenusPlugin),
            build::BuildPlugin,
            campfire::CampfirePlugin,
            crafting_screen::CraftingScreenPlugin,
            hud::HudPlugin,
            watering::WateringPlugin,
            purifier::PurifierPlugin,
            purifier_review::PurifierReviewPlugin,
        ))
        .add_systems(Startup, spawn_camera.after(stubby_world::WorldSetup));
        // Dev builds serve Bevy's remote protocol on 127.0.0.1 (CORS open for the rules
        // designer's page), so tools can read the running game (add-crafting-designer 3.8).
        #[cfg(debug_assertions)]
        app.add_plugins((
            bevy::remote::RemotePlugin::default(),
            bevy::remote::http::RemoteHttpPlugin::default().with_headers(
                bevy::remote::http::Headers::new()
                    .insert("Access-Control-Allow-Origin", "*")
                    .insert("Access-Control-Allow-Headers", "Content-Type"),
            ),
        ));
        #[cfg(all(feature = "dev", feature = "spatial-audio"))]
        app.add_plugins(audio_developer::AudioDeveloperPlugin);
        app.add_systems(Update, capture_preview);
    }
}

fn spawn_camera(mut commands: Commands, ground: Res<stubby_core::GroundHeight>) {
    commands.spawn((
        stubby_world::sky::camera_sky(),
        Camera3d::default(),
        bevy::post_process::bloom::Bloom::NATURAL,
        Exposure { ev100: 10.5 },
        bevy::ui::IsDefaultUiCamera,
        controls::Player::on(&ground),
        controls::spawn_transform(&ground),
        DistanceFog {
            color: Color::srgb(0.56, 0.43, 0.33),
            falloff: FogFalloff::Exponential { density: 0.004 },
            ..default()
        },
    ));
}

// Capture after pipeline warmup; useful for reviewing a seed without desktop tools.
fn capture_preview(mut commands: Commands, time: Res<Time>, mut captured: Local<bool>) {
    if !*captured
        && time.elapsed_secs() > 15.
        && let Some(path) =
            std::env::args().find_map(|s| s.strip_prefix("--screenshot=").map(str::to_owned))
    {
        *captured = true;
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(path));
    }
}

/// Hints name the tools by their bindings (add-input-prompts): `p.action::<tool::Build>()`.
struct PromptToolsPlugin;

impl Plugin for PromptToolsPlugin {
    fn build(&self, app: &mut App) {
        use stubby_core::tool::*;
        use stubby_ui::prompts::PromptsAppExt;
        app.prompt_action::<Interact>()
            .prompt_action::<Inventory>()
            .prompt_action::<Build>()
            .prompt_action::<Dismantle>()
            .prompt_action::<Place>()
            .prompt_action::<Flashlight>()
            .prompt_action::<Recorder>()
            .prompt_action::<RecipeBook>()
            .prompt_action::<Slower>()
            .prompt_action::<Faster>()
            .prompt_action::<KeepCrafting>();
    }
}

/// Where assets are read from.
///
/// Running from this checkout (`cargo run`, the editor's Play): the repository's
/// `assets/`, whatever directory the binary starts in. An installed build
/// (`tools/build_release.sh`, a Steam depot): `assets/` beside the executable; the build
/// machine's path does not exist on a player's machine. From the template.
pub fn asset_root() -> std::path::PathBuf {
    let checkout = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));
    if checkout.is_dir() {
        return checkout.to_path_buf();
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("assets")))
        .unwrap_or_else(|| "assets".into())
}
