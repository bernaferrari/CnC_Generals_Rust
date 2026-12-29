//! Crate pickup components are saved with their Objects. The world keeps
//! pickup diagnostics, which can reference crates that have already retired.

use super::{ObjectSnapshot, WorldSnapshot};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::money_crate::{HostMoneyCrateRegistry, MoneyCratePickupHistorySnapshot};
use glam::Vec3;
use std::collections::BTreeMap;

pub(super) fn capture_pickup_history(
    game_logic: &GameLogic,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<Option<MoneyCratePickupHistorySnapshot>> {
    let registry = &game_logic.economy.income.host_money_crates;
    if registry.crate_count()
        != objects
            .values()
            .filter(|object| object.money_crate.is_some())
            .count()
    {
        return Err(corrupted(
            "a registered crate is missing from the object roster",
        ));
    }
    if registry.crate_count() == 0 && registry.pickups == 0 {
        return Ok(None);
    }
    let history = registry.snapshot_pickup_history();
    validate_pickup_history(&history)?;
    Ok(Some(history))
}

pub(super) fn apply(snapshot: &WorldSnapshot, game_logic: &mut GameLogic) {
    let mut registry = snapshot
        .lifecycle_records
        .money_crate_pickup_history
        .as_ref()
        .map(HostMoneyCrateRegistry::from_pickup_history)
        .unwrap_or_default();
    for object in snapshot.objects.values() {
        if let Some(state) = &object.money_crate {
            registry.restore_crate(object.id, state.clone());
        }
    }
    game_logic.economy.income.host_money_crates = registry;
}

pub(super) fn validate_crate(object: &ObjectSnapshot) -> SaveLoadResult<()> {
    if let Some(state) = &object.money_crate {
        let range = state.veterancy_effect_range;
        if !range.is_finite() || range < 0.0 {
            return Err(corrupted(format_args!(
                "invalid pickup range for object {}",
                object.id.0
            )));
        }
    }
    Ok(())
}

fn vec3_from_bits(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

pub(super) fn validate_pickup_history(
    payload: &MoneyCratePickupHistorySnapshot,
) -> SaveLoadResult<()> {
    if payload.money_pickup_animation_history.len() > 32 || payload.money_floating_texts.len() > 32
    {
        return Err(corrupted(
            "money-crate diagnostic history exceeds owner bound",
        ));
    }
    for anim in &payload.money_pickup_animation_history {
        if !vec3_from_bits(anim.position_bits).is_finite()
            || !f32::from_bits(anim.display_time_seconds_bits).is_finite()
            || !f32::from_bits(anim.z_rise_per_second_bits).is_finite()
            || anim.crate_id.0 == 0
            || anim.picker_id.0 == 0
        {
            return Err(corrupted("invalid money pickup animation history"));
        }
    }
    for text in &payload.money_floating_texts {
        if !vec3_from_bits(text.position_bits).is_finite()
            || text.crate_id.0 == 0
            || text.picker_id.0 == 0
        {
            return Err(corrupted("invalid money floating-text history"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("money-crate continuation: {error}"))
}
