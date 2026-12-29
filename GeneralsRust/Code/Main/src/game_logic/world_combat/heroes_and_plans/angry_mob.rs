//! Angry Mob rock/molotov DumbProjectile flight and impact damage.
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Spawn Angry Mob rock/molotov DumbProjectile Bezier.
    pub fn spawn_angry_mob_projectile(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        intended: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
    ) -> Option<ObjectId> {
        self.spawn_angry_mob_projectile_with_effects(
            source_id,
            from,
            aim,
            intended,
            kind,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_angry_mob_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        intended: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_angry_mob::{
            ANGRY_MOB_PROJ_MAX_HEALTH, angry_mob_projectile_flight_frames,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = kind.projectile_name();
        if self.definitions.object_content.receiving_module_content.is_some() {
            if !self.ensure_host_spawn_template(name) {
                return None;
            }
        } else if !self.definitions.templates.contains_key(name) {
            if let Some(authored) = Self::build_template_from_asset_definition(name) {
                self.definitions.templates.insert(name.to_string(), authored);
            } else {
                let mut t = ThingTemplate::new(name);
                t.add_kind_of(KindOf::Projectile)
                    .set_health(ANGRY_MOB_PROJ_MAX_HEALTH)
                    .set_cost(0, 0);
                t.body.body_initial_health = Some(ANGRY_MOB_PROJ_MAX_HEALTH);
                self.definitions.templates.insert(name.to_string(), t);
            }
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let mut start = from;
        start.y = start.y.max(2.0);
        let pid =
            self.create_object_with_script_effects(name, team, start, None, presentation_effects)?;
        if let Some(projectile) = self.objects.get_mut(&pid) {
            projectile.note_producer(source_id);
            let flight_frames = std::num::NonZeroU32::new(
                angry_mob_projectile_flight_frames(start, aim, kind),
            )
            .unwrap_or(std::num::NonZeroU32::MIN);
            self.objects.replace_angry_mob_flight(
                pid,
                Some(generals_sim::angry_mob::AngryMobProjectileFlight {
                    kind,
                    from: start,
                    aim,
                    launch_frame: self.timing.frame,
                    flight_frames,
                    intended_target: intended,
                }),
            );
        }
        #[cfg(test)] { self.observations.combat.angry_mob_projectiles_spawned = self.observations.combat.angry_mob_projectiles_spawned.saturating_add(1); }
        Some(pid)
    }

    #[cfg(test)]
    pub fn update_angry_mob_projectiles(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_angry_mob_projectiles_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_angry_mob_projectiles_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_angry_mob::{
            AngryMobProjectileKind, angry_mob_projectile_bezier_point,
        };
        if !self.objects.has_angry_mob_flights() {
            return Ok(());
        }
        let frame = self.timing.frame;
        let flying: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                (object.is_alive() && self.objects.angry_mob_flight(*id).is_some()).then_some(*id)
            })
            .collect();
        struct Impact {
            id: ObjectId,
            source: Option<ObjectId>,
            intended: Option<ObjectId>,
            pos: glam::Vec3,
            kind: AngryMobProjectileKind,
        }
        let mut impacts = Vec::new();
        for id in flying {
            let (Some(object), Some(flight)) =
                (self.objects.get(&id), self.objects.angry_mob_flight(id))
            else {
                continue;
            };
            let source = object.work.producer_id;
            let elapsed = frame.saturating_sub(flight.launch_frame);
            let duration = flight.flight_frames.get();
            let t = (elapsed as f32 / duration as f32).clamp(0.0, 1.0);
            let position = angry_mob_projectile_bezier_point(flight.from, flight.aim, t, flight.kind);
            if !self.set_owned_object_position_with_effects(id, position, frame, presentation_effects) {
                continue;
            }
            if elapsed >= duration {
                impacts.push(Impact {
                    id,
                    source,
                    intended: flight.intended_target,
                    pos: flight.aim,
                    kind: flight.kind,
                });
            }
        }
        for Impact {
            id,
            source,
            intended,
            pos,
            kind,
        } in impacts
        {
            let team = self.objects.get(&id).map(|o| o.team);
            if let Some(o) = self.objects.get_mut(&id) {
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                self.objects.replace_angry_mob_flight(id, None);
                if !self.set_owned_object_position_with_effects(id, pos, self.timing.frame, presentation_effects) {
                    continue;
                }
            }
            let _ = self.apply_angry_mob_projectile_at_with_effects(
                pos,
                source,
                intended,
                kind,
                presentation_effects,
            )?;
            let _ = self.mark_object_for_destruction_with_effects(id, team, presentation_effects);
        }
        Ok(())
    }

    pub(crate) fn apply_angry_mob_projectile_at_with_effects(
        &mut self,
        impact: glam::Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_angry_mob::{
            ANGRY_MOB_MOLOTOV_DAMAGE_TYPE, ANGRY_MOB_MOLOTOV_DEATH_TYPE,
            ANGRY_MOB_ROCK_DAMAGE_TYPE, ANGRY_MOB_ROCK_DEATH_TYPE, AngryMobProjectileKind,
            angry_mob_possible_to_attack, angry_mob_projectile_damage_at,
            is_legal_angry_mob_damage_target,
        };

        let source_team = source
            .and_then(|sid| self.objects.get(&sid).map(|o| o.team))
            .unwrap_or(Team::Neutral);
        let radius = kind.radius();
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let victims: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if source.map(|s| s == *id).unwrap_or(false) {
                    return None;
                }
                if self.objects.angry_mob_flight(*id).is_some() {
                    return None;
                }
                if !angry_mob_possible_to_attack(
                    obj.is_kind_of(KindOf::Aircraft) || obj.identity.object_type == ObjectType::Aircraft,
                    obj.status.airborne_target,
                    obj.weapon_target_anti_mask(),
                ) {
                    return None;
                }
                let combat_kind = obj.is_kind_of(KindOf::Attackable)
                    || obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Infantry)
                    || obj.is_kind_of(KindOf::Vehicle);
                let same_team = obj.team == source_team;
                if !is_legal_angry_mob_damage_target(
                    obj.is_alive(),
                    same_team,
                    false,
                    obj.status.under_construction,
                    combat_kind,
                ) {
                    return None;
                }
                // RadiusDamageAffects ALLIES ENEMIES NEUTRALS residual — all teams.
                let _ = source_team;
                let _ = intended_target;
                let d = (obj.get_position() - impact).length();
                if d > radius + 0.001 {
                    return None;
                }
                Some((*id, d))
            })
            .collect();
        let (damage_name, death_name) = match kind {
            AngryMobProjectileKind::Molotov => {
                (ANGRY_MOB_MOLOTOV_DAMAGE_TYPE, ANGRY_MOB_MOLOTOV_DEATH_TYPE)
            }
            AngryMobProjectileKind::Rock => (ANGRY_MOB_ROCK_DAMAGE_TYPE, ANGRY_MOB_ROCK_DEATH_TYPE),
        };
        let damage_type = crate::game_logic::armor::damage_type_from_legacy_name(damage_name);
        let death_type = crate::game_logic::armor::death_type_from_legacy_name(death_name);
        for (vid, dist) in victims {
            let dmg = angry_mob_projectile_damage_at(kind, dist);
            if dmg <= 0.0 {
                continue;
            }
            let Some(victim) = self.objects.get(&vid) else {
                continue;
            };
            let birth = std::sync::Arc::downgrade(&victim.display.visual_draw_identity_token);
            let destroyed = self.apply_settled_damage_owned_with_effects(
                vid,
                dmg,
                source,
                damage_type,
                death_type,
                None,
                presentation_effects,
            )?;
            hits = hits.saturating_add(1);
            if destroyed {
                any_destroyed = true;
                if let Some(victim) = self.objects.get(&vid).filter(|obj| {
                    birth.as_ptr()
                        == std::sync::Arc::as_ptr(&obj.display.visual_draw_identity_token)
                }) {
                    let _ = self.mark_object_for_destruction_with_effects(
                        vid,
                        Some(victim.team),
                        presentation_effects,
                    );
                }
            }
        }
        Ok((hits, any_destroyed))
    }
}
