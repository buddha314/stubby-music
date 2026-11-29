//! The City's foliage cleans the air (clean-air-by-foliage), so the City reads bloomed in the
//! game: the lighting keys, the air gauge and the sky's dust all follow the cleaners.
//!
//! City pieces are unbridged scenery (no `PlacedAsset`; see `city_colliders.rs`), so the
//! game's glue never gives them an `AirCleaner`. This reads the same `air` rules by the placed
//! model's name (`city_tree` matches `structures/city/city_tree/...`) and gathers the City's
//! planting into one cleaner per 16 m cell: one per plant would be ~1,800 cleaners, and the
//! basin's air sample is quadratic in their number. A cell cleans as its plants do together
//! (`1 - Π(1 - strength)`), at full bloom: City planting is grown, so it is not eased.
use bevy::prelude::*;
use jackdaw_runtime::GltfSource;
use std::collections::HashMap;
use stubby_jackdaw::recipes_plugin::AirRules;

pub struct CityAirPlugin;
impl Plugin for CityAirPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CityAir>()
            .add_systems(Update, gather_city_air);
    }
}

/// The cell size the City's planting is gathered by, in metres.
const CELL_M: f32 = 16.;

#[derive(Resource, Default)]
struct CityAir {
    /// Per cell: its cleaner entity, how fouled its air is still (`Π(1 - strength)`) and
    /// its widest plant's reach.
    cells: HashMap<IVec2, (Entity, f32, f32)>,
}

#[derive(Component)]
struct CityAirCounted;

/// A model's asset name from its path (`structures/city/city_tree/city_tree.glb` ->
/// `city_tree`).
fn stem(path: &str) -> Option<&str> {
    std::path::Path::new(path).file_stem()?.to_str()
}

/// How clean a cell's air is with these plants: groves add up and never pass one.
fn combine(fouled: f32, strength: f32) -> f32 {
    fouled * (1. - strength.clamp(0., 1.))
}

#[allow(clippy::type_complexity)] // Placed City models not yet counted.
fn gather_city_air(
    mut commands: Commands,
    rules: Option<Res<AirRules>>,
    mut air: ResMut<CityAir>,
    placed: Query<(Entity, &GltfSource, &GlobalTransform, &Transform), Without<CityAirCounted>>,
    mut cleaners: Query<(&mut stubby_core::AirCleaner, &mut Transform), Without<GltfSource>>,
) {
    let Some(rules) = rules else { return };
    for (entity, source, global, local) in &placed {
        if !source.path.starts_with("structures/city/") {
            continue;
        }
        // Wait a frame for a fresh placement's transform to propagate.
        if *global == GlobalTransform::IDENTITY && *local != Transform::IDENTITY {
            continue;
        }
        commands.entity(entity).insert(CityAirCounted);
        let Some(rule) =
            stem(&source.path).and_then(|name| rules.0.iter().find(|r| r.applies_to(name)))
        else {
            continue;
        };
        let at = global.translation();
        let cell = (at.xz() / CELL_M).floor().as_ivec2();
        let centre = (cell.as_vec2() + 0.5) * CELL_M;
        // The cleaner covers its whole cell, as far as its widest plant reaches past it.
        let reach = rule.radius_m + CELL_M * std::f32::consts::FRAC_1_SQRT_2;
        let entry = air.cells.entry(cell).or_insert_with(|| {
            let id = commands
                .spawn((
                    Name::new("City air"),
                    Transform::from_xyz(centre.x, at.y, centre.y),
                    stubby_core::AirCleaner {
                        radius_m: reach,
                        max_strength: 0.,
                        follows: stubby_core::AirFollows::Growth,
                        stops_when_harvested: false,
                        strength: 0.,
                    },
                ))
                .id();
            (id, 1., reach)
        });
        entry.1 = combine(entry.1, rule.strength);
        entry.2 = entry.2.max(reach);
        let (id, fouled, reach) = *entry;
        if let Ok((mut cleaner, _)) = cleaners.get_mut(id) {
            cleaner.strength = 1. - fouled;
            cleaner.max_strength = 1. - fouled;
            cleaner.radius_m = reach;
        } else {
            // Spawned this frame: set it once it exists.
            commands.entity(id).queue(move |mut e: EntityWorldMut| {
                if let Some(mut cleaner) = e.get_mut::<stubby_core::AirCleaner>() {
                    cleaner.strength = 1. - fouled;
                    cleaner.max_strength = 1. - fouled;
                    cleaner.radius_m = reach;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plants_add_up_and_names_come_from_paths() {
        assert_eq!(
            stem("structures/city/city_tree/city_tree.glb"),
            Some("city_tree")
        );
        let fouled = [0.5, 0.5, 0.5].into_iter().fold(1., combine);
        assert!((1. - fouled - 0.875).abs() < 1e-6);
        assert!(combine(1., 2.) >= 0.);
    }
}
