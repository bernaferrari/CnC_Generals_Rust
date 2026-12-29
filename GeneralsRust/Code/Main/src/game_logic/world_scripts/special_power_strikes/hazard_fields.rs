//! Nuclear radiation and Anthrax/SCUD toxin residual field ticks and object spawners.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Tick residual radiation fields spawned by NuclearMissile impacts.
    /// Fail-closed vs full HazardousMaterialArmor / cleanup-hazard objects.
    pub(in super::super::super) fn update_nuclear_radiation_fields(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuclear_radiation_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_nuclear_radiation_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Retail OCL creation binds the residual field object before its
        // FireWeaponUpdate scan can execute in the same frame. Bind it before
        // victim planning so even the first tick is sourced by the field object.
        self.spawn_nuke_radiation_field_objects_for_new_fields_with_effects(effects);
        let frame = self.timing.frame;
        if !self.special_ops.special_power_strikes.radiation_fields().is_empty() {
            let object_geometry: Vec<_> = self
                .objects
                .registered()
                .map(|(id, obj)| {
                    let geometry = obj.geometry_info();
                    (
                        *id,
                        obj.get_position(),
                        obj.team,
                        obj.is_alive(),
                        geometry.center_height(),
                        geometry.bounding_sphere_radius(),
                    )
                })
                .collect();
            let plans = self
                .special_ops.special_power_strikes
                .plan_due_radiation_ticks_with_geometry(self.timing.frame, &object_geometry);

            for mut plan in plans {
                let mut total_damage = 0.0_f32;
                let mut applications = 0_u32;
                let mut destroyed = 0_u32;
                if self.rules.motion_rules.enhanced() {
                    // The dose in the ground does the harm from here on.
                    use generals_sim::special_power_strikes::{NUKE_RADIATION_DAMAGE_PER_TICK, NUKE_RADIATION_RADIUS};
                    self.surface_impact(plan.position, NUKE_RADIATION_RADIUS,
                        crate::game_logic::combat::DamageType::Radiation, NUKE_RADIATION_DAMAGE_PER_TICK, false,
                        crate::game_logic::landscape::claim(plan.source_object, plan.source_team));
                    plan.hits.clear();
                }
                for hit in &plan.hits {
                    let Some(killed) = self.apply_owned_radiation_field_tick(
                        hit.target_id,
                        hit.damage,
                        plan.source_object,
                        plan.source_team,
                        effects,
                    )? else {
                        continue;
                    };
                    total_damage += hit.damage;
                    applications += 1;
                    destroyed += u32::from(killed);
                }

                self.special_ops.special_power_strikes.record_radiation_tick_complete(
                    plan.field_id,
                    total_damage,
                    applications,
                    destroyed,
                    frame,
                );
            }
        }

        // NukeRadiationFieldWeapon Object residual lifetime.
        {
            self.update_nuke_radiation_field_objects_with_effects(effects)?;
        }
        self.special_ops.special_power_strikes.prune_expired_radiation(frame);
        Ok(())
    }

    #[cfg(test)]
    /// Tick residual toxin fields spawned by AnthraxBomb impacts.
    /// Fail-closed vs full HazardousMaterialArmor / cleanup-hazard / gamma objects.
    pub(in super::super::super) fn update_anthrax_toxin_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_anthrax_toxin_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_anthrax_toxin_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Retail OCL creation binds the residual field object before its
        // FireWeaponUpdate scan can execute in the same frame. Bind it before
        // victim planning so even the first tick is sourced by the field object.
        self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(effects);
        let frame = self.timing.frame;
        if !self.special_ops.special_power_strikes.toxin_fields().is_empty() {
            let object_geometry: Vec<_> = self
                .objects
                .registered()
                .map(|(id, obj)| {
                    let geometry = obj.geometry_info();
                    (
                        *id,
                        obj.get_position(),
                        obj.team,
                        obj.is_alive(),
                        obj.is_significantly_above_terrain(),
                        geometry.center_height(),
                        geometry.bounding_sphere_radius(),
                    )
                })
                .collect();
            let plans = self
                .special_ops.special_power_strikes
                .plan_due_toxin_ticks_with_geometry(self.timing.frame, &object_geometry);

            for mut plan in plans {
                let mut total_damage = 0.0_f32;
                let mut applications = 0_u32;
                let mut destroyed = 0_u32;
                let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
                if self.rules.motion_rules.enhanced() {
                    let field = self.special_ops.special_power_strikes.toxin_fields().iter()
                        .find(|f| f.id == plan.field_id).map(|f| (f.radius, f.damage_per_tick));
                    if let Some((radius, dose)) = field {
                        self.surface_impact(plan.position, radius,
                            crate::game_logic::combat::DamageType::Toxin, dose, false,
                            crate::game_logic::landscape::claim(plan.source_object, plan.source_team));
                    }
                    plan.hits.clear();
                }

                for hit in &plan.hits {
                    if let Some(target) = self.objects.get_mut(&hit.target_id) {
                        if !target.is_alive() {
                            continue;
                        }
                        let killed = {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::host_poisoned_behavior::poison_weapon_damage_type();
                            self.apply_settled_damage_owned_with_effects(
                                owned_victim_id,
                                hit.damage,
                                Some(plan.source_object),
                                owned_damage_type,
                                plan.death_type,
                                None,
                                effects,
                            )?
                        };
                        total_damage += hit.damage;
                        applications += 1;
                        if killed {
                            destroyed += 1;
                            destroy_ids.push((hit.target_id, plan.source_team));
                        }
                    }
                }

                for (id, killer_team) in destroy_ids {
                    self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
                }

                self.special_ops.special_power_strikes.record_toxin_tick_complete(
                    plan.field_id,
                    total_damage,
                    applications,
                    destroyed,
                    frame,
                );
            }
        }

        {
            self.update_anthrax_toxin_field_objects_with_effects(effects)?;
        }
        self.special_ops.special_power_strikes.prune_expired_toxin(frame);
        Ok(())
    }

    #[cfg(test)]
    /// C++ PoisonFieldAnthraxBomb / PoisonFieldLarge ThingFactory Object.
    pub fn spawn_anthrax_toxin_field_objects_for_new_fields(&mut self) {
        self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_TOXIN_FIELD_MAX_HEALTH, ANTHRAX_TOXIN_OBJECT_NAME,
            SCUD_POISON_FIELD_MAX_HEALTH, SCUD_POISON_OBJECT_NAME,
            SCUD_POISON_UPGRADED_FIELD_MAX_HEALTH, SCUD_POISON_UPGRADED_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        // Consume arrivals once, even on maps where the field actor is
        // unavailable. Leave any new arrivals from creation callbacks queued.
        let arrivals = std::mem::take(&mut self.special_ops.special_power_strikes.toxin_spawned_this_frame);
        let pending: Vec<_> = arrivals.iter()
            .filter_map(|tid| {
                self.special_ops.special_power_strikes
                    .toxin_fields()
                    .iter()
                    .find(|f| f.id == *tid && f.object_id.is_none())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            f.position,
                            f.expires_frame.saturating_sub(f.spawn_frame),
                            f.object_template.clone(),
                            f.damage_per_tick,
                            f.radius,
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        for (tid, source, team, pos, lifetime, template, dose, radius) in pending {
            self.surface_impact(pos, radius, crate::game_logic::combat::DamageType::Toxin, dose, false,
                crate::game_logic::landscape::claim(source, team));
            let max_hp = if template == SCUD_POISON_UPGRADED_OBJECT_NAME
                || template == "PoisonFieldUpgradedLarge"
            {
                SCUD_POISON_UPGRADED_FIELD_MAX_HEALTH
            } else if template == SCUD_POISON_OBJECT_NAME {
                SCUD_POISON_FIELD_MAX_HEALTH
            } else {
                ANTHRAX_TOXIN_FIELD_MAX_HEALTH
            };
            let tmpl = if template.is_empty() {
                ANTHRAX_TOXIN_OBJECT_NAME.to_string()
            } else {
                template
            };
            if !self.definitions.templates.contains_key(&tmpl) {
                let mut t = ThingTemplate::new(&tmpl);
                // C++ retail poison fields (PoisonFieldAnthraxBomb / Large /
                // UpgradedLarge) carry KindOf IMMOBILE CLEANUP_HAZARD INERT
                // NO_COLLIDE (host_toxin_tractor TOXIN_FIELD_KINDOF_CLEANUP_HAZARD)
                // + ArmorSet HazardousMaterialArmor (HAZARD_CLEANUP 100%, FLAME
                // 0% — flame cannot clean) instead of the StructureArmor fallback.
                t.add_kind_of(KindOf::Immobile)
                    .add_kind_of(KindOf::CleanupHazard)
                    .add_kind_of(KindOf::Inert)
                    .add_kind_of(KindOf::NoCollide)
                    .set_health(max_hp)
                    .set_cost(0, 0);
                t.body.armor_sets.push(crate::game_logic::HostArmorSet {
                    conditions: 0,
                    armor: Some(
                        crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR
                            .to_string(),
                    ),
                    damage_fx: None,
                });
                self.definitions.templates.insert(tmpl.clone(), t);
            }
            let expires = self.timing.frame.saturating_add(lifetime.max(1));
            if let Some(oid) =
                self.create_object_with_script_effects(&tmpl, team, pos, None, effects)
            {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.effects.area_effect.anthrax_toxin_field = true;
                    o.note_producer(source);
                    o.effects.area_effect.anthrax_toxin_field_expires_frame = Some(expires);
                    // Bind the receiving module now, not by a later global name peel.
                    if let Some(native) = &o.life.native_lifecycle {
                        let deadline = native.first_lifetime_deadline();
                        if o.effects.area_effect.anthrax_toxin_field {
                            o.effects.area_effect.anthrax_toxin_field_expires_frame = deadline;
                        }
                        if o.effects.area_effect.nuke_radiation_field {
                            o.effects.area_effect.nuke_radiation_field_expires_frame = deadline;
                        }
                    } else {
                        o.life.demise.lifetime_update = Some(
                            generals_sim::object::lifetime::LifetimeTimer {
                                expire_at_frame: expires,
                                active: true,
                            },
                        );
                    }
                    if o.thing().template.body.body_kind.is_none() {
                        o.active_body_ledger.health.maximum = max_hp;
                        Self::write_object_health_authority_aware(
                            o,
                            max_hp,
                            &mut self.feedback.health_events,
                        );
                    }
                }
                let _ = self.special_ops.special_power_strikes.bind_toxin_object(tid, oid);
            }
        }
    }

    #[cfg(test)]
    /// C++ NukeRadiationFieldWeapon ThingFactory Object.
    pub fn spawn_nuke_radiation_field_objects_for_new_fields(&mut self) {
        self.spawn_nuke_radiation_field_objects_for_new_fields_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_nuke_radiation_field_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            NUKE_RADIATION_DURATION_FRAMES, NUKE_RADIATION_FIELD_MAX_HEALTH,
            NUKE_RADIATION_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3)> = self
            .special_ops.special_power_strikes
            .radiation_spawned_this_frame()
            .iter()
            .filter_map(|rid| {
                self.special_ops.special_power_strikes
                    .radiation_fields()
                    .iter()
                    .find(|f| f.id == *rid && f.object_id.is_none())
                    .map(|f| (f.id, f.source_object, f.source_team, f.position))
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.definitions.templates.contains_key(NUKE_RADIATION_OBJECT_NAME) {
            let mut t = ThingTemplate::new(NUKE_RADIATION_OBJECT_NAME);
            // C++ NukeRadiationFieldWeapon retail Object
            // (radiation.rs NUKE_RADIATION_KIND_OF / NUKE_RADIATION_ARMOR):
            // KindOf IMMOBILE CLEANUP_HAZARD INERT NO_COLLIDE so the ambulance
            // CleanupHazardUpdate partition scan targets the field, and
            // ArmorSet HazardousMaterialArmor (HAZARD_CLEANUP 100%, FLAME 0% —
            // flame cannot clean) instead of the StructureArmor fallback.
            t.add_kind_of(KindOf::Immobile)
                .add_kind_of(KindOf::CleanupHazard)
                .add_kind_of(KindOf::Inert)
                .add_kind_of(KindOf::NoCollide)
                .set_health(NUKE_RADIATION_FIELD_MAX_HEALTH)
                .set_cost(0, 0);
            t.body.armor_sets.push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some(
                    crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR.to_string(),
                ),
                damage_fx: None,
            });
            self.definitions.templates
                .insert(NUKE_RADIATION_OBJECT_NAME.to_string(), t);
        }
        let expires = self.timing.frame.saturating_add(NUKE_RADIATION_DURATION_FRAMES);
        for (rid, source, team, pos) in pending {
            if let Some(oid) = self.create_object_with_script_effects(
                NUKE_RADIATION_OBJECT_NAME,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.effects.area_effect.nuke_radiation_field = true;
                    o.note_producer(source);
                    o.effects.area_effect.nuke_radiation_field_expires_frame = Some(expires);
                    // Bind the receiving module now, not by a later global name peel.
                    if let Some(native) = &o.life.native_lifecycle {
                        let deadline = native.first_lifetime_deadline();
                        if o.effects.area_effect.anthrax_toxin_field {
                            o.effects.area_effect.anthrax_toxin_field_expires_frame = deadline;
                        }
                        if o.effects.area_effect.nuke_radiation_field {
                            o.effects.area_effect.nuke_radiation_field_expires_frame = deadline;
                        }
                    } else {
                        o.life.demise.lifetime_update = Some(
                            generals_sim::object::lifetime::LifetimeTimer {
                                expire_at_frame: expires,
                                active: true,
                            },
                        );
                    }
                    if o.thing().template.body.body_kind.is_none() {
                        o.active_body_ledger.health.maximum = NUKE_RADIATION_FIELD_MAX_HEALTH;
                        Self::write_object_health_authority_aware(
                            o,
                            NUKE_RADIATION_FIELD_MAX_HEALTH,
                            &mut self.feedback.health_events,
                        );
                    }
                }
                let _ = self.special_ops.special_power_strikes.bind_radiation_object(rid, oid);
            }
        }
    }
}
