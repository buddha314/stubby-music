//! What grows in a shared world (task 6.3, open question 5): trees grow on the host's
//! clock while streams water them, and a late joiner must find them as grown as the host
//! has them. Every peer simulates growth (watering follows the shared streams and racks),
//! but the host's is the world's: it publishes each placed thing's growth, by instance,
//! about once a second, and clients take it (things that appear later too). Air cleaning
//! follows growth, so it follows.
use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use stubby_core::{AssetState, PlacedAsset};
use stubby_net::{
    JoinedHost,
    lightyear::prelude::{server::Started, *},
};

/// How often the host republishes growth.
const PUBLISH_EVERY_S: f32 = 1.0;
/// Growth this close counts as the same (it is shown in steps far coarser).
const SAME: f32 = 0.005;

/// Every placed thing's growth on the host, by instance (only what has grown).
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostGrowth(pub BTreeMap<String, f32>);

pub struct GrowthPlugin;

impl Plugin for GrowthPlugin {
    fn build(&self, app: &mut App) {
        app.component::<HostGrowth>().replicate();
        app.add_observer(publish_growth).add_systems(
            Update,
            (
                keep_growth.run_if(not(resource_exists::<JoinedHost>)),
                follow_growth.run_if(resource_exists::<JoinedHost>),
            ),
        );
    }
}

fn publish_growth(_: On<Add<Started>>, mut commands: Commands) {
    commands.spawn((
        Name::new("Host growth"),
        HostGrowth::default(),
        Replicate::to_clients(NetworkTarget::All),
    ));
}

fn keep_growth(
    things: Query<(&PlacedAsset, &AssetState)>,
    mut tables: Query<&mut HostGrowth>,
    time: Res<Time<Real>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < PUBLISH_EVERY_S {
        return;
    }
    *since = 0.;
    let now: BTreeMap<String, f32> = things
        .iter()
        .filter(|(_, state)| state.growth > 0.)
        .map(|(placed, state)| (placed.instance.clone(), state.growth))
        .collect();
    for mut table in &mut tables {
        let differs = table.0.len() != now.len()
            || now
                .iter()
                .any(|(k, v)| table.0.get(k).is_none_or(|old| (old - v).abs() > SAME));
        if differs {
            table.0.clone_from(&now);
        }
    }
}

/// The host's growth, on everything here: when the table changes, and on what appears.
fn follow_growth(
    tables: Query<Ref<HostGrowth>, With<client::Remote>>,
    mut things: Query<(&PlacedAsset, Mut<AssetState>)>,
) {
    let Ok(table) = tables.single() else {
        return;
    };
    for (placed, mut state) in &mut things {
        if !table.is_changed() && !state.is_added() {
            continue;
        }
        let Some(&growth) = table.0.get(&placed.instance) else {
            continue;
        };
        if (state.growth - growth).abs() > SAME {
            state.growth = growth;
        }
    }
}
