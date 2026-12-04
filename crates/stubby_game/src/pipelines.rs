//! Render pipelines (compiled shaders), so the loading screen can wait for them.
//!
//! Bevy compiles a pipeline in the background the first time something new is drawn,
//! and draws nothing for it until then: a hitch or pop-in. Pipelines belong to the
//! player's GPU, driver and graphics API, so they cannot be built at download time,
//! and Bevy keeps none on disk; Steam's shader pre-caching and the driver's own cache
//! are what carry compiled shaders across runs. What the game can do is not show the
//! world before its pipelines are ready: [`Pipelines`] reports them, and the loading
//! screen (`menus`) waits until none is waiting and their number has settled.
//!
//! Effects first drawn later in play (particles, a material used mid-game) would
//! still compile then. Spawn one during loading, where the camera sees it, with
//! [`WarmUp`]: its pipelines compile behind the loading screen, and it is despawned
//! when loading ends.
//!
//! From the us-outpost-31 template (add-shader-warmup), verbatim but for this line.
//! This is `bevy_pipelines_ready` (rparrett) done in place: that crate is these few
//! lines, counts only finished pipelines, and would need a Bevy-main fork in every
//! game. `PipelineCache::waiting_pipelines()` is the engine's own signal.

use bevy::{
    prelude::*,
    render::{MainWorld, RenderApp, render_resource::PipelineCache},
};

/// The render world's pipelines, copied to the main world every frame. Absent when
/// there is no renderer (headless tests, a server): then nothing is waited for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pipelines {
    /// Every pipeline asked for so far: compiled, compiling or failed.
    pub total: usize,
    /// Still queued or compiling. A pipeline that failed for good is not waiting.
    pub waiting: usize,
}

/// Spawned during loading so its pipelines compile behind the loading screen;
/// despawned when loading ends. Put it where the play camera sees it (a child of the
/// camera, a little in front), or nothing draws it and nothing compiles.
#[derive(Component, Reflect, Clone, Copy, Debug, Default)]
#[reflect(Component, Default)]
pub struct WarmUp;

/// Copies [`Pipelines`] out of the render world. Does nothing without a renderer.
pub struct PipelinesPlugin;

impl Plugin for PipelinesPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<WarmUp>();
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(ExtractSchedule, copy_pipelines);
        app.init_resource::<Pipelines>();
    }
}

fn copy_pipelines(cache: Res<PipelineCache>, mut main_world: ResMut<MainWorld>) {
    let now = Pipelines {
        total: cache.pipelines().count(),
        // Queued, compiling, or retried while a shader loads.
        waiting: cache.waiting_pipelines().count(),
    };
    if let Some(mut pipelines) = main_world.get_resource_mut::<Pipelines>() {
        pipelines.set_if_neq(now);
    }
}

/// How many frames in a row nothing may be waiting and no pipeline may be added
/// before the pipelines count as ready: new views (shadows, post-processing, the
/// player's camera) keep asking for pipelines for a few frames after a scene spawns.
pub const SETTLE_FRAMES: u32 = 10;

/// Watches [`Pipelines`] frame by frame and says when they have settled.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settle {
    last_total: Option<usize>,
    quiet_frames: u32,
}

impl Settle {
    /// Feed this frame's pipelines; true once none has been waiting and none added
    /// for [`SETTLE_FRAMES`] frames.
    pub fn update(&mut self, now: Pipelines) -> bool {
        if now.waiting == 0 && self.last_total == Some(now.total) {
            self.quiet_frames += 1;
        } else {
            self.quiet_frames = 0;
        }
        self.last_total = Some(now.total);
        self.quiet_frames >= SETTLE_FRAMES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(settle: &mut Settle, now: Pipelines, frames: u32) -> bool {
        (0..frames).map(|_| settle.update(now)).last().unwrap()
    }

    #[test]
    fn ready_only_after_quiet_frames() {
        let mut s = Settle::default();
        let busy = Pipelines {
            total: 5,
            waiting: 2,
        };
        assert!(
            !feed(&mut s, busy, 100),
            "waiting pipelines are never ready"
        );
        let done = Pipelines {
            total: 5,
            waiting: 0,
        };
        assert!(!feed(&mut s, done, SETTLE_FRAMES - 1));
        assert!(s.update(done));
    }

    #[test]
    fn a_new_pipeline_restarts_the_count() {
        let mut s = Settle::default();
        feed(
            &mut s,
            Pipelines {
                total: 5,
                waiting: 0,
            },
            SETTLE_FRAMES - 1,
        );
        // Added and compiled between two frames: still a change.
        assert!(!s.update(Pipelines {
            total: 6,
            waiting: 0
        }));
        assert!(!feed(
            &mut s,
            Pipelines {
                total: 6,
                waiting: 0
            },
            SETTLE_FRAMES - 1
        ));
    }
}
