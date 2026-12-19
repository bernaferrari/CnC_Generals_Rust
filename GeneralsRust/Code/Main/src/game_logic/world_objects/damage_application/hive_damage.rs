//! C++ `HiveStructureBody.cpp:55–100`: synchronous damage forwarding to the
//! closest live spawn child (or contain rider) before the parent enters `ActiveBody`.
use super::*;
use crate::game_logic::host_base_defense::{HostHiveDamageClass, hive_damage_class_for_type};

impl GameLogic {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_owned_hive_structure_damage(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        killer_team_override: Option<Team>,
        after_damage_fx: &mut Option<impl FnOnce(&mut Self, ObjectId)>,
        context: &DamageHitContext,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        let (template_name, position, team, hive) = {
            let Some(parent) = self.objects.get(&victim_id) else {
                return Ok(None);
            };
            (
                parent.template_name.clone(),
                parent.get_position(),
                parent.team,
                parent.is_kind_of(crate::game_logic::KindOf::SpawnsAreTheWeapons),
            )
        };
        // HiveStructureBody delegates to SpawnBehavior only when the receiving
        // object actually has that interface. Name similarity alone is not
        // enough: otherwise this path would swallow damage C++ sends to the
        // ordinary structure body.
        let Some(parent) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let authored_hive_body = parent
            .thing()
            .template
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
            .unwrap_or(hive);
        if !authored_hive_body {
            return Ok(None);
        }
        // C++ HiveStructureBody.cpp:55-100: SpawnBehavior interface first,
        // else the Contain module's riders; neither means ordinary Body.
        let spawn_roster = GameLogic::supports_spawn_behavior_child_roster(parent);
        if !spawn_roster
            && parent.thing().template.contain_module.kind
                == crate::game_logic::ContainModuleKind::None
        {
            return Ok(None);
        }
        let Some((propagate, swallow)) = hive_damage_policy(parent, &template_name, damage_type)
        else {
            // Keep invalid admission from becoming an ordinary hull hit.
            return Ok(Some(OwnedDamageResult {
                destroyed: false,
                hp_lost: 0.0,
                actual_damage_dealt: 0.0,
                victim_position: position,
                victim_team: team,
            }));
        };
        if !propagate {
            return Ok(None);
        }
        let Some(source) = source_id.and_then(|id| self.objects.get(&id)) else {
            // HiveStructureBody only searches/forwards/swallow when its source
            // Object resolves. Missing source falls through to the structure.
            return Ok(None);
        };
        let source_position = source.get_position();
        let closest = self.find_closest_hive_target(victim_id, spawn_roster, source_position);

        if let Some(child_id) = closest {
            let Some(child_before) = self
                .objects
                .get(&child_id)
                .map(|child| child.health.current)
            else {
                return Ok(None);
            };
            let Some(child_after_fx) = after_damage_fx.take() else {
                return Ok(None);
            };
            let child_context = context.clone();
            let child_result = self.apply_owned_damage_with_killer_team_and_after_fx_with_effects(
                child_id,
                damage,
                source_id,
                damage_type,
                death_type,
                fx_override,
                &child_context,
                killer_team_override,
                child_after_fx,
                effects,
            )?;
            let Some(child_result) = child_result else {
                // The synchronous Body callback re-entered and retired the
                // selected birth. C++ still returns from HiveStructureBody;
                // do not fall through and damage the parent hull.
                return Ok(Some(OwnedDamageResult {
                    destroyed: false,
                    hp_lost: 0.0,
                    actual_damage_dealt: 0.0,
                    victim_position: position,
                    victim_team: team,
                }));
            };
            let child_alive = self
                .objects
                .get(&child_id)
                .is_some_and(|child| child.health.is_alive());
            let child_on_die_started = self
                .objects
                .get(&child_id)
                .is_some_and(|child| child.status.on_die_started);
            self.combat_system.note_kill_for_on_die(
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
                    self.frame,
                    &mut effects.reborrow_for_world(
                        &mut self.partition_manager,
                        &self.host_trigger_world,
                        &self.team_factory,
                    ),
                );
            }
            self.combat_system.queue_under_attack_if_dealt(
                child_id,
                damage_type,
                child_result.actual_damage_dealt,
            );
            return Ok(Some(OwnedDamageResult {
                destroyed: false,
                hp_lost: child_result.hp_lost,
                actual_damage_dealt: child_result.actual_damage_dealt,
                victim_position: position,
                victim_team: team,
            }));
        }
        if swallow {
            let _ = (damage, context);
            return Ok(Some(OwnedDamageResult {
                destroyed: false,
                hp_lost: 0.0,
                actual_damage_dealt: 0.0,
                victim_position: position,
                victim_team: team,
            }));
        }
        Ok(None)
    }

    fn find_closest_hive_target(
        &self,
        victim_id: ObjectId,
        spawn_roster: bool,
        source_position: Vec3,
    ) -> Option<ObjectId> {
        let mut closest: Option<(ObjectId, f32)> = None;
        if spawn_roster {
            let children = self
                .objects
                .get(&victim_id)
                .map(|parent| parent.spawn_behavior.child_births())
                .unwrap_or_default();
            for (child_id, birth) in &children {
                let Some(child) = self.objects.get(child_id) else {
                    continue;
                };
                let Some(parent) = self.objects.get(&victim_id) else {
                    break;
                };
                if !parent.spawn_behavior_child_birth_matches(*child_id, birth, child) {
                    continue;
                }
                let p = child.get_position();
                let dx = p.x - source_position.x;
                let dz = p.z - source_position.z;
                let distance = dx * dx + dz * dz;
                if closest.is_none_or(|(_, best)| distance < best) {
                    // Strictly less preserves C++'s first roster entry on ties.
                    closest = Some((*child_id, distance));
                }
            }
        } else {
            // OpenContain::getClosestRider: FROM_CENTER_2D over m_containList,
            // replacing only on a strictly closer rider.
            let riders = self
                .objects
                .get(&victim_id)
                .map(|parent| parent.contained_units())
                .unwrap_or_default();
            for rider_id in riders {
                let Some(rider) = self.objects.get(&rider_id) else {
                    continue;
                };
                let p = rider.get_position();
                let dx = p.x - source_position.x;
                let dz = p.z - source_position.z;
                let distance = dx * dx + dz * dz;
                if closest.is_none_or(|(_, best)| distance < best) {
                    closest = Some((rider_id, distance));
                }
            }
        }
        closest.map(|(child_id, _)| child_id)
    }
}

/// Resolve `(propagate, swallow)` for this receiving hive template.
/// Admitted content never falls back to the synthetic legacy host matrix.
fn hive_damage_policy(
    parent: &Object,
    template_name: &str,
    damage_type: crate::game_logic::combat::DamageType,
) -> Option<(bool, bool)> {
    if parent
        .thing()
        .template
        .receiving_object_definition
        .is_some()
    {
        let data = parent
            .thing()
            .template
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
                template_name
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
