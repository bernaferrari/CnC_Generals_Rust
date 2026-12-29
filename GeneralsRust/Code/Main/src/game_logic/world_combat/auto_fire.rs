//! Live acquisition and attack intent shared by sentries and stationary defenses.

use crate::game_logic::{
    AIState, GameLogic, KindOf, Object, ObjectAudio, ObjectId, Role, ScriptPresentationEffects,
    Team,
};

/// The partition has no registration order. Break equal-distance ties exactly
/// as a scan of the live list would, even for duplicate cell memberships.
pub(super) fn closest_enemy(
    world: &GameLogic,
    source: &Object,
    air_slot: Option<u8>,
) -> Option<(ObjectId, bool)> {
    let range = |slot| {
        source.armament.slot(slot).map_or(0.0, |weapon| {
            source.attack_range_for_slot_with_solo_set(
                slot,
                weapon.range,
                &world.rules.combat_rules.solo_weapon_bonus_set,
            )
        })
    };
    let ground = range(0);
    let air = air_slot.map_or(ground, |slot| ground.max(range(slot)));
    if air <= 0.0 {
        return None;
    }
    let origin = source.get_position();
    let mut best: Option<(ObjectId, bool, f32)> = None;
    visit_nearby(world, source, air, |target| {
        if source.id == target.id || source.status.off_map != target.status.off_map {
            return;
        }
        let airborne = target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target;
        let limit = if airborne { air } else { ground };
        let distance = origin.distance(target.get_position());
        if !(limit > 0.0 && distance <= limit)
            || best.is_some_and(|(id, _, previous)| {
                distance > previous
                    || (distance == previous
                        && world.objects.registration_rank(&target.id)
                            <= world.objects.registration_rank(&id))
            })
        {
            return;
        }
        if eligible(world, source, target) {
            best = Some((target.id, airborne, distance));
        }
    });
    best.map(|(id, airborne, _)| (id, airborne))
}

fn eligible(world: &GameLogic, source: &Object, target: &Object) -> bool {
    target.is_attackable()
        && !target.status.effectively_dead
        && !target.status.under_construction
        && !target.is_eject_invulnerable()
        && !target.plays(Role::AngryMob)
        && generals_sim::target_acquisition::combat_target_kind(
            target.is_kind_of(KindOf::Attackable),
            target.is_kind_of(KindOf::Structure),
            target.is_kind_of(KindOf::Infantry),
            target.is_kind_of(KindOf::Vehicle),
            target.is_kind_of(KindOf::Aircraft),
        )
        && (target.team != Team::Neutral || world.has_object_ownership_provenance(source, target))
        && world.candidate_is_enemy(source, target)
        && !world.partition_target_is_hidden(source, target)
}

/// Use published cells plus pending motion. Small, incomplete and edge-of-map
/// queries use the authoritative list and the same exact distance check.
fn visit_nearby(world: &GameLogic, source: &Object, radius: f32, mut visit: impl FnMut(&Object)) {
    let partition = &world.partition_manager;
    let center = source.get_position();
    let half = radius + partition.sweep_cell_margin();
    let (lo, hi) = world.world_bounds();
    if world.objects.registered_len() < 64
        || partition.registered_count() != world.objects.registered_len()
        || !half.is_finite()
        || source.status.off_map
        || center.x - half < lo.x
        || center.z - half < lo.z
        || center.x + half >= hi.x
        || center.z + half >= hi.z
    {
        world.objects.registered_values().for_each(visit);
        return;
    }
    let mut consider = |id| {
        if let Some(target) = world.objects.get_registered(&ObjectId(id)) {
            visit(target);
        }
    };
    partition.visit_sweep_candidates(center - half, center + half, &mut consider);
    partition
        .incoming_in_radius(center, radius)
        .for_each(consider);
}

pub(super) fn track(
    world: &mut GameLogic,
    source: ObjectId,
    target: ObjectId,
    effects: &mut ScriptPresentationEffects<'_>,
) {
    let Some(actor) = world.objects.get_mut(&source) else {
        return;
    };
    actor.note_attack_target_with_operation(
        target,
        &mut world.events.attack_events,
        &mut ObjectAudio::queue(&mut world.queued_audio_events),
        world.timing.frame,
        &mut effects.reborrow_for_world(
            &mut world.partition_manager,
            &world.host_trigger_world,
            &world.team_factory,
        ),
    );
    if !matches!(
        actor.ai_state(),
        AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
    ) {
        actor.set_ai_state(
            AIState::Attacking,
            world.timing.frame,
            &mut ObjectAudio::queue(&mut world.queued_audio_events),
        );
    }
}
