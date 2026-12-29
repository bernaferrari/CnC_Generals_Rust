//! C++ `HiveStructureBody.cpp:55–100`: synchronous damage forwarding to the
//! closest live spawn child (or contain rider) before the parent enters `ActiveBody`.
use super::*;
use crate::game_logic::host_base_defense::{HostHiveDamageClass, hive_damage_class_for_type};

pub(super) enum HiveDamageRoute {
    Parent,
    Absorb,
    Forward { child: ObjectId, hp_before: f32 },
}

impl GameLogic {
    /// Decide the sole owner of the hit before moving its one-shot continuation.
    pub(super) fn hive_damage_route(
        &self,
        parent: &Object,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
    ) -> HiveDamageRoute {
        use HiveDamageRoute::*;
        // HiveStructureBody delegates to SpawnBehavior only when the receiving
        // object actually has that interface. Name similarity alone is not
        // enough: otherwise this path would swallow damage C++ sends to the
        // ordinary structure body.
        let authored_hive_body = parent
            .thing()
            .template
            .modules
            .receiving_object_definition
            .as_ref()
            .map(|definition| {
                definition
                    .behavior_modules
                    .iter()
                    .find(|module| {
                        crate::game_logic::thing::BodyKind::from_module_class(&module.class_name)
                            .is_some()
                    })
                    .is_some_and(|module| {
                        module.class_name.eq_ignore_ascii_case("HiveStructureBody")
                    })
            })
            // Programmatic templates have no admitted object definition; they
            // carry the authored KINDOF_SPAWNS_ARE_THE_WEAPONS hive identity.
            // Once a receiving definition exists, its effective Body class is
            // authoritative and an ActiveBody spawner is not a HiveBody.
            .unwrap_or_else(|| parent.is_kind_of(crate::game_logic::KindOf::SpawnsAreTheWeapons));
        if !authored_hive_body {
            return Parent;
        }
        // C++ HiveStructureBody.cpp:55-100: SpawnBehavior interface first,
        // else the Contain module's riders; neither means ordinary Body.
        let spawn_roster = GameLogic::supports_spawn_behavior_child_roster(parent);
        if !spawn_roster
            && parent.thing().template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::None
        {
            return Parent;
        }
        let Some((propagate, swallow)) = hive_damage_policy(parent, damage_type) else {
            // Keep invalid admission from becoming an ordinary hull hit.
            return Absorb;
        };
        if !propagate {
            return Parent;
        }
        let Some(source) = source_id.and_then(|id| self.objects.get(&id)) else {
            // HiveStructureBody only searches/forwards/swallow when its source
            // Object resolves. Missing source falls through to the structure.
            return Parent;
        };
        let source_position = source.get_position();
        let mut closest = None;
        let mut consider = |child: &Object| {
            let offset = child.get_position() - source_position;
            let distance = offset.x * offset.x + offset.z * offset.z;
            // Strict comparison keeps the first member at equal 2D distance.
            if closest.as_ref().is_none_or(|(best, _)| distance < *best) {
                closest = Some((
                    distance,
                    Forward {
                        child: child.id,
                        hp_before: child.active_body_ledger.health.current,
                    },
                ));
            }
        };
        if spawn_roster {
            for (id, birth) in &parent.life.spawn_behavior.child_births() {
                if let Some(child) = self.objects.get(id)
                    && parent.spawn_behavior_child_birth_matches(*id, birth, child)
                {
                    consider(child);
                }
            }
        } else {
            for id in parent.contained_unit_ids() {
                if let Some(rider) = self.objects.get(id) {
                    consider(rider);
                }
            }
        }
        closest.map_or(if swallow { Absorb } else { Parent }, |(_, route)| route)
    }

    pub(super) fn finish_hive_damage(
        &mut self,
        child_id: ObjectId,
        child_before: f32,
        child_result: OwnedDamageResult,
        damage_type: crate::game_logic::combat::DamageType,
        context: &DamageHitContext,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OwnedDamageResult {
        let child = self.objects.get(&child_id);
        let child_alive = child.is_some_and(|child| child.active_body_ledger.health.is_alive());
        let child_on_die_started = child.is_some_and(|child| child.status.death.started);
        self.weapons.combat_system.note_kill_for_on_die(
            child_id,
            child_before,
            child_result.destroyed,
            child_alive,
            child_on_die_started,
        );
        if let Some(force) = context.shock_wave_force()
            && let Some(child) = self.objects.get_mut(&child_id)
        {
            let _ = child.apply_shock_wave_impulse_with_operation(
                force,
                self.timing.frame,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
            );
        }
        self.weapons.combat_system.queue_under_attack_if_dealt(
            child_id,
            damage_type,
            child_result.actual_damage_dealt,
        );
        OwnedDamageResult {
            destroyed: false,
            ..child_result
        }
    }
}

/// Resolve `(propagate, swallow)` for this receiving hive template.
/// Admitted content never falls back to the synthetic legacy host matrix.
fn hive_damage_policy(
    parent: &Object,
    damage_type: crate::game_logic::combat::DamageType,
) -> Option<(bool, bool)> {
    if parent
        .thing()
        .template
        .modules
        .receiving_object_definition
        .is_some()
    {
        let data = parent
            .thing()
            .template
            .draw
            .receiving_client_template
            .as_ref()
            .and_then(|receiving| {
                receiving.behavior_modules().iter().find(|entry| {
                    entry
                        .name
                        .as_str()
                        .eq_ignore_ascii_case("HiveStructureBody")
                })
            })
            .and_then(|entry| {
                let data = entry.data.read();
                let data = data.as_any().downcast_ref::<
                    gamelogic::object::body::hive_structure_body::HiveStructureBodyModuleData,
                >()?;
                let kind = damage_type.to_store();
                Some((
                    data.damage_types_to_propagate_to_slaves
                        .test_damage_type(kind),
                    data.damage_types_to_swallow.test_damage_type(kind),
                ))
            });
        if data.is_none() {
            log::error!(
                "Admitted HiveStructureBody for '{}' has no typed receiving module data",
                parent.identity.template_name
            );
        }
        data
    } else {
        let class = hive_damage_class_for_type(damage_type);
        Some((
            class != HostHiveDamageClass::HitStructure,
            class == HostHiveDamageClass::SwallowIfNoSlaves,
        ))
    }
}
