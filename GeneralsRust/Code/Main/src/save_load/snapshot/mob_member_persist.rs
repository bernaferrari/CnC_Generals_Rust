//! MobMemberSlavedUpdate::xfer v1 continuation (MobMemberSlavedUpdate.cpp:401).
use super::WorldSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::mob_member_slaved_update::{
    MobMemberSlavedUpdateRuntime, MobMemberSlavedUpdateState,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobMemberRecord {
    object_id: ObjectId,
    slaver: Option<ObjectId>,
    self_tasking: bool,
    state: MobMemberSlavedUpdateState,
}

pub(super) fn capture(game_logic: &GameLogic) -> Vec<MobMemberRecord> {
    let mut rows: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter(|(_, object)| object.angry_mob_member)
        .filter_map(|(&object_id, object)| {
            let runtime = game_logic.mob_member_slaved_updates.get_valid(
                object_id,
                object.visual_object_generation,
                game_logic.host_visual_world_epoch(),
            )?;
            Some(MobMemberRecord {
                object_id,
                slaver: object.angry_mob_nexus_id,
                self_tasking: object.mob_member_self_tasking,
                state: runtime.state,
            })
        })
        .collect();
    rows.sort_unstable_by_key(|row| row.object_id.0);
    rows
}

pub(super) fn validate(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    let mut previous = None;
    for row in &snapshot.lifecycle_records.mob_members {
        if previous.is_some_and(|id| id >= row.object_id.0)
            || !snapshot.objects.contains_key(&row.object_id)
            || !(0..=20).contains(&row.state.frames_to_wait)
            || !(0.0..=1.0).contains(&row.state.squirrelliness_ratio())
            || !row
                .state
                .personal_color_bits
                .iter()
                .all(|&channel| (0.0..=1.0).contains(&f32::from_bits(channel)))
        {
            return Err(SaveLoadError::Corrupted(format!(
                "Invalid or duplicate mob member continuation for {}",
                row.object_id
            )));
        }
        previous = Some(row.object_id.0);
    }
    Ok(())
}

pub(super) fn apply(rows: &[MobMemberRecord], game_logic: &mut GameLogic) {
    let epoch = game_logic.host_visual_world_epoch();
    for row in rows {
        if let Some(object) = game_logic.objects.get_mut(&row.object_id) {
            object.angry_mob_member = true;
            object.angry_mob_nexus_id = row.slaver;
            object.mob_member_self_tasking = row.self_tasking;
            game_logic.mob_member_slaved_updates.insert(
                row.object_id,
                MobMemberSlavedUpdateRuntime::bind(
                    object.visual_object_generation,
                    epoch,
                    row.state,
                ),
            );
        }
    }
}
