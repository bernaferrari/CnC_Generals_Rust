//! Host combat `impl GameLogic` — `missile_defenders`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use generals_sim::combat::laser_beam::{LaserBeamKind, LaserBeamLifetime};

impl GameLogic {
    /// C++ SpecialAbilityUpdate SpecialObject = LaserBeam residual for MD laser lock.
    pub fn spawn_missile_defender_laser_beam(
        &mut self,
        shooter_id: ObjectId,
        target_id: ObjectId,
        from: glam::Vec3,
        to: glam::Vec3,
    ) -> Option<ObjectId> {
        self.spawn_missile_defender_laser_beam_with_effects(
            shooter_id,
            target_id,
            from,
            to,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_missile_defender_laser_beam_with_effects(
        &mut self,
        shooter_id: ObjectId,
        target_id: ObjectId,
        from: glam::Vec3,
        to: glam::Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_missile_defender::{
            LASER_GUIDED_ATTACH_BONE, LASER_GUIDED_BEAM_LIFETIME_FRAMES,
            LASER_GUIDED_BEAM_MAX_HEALTH, LASER_GUIDED_SPECIAL_OBJECT,
        };
        use crate::game_logic::host_weapon_laser::ResidualWeaponLaser;
        use crate::game_logic::{KindOf, ThingTemplate};

        // One active LaserBeam special object per shooter residual.
        let stale: Vec<ObjectId> = self
            .objects
            .laser_beams()
            .filter_map(|(id, object, lifetime)| {
                (lifetime.kind == LaserBeamKind::MissileDefender
                    && object.producer_id == Some(shooter_id)).then_some(id)
            })
            .collect();
        for sid in stale {
            if let Some(o) = self.objects.get_mut(&sid) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
            }
            self.objects.replace_laser_beam(sid, None);
            let _ = self.mark_object_for_destruction_with_effects(sid, None, presentation_effects);
        }

        let beam_name = LASER_GUIDED_SPECIAL_OBJECT;
        if !self.templates.contains_key(beam_name) {
            let mut t = ThingTemplate::new(beam_name);
            t.add_kind_of(KindOf::Immobile)
                .set_health(LASER_GUIDED_BEAM_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(beam_name.to_string(), t);
        }
        let team = self
            .objects
            .get(&shooter_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        // Place near muzzle / shooter; presentation freezes full segment via weapon_lasers.
        let place = glam::Vec3::new(from.x, from.y + 8.0, from.z);
        let bid = self.create_object_with_script_effects(
            beam_name,
            team,
            place,
            None,
            presentation_effects,
        )?;
        let expires = self
            .frame
            .saturating_add(LASER_GUIDED_BEAM_LIFETIME_FRAMES.max(1));
        if let Some(o) = self.objects.get_mut(&bid) {
            o.producer_id = Some(shooter_id);
            o.set_body_max_health_with_mode(
                LASER_GUIDED_BEAM_MAX_HEALTH,
                crate::game_logic::object::MaxHealthChange::FullyHeal,
            );
            self.health_events
                .record_applied_heal(o.id, o.health.current);
        }
        self.objects.replace_laser_beam(bid, Some(LaserBeamLifetime {
            kind: LaserBeamKind::MissileDefender,
            expires_at: expires,
        }));
        self.weapon_lasers
            .retain(|laser| laser.from_id != shooter_id || laser.laser_name != beam_name);
        self.weapon_lasers
            .push(ResidualWeaponLaser::with_bone_lifetime(
                beam_name,
                LASER_GUIDED_ATTACH_BONE,
                shooter_id,
                Some(target_id),
                (from.x, from.y, from.z),
                (to.x, to.y, to.z),
                self.frame,
                LASER_GUIDED_BEAM_LIFETIME_FRAMES,
            ));
        self.missile_defender_laser_beams_spawned =
            self.missile_defender_laser_beams_spawned.saturating_add(1);
        Some(bid)
    }

    pub fn update_missile_defender_laser_beam_objects(&mut self) {
        self.update_missile_defender_laser_beam_objects_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_missile_defender_laser_beam_objects_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .laser_beams()
            .filter_map(|(id, object, lifetime)| {
                if lifetime.kind != LaserBeamKind::MissileDefender {
                    return None;
                }
                let producer_dead = object.producer_id.is_some_and(|producer| {
                    self.objects.get(&producer).is_none_or(|p| !p.is_alive() || p.status.destroyed)
                });
                (lifetime.expires_at <= frame || producer_dead).then_some(id)
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
            }
            self.objects.replace_laser_beam(id, None);
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
    }

    pub fn activate_missile_defender_laser_guided(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        self.activate_missile_defender_laser_guided_with_effects(
            object_id,
            target_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_missile_defender_laser_guided_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_hero_abilities::{
            LeftoverSaChannel, LeftoverSaKind, LeftoverSaPhase,
        };
        use crate::game_logic::host_missile_defender::{
            can_activate_laser_guided, is_missile_defender_template, laser_guided_in_start_range,
        };

        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        if !can_activate_laser_guided(
            is_missile_defender_template(&obj.template_name),
            obj.is_alive(),
        ) {
            return false;
        }
        if obj.secondary_weapon.is_none() {
            return false;
        }
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        if !target.is_alive() {
            return false;
        }
        // C++ update() aborts SPECIAL_MISSILE_DEFENDER_LASER_GUIDED vs structures.
        if target.is_kind_of(KindOf::Structure) {
            return false;
        }
        if target.status.stealthed && !target.status.detected {
            return false;
        }
        let src_pos = obj.get_position();
        let tgt_pos = target.get_position();
        let dist = {
            let dx = src_pos.x - tgt_pos.x;
            let dz = src_pos.z - tgt_pos.z;
            (dx * dx + dz * dz).sqrt()
        };
        if !laser_guided_in_start_range(dist) {
            // C++ initiateIntent then update() approachTarget (aiMoveToObject).
            self.hero_abilities.set_leftover_channel(
                object_id,
                LeftoverSaChannel::new(
                    LeftoverSaKind::LaserGuided,
                    target_id,
                    LeftoverSaPhase::Facing,
                    0,
                ),
            );
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.set_order_target_with_operation(
                    Some(target_id),
                    &mut self.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                obj.set_ai_state(
                    AIState::SpecialAbility,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            self.path_approach_with_state_ignoring(
                object_id,
                tgt_pos,
                AIState::SpecialAbility,
                Some(target_id),
            );
            return true;
        }

        self.start_leftover_laser_guided_preparation_with_effects(
            object_id,
            target_id,
            src_pos,
            tgt_pos,
            presentation_effects,
        );
        true
    }

    /// C++ `SpecialAbilityUpdate::startPreparation` for MD laser.
    fn start_leftover_laser_guided_preparation(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        src_pos: glam::Vec3,
        tgt_pos: glam::Vec3,
    ) {
        self.start_leftover_laser_guided_preparation_with_effects(
            object_id,
            target_id,
            src_pos,
            tgt_pos,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn start_leftover_laser_guided_preparation_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        src_pos: glam::Vec3,
        tgt_pos: glam::Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_hero_abilities::{
            LeftoverSaChannel, LeftoverSaKind, LeftoverSaPhase, leftover_sa_timings,
        };
        use crate::game_logic::host_missile_defender::{
            LASER_GUIDED_ATTACH_BONE, LASER_GUIDED_INITIATE_AUDIO,
        };

        let timings = leftover_sa_timings(LeftoverSaKind::LaserGuided);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_ai_state(
                AIState::SpecialAbility,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.set_status_using_ability(true);
        }
        let (beam_from, beam_to) = self
            .special_ability_laser_endpoints_from_bone(
                object_id,
                target_id,
                LASER_GUIDED_ATTACH_BONE,
                presentation_effects.pristine_bones,
            )
            .unwrap_or((src_pos, tgt_pos));
        // C++ startPreparation creates LaserBeam SpecialObject immediately.
        let special_object_id = self.spawn_missile_defender_laser_beam_with_effects(
            object_id,
            target_id,
            beam_from,
            beam_to,
            presentation_effects,
        );
        let mut channel = LeftoverSaChannel::new(
            LeftoverSaKind::LaserGuided,
            target_id,
            LeftoverSaPhase::Preparing,
            timings.prep_ms,
        );
        channel.special_object_id = special_object_id;
        self.hero_abilities.set_leftover_channel(object_id, channel);

        self.queue_audio_event(
            AudioEventRequest::new(LASER_GUIDED_INITIATE_AUDIO)
                .with_object(object_id)
                .with_position(src_pos)
                .with_priority(160),
        );
        self.leftover_sa_notify_start_preparation_with_recipient(
            object_id,
            LeftoverSaKind::LaserGuided,
            presentation_effects.script_events,
        );
    }

    pub(crate) fn update_leftover_laser_guided_channels(&mut self, dt: f32) {
        self.update_leftover_laser_guided_channels_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_leftover_laser_guided_channels_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::KindOf;
        use crate::game_logic::host_hero_abilities::{
            LeftoverSaKind, LeftoverSaPhase, leftover_sa_timings, leftover_within_abort_range,
        };
        use crate::game_logic::host_missile_defender::laser_guided_in_start_range;
        const EPS: f32 = 0.000_1;
        let ids: Vec<ObjectId> = self
            .hero_abilities
            .leftover_channels
            .iter()
            .filter_map(|(id, ch)| {
                if ch.kind == LeftoverSaKind::LaserGuided {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for object_id in ids {
            let Some(channel) = self.hero_abilities.leftover_channel(object_id).copied() else {
                continue;
            };
            let timings = leftover_sa_timings(LeftoverSaKind::LaserGuided);
            let Some((src_pos, tgt_pos, tgt_alive, is_structure, stealth_hidden, can_move)) =
                self.objects.get(&object_id).and_then(|src| {
                    self.objects.get(&channel.target_id).map(|tgt| {
                        (
                            src.get_position(),
                            tgt.get_position(),
                            tgt.is_alive(),
                            tgt.is_kind_of(KindOf::Structure),
                            tgt.status.stealthed && !tgt.status.detected,
                            src.can_move(),
                        )
                    })
                })
            else {
                self.leftover_kill_special_objects_with_effects(object_id, presentation_effects);
                self.hero_abilities.take_leftover_channel(object_id);
                continue;
            };
            let dist = {
                let dx = src_pos.x - tgt_pos.x;
                let dz = src_pos.z - tgt_pos.z;
                (dx * dx + dz * dz).sqrt()
            };
            // C++ continuePreparation: dead, structure/stealth (update shouldAbort), or
            // getRelationship == ALLIES ("captured by a colleague") kills the laser.
            if !tgt_alive
                || is_structure
                || stealth_hidden
                || self.leftover_sa_target_is_ally(object_id, channel.target_id)
            {
                self.leftover_kill_special_objects_with_effects(object_id, presentation_effects);
                self.hero_abilities.take_leftover_channel(object_id);
                continue;
            }
            if channel.phase != LeftoverSaPhase::Preparing {
                // C++ approachTarget until StartAbilityRange; abort range is prep-only.
                if laser_guided_in_start_range(dist) {
                    self.start_leftover_laser_guided_preparation_with_effects(
                        object_id,
                        channel.target_id,
                        src_pos,
                        tgt_pos,
                        presentation_effects,
                    );
                } else if can_move {
                    self.path_approach_with_state_ignoring(
                        object_id,
                        tgt_pos,
                        AIState::SpecialAbility,
                        Some(channel.target_id),
                    );
                }
                continue;
            }
            if !leftover_within_abort_range(dist, timings.abort_range) {
                self.leftover_kill_special_objects_with_effects(object_id, presentation_effects);
                self.hero_abilities.take_leftover_channel(object_id);
                continue;
            }
            // C++ continuePreparation re-initLaser each prep / persist-prep frame.
            let _ = self.reinit_special_ability_laser_with_effects(
                object_id,
                channel.target_id,
                channel.special_object_id,
                presentation_effects,
            );
            let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
            if remaining > EPS {
                self.hero_abilities.set_leftover_channel(
                    object_id,
                    crate::game_logic::host_hero_abilities::LeftoverSaChannel {
                        remaining_seconds: remaining,
                        ..channel
                    },
                );
                continue;
            }
            // C++ triggerAbilityEffect (SpecialAbilityUpdate.cpp:1276-1293): only
            // while the SECONDARY weapon exists, setWeaponLock(SECONDARY,
            // LOCKED_TEMPORARILY) then aiAttackObject. WeaponSet.cpp:1053-1056
            // refuses a temporary lock under a permanent user lock (that slot
            // keeps firing); reload (Object.cpp:1464-1467) and any player
            // command (GameLogicDispatch.cpp:104-106) release it again.
            if self
                .objects
                .get(&object_id)
                .is_some_and(|obj| obj.weapon_slot(1).is_some())
            {
                if let Some(obj) = self.objects.get_mut(&object_id) {
                    obj.set_weapon_lock(1, crate::game_logic::WeaponLockType::LockedTemporarily);
                }
                let _ = self.engage_target_decision_aware(object_id, channel.target_id);
            }
            self.missile_defender_residual_laser_specials = self
                .missile_defender_residual_laser_specials
                .saturating_add(1);
            // PersistentPrepTime 500ms keeps the beam and re-triggers.
            let mut persist = crate::game_logic::host_hero_abilities::LeftoverSaChannel::new(
                LeftoverSaKind::LaserGuided,
                channel.target_id,
                LeftoverSaPhase::Preparing,
                timings.persist_prep_ms,
            );
            persist.special_object_id = channel.special_object_id;
            self.hero_abilities.set_leftover_channel(object_id, persist);
        }
    }

    #[cfg(test)]
    pub fn activate_missile_defender_laser_guided_for_test(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        self.activate_missile_defender_laser_guided(object_id, target_id)
    }

    /// Record Combat Cycle residual rider load honesty.
    pub fn record_combat_cycle_residual_load(&mut self) {
        self.combat_cycle_residual_loads = self.combat_cycle_residual_loads.saturating_add(1);
    }

    /// Apply residual rider weapon switch to a Combat Cycle (RiderChangeContain residual).
    ///
    /// Fail-closed: not full STATUS_RIDER death OCL / scuttle / stealth matrix.
    pub fn apply_combat_cycle_rider(
        &mut self,
        object_id: ObjectId,
        rider: crate::game_logic::host_combat_cycle::CombatCycleRider,
    ) -> bool {
        use crate::game_logic::host_combat_cycle::{
            CombatCycleRider, combat_cycle_weapon_for_rider, is_kell_snipe_transfer_rider, transfer_next_shot_last_fire_time,
        };

        let occupant_fire = {
            let Some(obj) = self.objects.get(&object_id) else {
                return false;
            };
            obj.contained_units().first().and_then(|oid| {
                self.objects.get(oid).and_then(|o| {
                    let kell = matches!(rider, CombatCycleRider::JarmenKell)
                        || is_kell_snipe_transfer_rider(
                            o.is_kind_of(KindOf::Hero),
                            o.is_kind_of(KindOf::Salvager),
                            &o.template_name,
                        );
                    if !kell {
                        return None;
                    }
                    o.secondary_weapon
                        .as_ref()
                        .or(o.weapon.as_ref())
                        .map(|w| w.last_fire_time)
                })
            })
        };

        let catalog = self.weapon_definitions.as_ref();
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        let parsed_rider_change = obj.thing().template.contain_module.kind
            == crate::game_logic::ContainModuleKind::RiderChange
            && obj
                .thing()
                .template
                .contain_module
                .has_supported_rider_change_roster();
        // hq-2qedt.275: gate on container state (installed residual transport
        // or authored RiderChangeContain), never the template basename.
        if !obj.is_combat_cycle_style_container() && !parsed_rider_change {
            return false;
        }

        obj.combat_cycle_rider = rider.as_u8();
        if parsed_rider_change || obj.thing().template.has_receiving_weapon_sets() {
            // Parsed RiderChange owns its selected weapon set, even when
            // there is no receiving weapon row to bind.
            self.combat_cycle_residual_rider_switches =
                self.combat_cycle_residual_rider_switches.saturating_add(1);
            return true;
        }
        // cnc-7nw / C++ RiderChangeContain.cpp:199,269 + WeaponSet.h:74-81:
        // the container object owns the exact per-slot RIDER model condition
        // of its active rider class.  Clear the whole bank, then raise only
        // the active rider's slot bit — never contiguously by occupant
        // count.  (Parsed RiderChange bikes return above: their containment
        // transaction owns the authored per-slot mask instead.)
        {
            use crate::game_logic::host_enum_table_residual::{
                rider1_model_bit, rider2_model_bit, rider3_model_bit, rider4_model_bit,
                rider5_model_bit, rider6_model_bit, rider7_model_bit, rider8_model_bit,
            };
            let rider_bits = [
                rider1_model_bit(),
                rider2_model_bit(),
                rider3_model_bit(),
                rider4_model_bit(),
                rider5_model_bit(),
                rider6_model_bit(),
                rider7_model_bit(),
                rider8_model_bit(),
            ];
            for b in rider_bits {
                obj.model_condition_bits &= !(1u128 << b);
            }
            let slot = rider.as_u8();
            if slot > 0 {
                obj.model_condition_bits |= 1u128 << rider_bits[(slot as usize - 1).min(7)];
            }
        }
        if let Some(name) =
            crate::game_logic::host_combat_cycle::combat_cycle_weapon_name_for_rider(rider)
        {
            let mut weapon = catalog.and_then(|catalog| catalog.instantiate(name))
                .or_else(|| combat_cycle_weapon_for_rider(rider));
            if let Some(w) = &mut weapon {
                // Force residual stats from host residual table.
                if let Some(stats) = combat_cycle_weapon_for_rider(rider) {
                    w.damage = stats.damage;
                    w.range = stats.range;
                    w.min_range = stats.min_range;
                    w.reload_time = stats.reload_time;
                    w.can_target_air = stats.can_target_air;
                    w.can_target_ground = stats.can_target_ground;
                    w.projectile_speed = stats.projectile_speed;
                    w.ammo = stats.ammo;
                }
                if let Some(fire) = occupant_fire {
                    transfer_next_shot_last_fire_time(fire, w);
                }
            }

            let _ = obj.replace_weapon_set_slot(0, weapon);
            if let Some(fire) = occupant_fire {
                if let Some(sec) = obj.secondary_weapon.as_mut() {
                    transfer_next_shot_last_fire_time(fire, sec);
                }
            }
        } else {
            let _ = obj.replace_weapon_set_slot(0, None);
            let _ = obj.replace_weapon_set_slot(1, None);
        }

        self.combat_cycle_residual_rider_switches =
            self.combat_cycle_residual_rider_switches.saturating_add(1);
        true
    }

    /// Refresh Combat Cycle weapon from current occupant residual.
    ///
    /// Empty bike → PRIMARY NONE; single rider → rider weapon residual.
    pub fn refresh_combat_cycle_rider_weapon(&mut self, container_id: ObjectId) {
        use crate::game_logic::host_combat_cycle::{
            CombatCycleRider, combat_cycle_weapon_for_rider, rider_from_template_name,
        };

        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        let parsed_rider_change = container.thing().template.contain_module.kind
            == crate::game_logic::ContainModuleKind::RiderChange
            && container
                .thing()
                .template
                .contain_module
                .has_supported_rider_change_roster();
        if parsed_rider_change {
            // RiderChange's containment transaction owns its condition and
            // selected weapons; never replace them with the residual table.
            return;
        }
        if !container.is_combat_cycle_style_container() {
            return;
        }
        let occupants = container.contained_units();
        let rider = if let Some(first) = occupants.first() {
            self.objects
                .get(first)
                .map(|o| rider_from_template_name(&o.template_name))
                .unwrap_or(CombatCycleRider::None)
        } else if container.combat_cycle_rider > 0 {
            // Spawn InitialPayload residual without a live occupant object:
            // keep current rider class when no occupants tracked yet.
            CombatCycleRider::from_u8(container.combat_cycle_rider)
        } else {
            CombatCycleRider::None
        };

        // When occupants present, force rider from them; when empty and no
        // spawn residual, clear weapon.
        let rider = if occupants.is_empty() && container.combat_cycle_rider == 0 {
            CombatCycleRider::None
        } else if !occupants.is_empty() {
            rider
        } else {
            // Occupants empty but spawn rider still set: keep spawn residual.
            CombatCycleRider::from_u8(container.combat_cycle_rider)
        };

        let _ = combat_cycle_weapon_for_rider(rider);
        let _ = self.apply_combat_cycle_rider(container_id, rider);
    }

    /// Advance Toxin Tractor poison field residual zones (medium spray + small death).
    pub(in super::super) fn update_toxin_tractor_poison_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_toxin_tractor_poison_zones_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn update_toxin_tractor_poison_zones_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.toxin_tractor.active_zones().is_empty() {
            return Ok(());
        }
        {
            use crate::game_logic::host_toxin_tractor::{
                AnthraxResidualTier, TOXIN_MED_FIELD_MAX_HEALTH,
                TOXIN_MED_FIELD_MAX_HEALTH_UPGRADED, TOXIN_POISON_FIELD_GAMMA_MEDIUM_OBJECT,
                TOXIN_POISON_FIELD_MEDIUM_OBJECT, TOXIN_POISON_FIELD_UPGRADED_MEDIUM_OBJECT,
            };
            use crate::game_logic::world_objects::contamination_field_objects::ContaminationFieldObjectKind;

            let pending: Vec<(u32, ObjectId, Team, Vec3, u32, AnthraxResidualTier)> = self
                .toxin_tractor
                .active_zones()
                .iter()
                .filter(|zone| zone.object_id.is_none())
                .map(|zone| {
                    (
                        zone.id,
                        zone.source_object,
                        zone.source_team,
                        zone.position,
                        zone.expires_frame,
                        zone.anthrax_tier,
                    )
                })
                .collect();
            for (zone_id, source, team, position, expires_frame, tier) in pending {
                let (template, max_health) = match tier {
                    AnthraxResidualTier::None => (
                        TOXIN_POISON_FIELD_MEDIUM_OBJECT,
                        TOXIN_MED_FIELD_MAX_HEALTH,
                    ),
                    AnthraxResidualTier::Beta => (
                        TOXIN_POISON_FIELD_UPGRADED_MEDIUM_OBJECT,
                        TOXIN_MED_FIELD_MAX_HEALTH_UPGRADED,
                    ),
                    AnthraxResidualTier::Gamma => (
                        TOXIN_POISON_FIELD_GAMMA_MEDIUM_OBJECT,
                        TOXIN_MED_FIELD_MAX_HEALTH_UPGRADED,
                    ),
                };
                if let Some(object_id) = self.spawn_contamination_field_object_with_effects(
                    ContaminationFieldObjectKind::Toxin,
                    template,
                    team,
                    position,
                    source,
                    expires_frame,
                    max_health,
                    presentation_effects,
                ) {
                    self.toxin_tractor.bind_toxin_object(zone_id, object_id);
                }
            }
        }
        let object_positions: Vec<(ObjectId, Vec3, Team, bool, f32, f32, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    obj.geometry_info().center_height(),
                    obj.geometry_info().bounding_sphere_radius(),
                    obj.is_significantly_above_terrain(),
                )
            })
            .collect();
        let plans = self
            .toxin_tractor
            .plan_due_ticks_with_geometry(self.frame, &object_positions);
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let receiving_damage_target_id = target.id;
                    let killed = self.apply_residual_damage_owned_with_effects(
                        receiving_damage_target_id,
                        hit.damage,
                        Some(plan.source_object),
                        crate::game_logic::host_poisoned_behavior::poison_weapon_damage_type(),
                        plan.death_type,
                        None,
                        presentation_effects,
                    )?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(
                    id,
                    Some(killer_team),
                    presentation_effects,
                );
            }

            self.toxin_tractor.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.toxin_tractor.prune_expired(frame);
        Ok(())
    }

    pub fn apply_comanche_rocket_pod_area_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_comanche_rocket_pod_area_at_with_effects(
            impact,
            source,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_comanche_rocket_pod_area_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_comanche_rocket_pods::{
            ROCKET_POD_AUDIO, ROCKET_POD_DAMAGE_TYPE, ROCKET_POD_DEATH_TYPE,
            ROCKET_POD_SECONDARY_RADIUS, is_legal_rocket_pod_splash_target,
            rocket_pod_damage_at_distance,
        };

        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>)> = Vec::new();
        let source_team = source.and_then(|id| self.objects.get(&id).map(|o| o.team));

        let candidates: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if source == Some(*id) {
                    return None;
                }
                let combat_kind = obj.is_kind_of(KindOf::Attackable)
                    || obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Infantry)
                    || obj.is_kind_of(KindOf::Vehicle)
                    || obj.is_kind_of(KindOf::Aircraft);
                if !is_legal_rocket_pod_splash_target(
                    obj.is_alive(),
                    false,
                    obj.status.under_construction,
                    combat_kind,
                ) {
                    return None;
                }
                let pos = obj.get_position();
                let dist = {
                    let dx = impact_xz.0 - pos.x;
                    let dz = impact_xz.1 - pos.z;
                    (dx * dx + dz * dz).sqrt()
                };
                if dist <= ROCKET_POD_SECONDARY_RADIUS {
                    Some((*id, dist))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist) in candidates {
            let dmg = rocket_pod_damage_at_distance(dist);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let receiving_damage_target_id = obj.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_target_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(
                        ROCKET_POD_DAMAGE_TYPE,
                    ),
                    crate::game_logic::armor::death_type_from_legacy_name(
                        ROCKET_POD_DEATH_TYPE,
                    ),
                    None,
                    presentation_effects,
                )?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    destroy_ids.push((id, source_team));
                }
            }
        }

        for (id, killer) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
        }

        self.comanche_rocket_pod_residual_area_attacks = self
            .comanche_rocket_pod_residual_area_attacks
            .saturating_add(1);
        self.comanche_rocket_pod_residual_units_hit = self
            .comanche_rocket_pod_residual_units_hit
            .saturating_add(hits);

        self.queue_audio_event(
            AudioEventRequest::new(ROCKET_POD_AUDIO)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact never spawns a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

    /// Residual Sentry Drone auto-fire: a gun-equipped Sentry acquires the
    /// nearest enemy in weapon range without a manual AttackObject order.
    /// The acquired victim remains a normal pending attack while the exact
    /// parsed DeployStyleAIUpdate module unpacks; only ReadyToAttack may deal
    /// damage. Fail-closed: no guessed turret alignment/manual animation/LOS.
    pub(in super::super) fn try_sentry_drone_residual_fire(&mut self, sentry_id: ObjectId) {
        self.try_sentry_drone_residual_fire_with_effects(
            sentry_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        ).expect("receiving projectile admission failed")
    }

    pub(in super::super) fn try_sentry_drone_residual_fire_with_effects(
        &mut self,
        sentry_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_sentry_drone::is_legal_sentry_auto_fire_target;

        let Some(attacker) = self.objects.get(&sentry_id) else {
            return Ok(());
        };
        // The name-based residual identifies the Sentry's separate gun-upgrade
        // feature, but DeployStyle weapon authority itself comes solely from
        // the parsed Behavior module. A Sentry-shaped test/mod template
        // without `TurretsFunctionOnlyWhenDeployed = Yes` must not get this
        // deploy-only auto-fire behavior by basename fallback.
        let deploy_only_turret = attacker
            .get_template()
            .deploy_style_metadata
            .as_ref()
            .is_some_and(|metadata| metadata.turrets_function_only_when_deployed);
        if !deploy_only_turret
            || !attacker.is_alive()
            || attacker.weapon.is_none()
            || !attacker.can_attack()
        {
            return Ok(());
        }
        let Some(weapon) = attacker.weapon.as_ref() else {
            return Ok(());
        };

        let team = attacker.team;
        let range = attacker.attack_range_for_slot_with_solo_set(0, weapon.range, &self.solo_weapon_bonus_set);
        let fire_pos = attacker.get_position();

        // Pure residual acquire query (fire decision choice phase).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .map(|(&id, obj)| {
                let combat_kind = generals_sim::target_acquisition::combat_target_kind(
                    obj.is_kind_of(KindOf::Attackable),
                    obj.is_kind_of(KindOf::Structure),
                    obj.is_kind_of(KindOf::Infantry),
                    obj.is_kind_of(KindOf::Vehicle),
                    obj.is_kind_of(KindOf::Aircraft),
                );
                generals_sim::target_acquisition::AcquisitionCandidate {
                    id,
                    team: obj.team,
                    position: obj.get_position(),
                    is_alive: obj.is_alive(),
                    is_neutral: obj.team == Team::Neutral,
                    under_construction: obj.status.under_construction,
                    combat_kind,
                    effectively_stealthed: obj.is_effectively_stealthed(),
                    is_air: obj.is_kind_of(KindOf::Aircraft) || obj.status.airborne_target,
                    eject_invulnerable: obj.is_eject_invulnerable(),
                }
            })
            .collect();
        let best = generals_sim::target_acquisition::pick_nearest_target(
            sentry_id,
            team,
            fire_pos,
            candidates,
            |_| range,
            |c| {
                let stealthed_hidden = c.effectively_stealthed && c.team != team;
                is_legal_sentry_auto_fire_target(
                    c.is_alive,
                    c.team == team,
                    c.is_neutral,
                    c.under_construction,
                    c.combat_kind,
                    stealthed_hidden,
                )
            },
        );

        let Some((target_id, _, _)) = best else {
            return Ok(());
        };

        // Keep an acquired target while the unpack timer runs. The regular
        // combat path owns subsequent target validity checks, so a destroyed
        // target is cleared through stop_attack_decision_aware before it can
        // become a stale post-deploy shot.
        if let Some(attacker) = self.objects.get_mut(&sentry_id) {
            attacker.note_attack_target_with_operation(
                target_id,
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            let entered_attack = !matches!(
                attacker.ai_state(),
                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
            );
            if entered_attack {
                attacker.set_ai_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            {}
        }
        if !self.ensure_deploy_style_ready_to_fire(sentry_id) {
            return Ok(());
        }

        if !self.fire_owned_passive_weapon_with_effects(
            sentry_id,
            target_id,
            0,
            fire_pos,
            presentation_effects,
        )? {
            return Ok(());
        }
        if self
            .objects
            .get(&target_id)
            .is_none_or(|target| !target.is_alive())
        {
            self.stop_attack_decision_aware(sentry_id);
        }

        self.sentry_drone_residual_auto_fires =
            self.sentry_drone_residual_auto_fires.saturating_add(1);
        Ok(())
    }

    /// Residual: attach Scout or Hellfire drone to a master vehicle (Humvee residual).
    ///
    /// Spawns the drone near the master and records attach honesty. Does not
    /// grant the master upgrade (callers grant first, like Object::giveUpgrade).
    /// Fail-closed: not full ObjectCreationUpgrade ConflictsWith / ProductionUpdate.
    pub fn residual_attach_slave_drone(
        &mut self,
        master_id: ObjectId,
        kind: crate::game_logic::host_slave_drones::SlaveDroneKind,
    ) -> Option<ObjectId> {
        self.residual_attach_slave_drone_with_effects(
            master_id,
            kind,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn residual_attach_slave_drone_with_effects(
        &mut self,
        master_id: ObjectId,
        kind: crate::game_logic::host_slave_drones::SlaveDroneKind,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.residual_attach_slave_drone_with_interpreter_and_effects(
            master_id,
            kind,
            None,
            presentation_effects,
        )
    }

    pub(crate) fn residual_attach_slave_drone_with_interpreter_and_effects(
        &mut self,
        master_id: ObjectId,
        kind: crate::game_logic::host_slave_drones::SlaveDroneKind,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.residual_attach_slave_drone_checked(master_id, kind, interpreter, presentation_effects)
            .unwrap_or_else(|error| {
                log::error!("{error}");
                None
            })
    }

    pub(crate) fn residual_attach_slave_drone_checked(
        &mut self,
        master_id: ObjectId,
        kind: crate::game_logic::host_slave_drones::SlaveDroneKind,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        use crate::game_logic::host_slave_drones::{
            SlaveDroneKind, drone_spawn_offset_from_master, is_slave_drone_master_template,
        };

        let (team, master_pos, owner_player_id, master_spawn_birth) = {
            let Some(master) = self.objects.get(&master_id) else {
                return Ok(None);
            };
            if !master.is_alive() || master.status.under_construction {
                return Ok(None);
            }
            if !is_slave_drone_master_template(&master.template_name) {
                return Ok(None);
            }
            (
                master.team,
                master.get_position(),
                master.owner_player_id,
                (master.visual_object_generation, self.visual_world_epoch),
            )
        };

        // A receiving world must bind this world's effective inherited
        // definition before examining SlavedUpdate; never consult a foreign
        // asset-manager projection for an absent or stale host template.
        let drone_tpl_name = kind.template_name();
        if self.receiving_module_content.is_some() {
            if !self.ensure_host_spawn_template(drone_tpl_name) {
                return Ok(None);
            }
        } else if !self.templates.contains_key(drone_tpl_name) {
            let Some(template) = Self::build_template_from_asset_definition(drone_tpl_name) else {
                return Ok(None);
            };
            self.templates.insert(drone_tpl_name.to_string(), template);
        }
        if !self
            .templates
            .get(drone_tpl_name)
            .is_some_and(|template| template.slaved_update_metadata.is_some())
        {
            return Ok(None);
        }
        crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();

        let (ox, oz) = drone_spawn_offset_from_master(kind);
        let spawn_pos = Vec3::new(master_pos.x + ox, master_pos.y, master_pos.z + oz);
        let creation = self.create_object_for_owner_or_team_with_birth_checked(
            drone_tpl_name,
            team,
            owner_player_id,
            spawn_pos,
            interpreter,
            presentation_effects,
        );
        let (drone_id, drone_birth) = match creation {
            Ok(Some(created)) => created,
            Ok(None) => return Ok(None),
            Err(error) => {
                if let Some((child_id, (generation, epoch))) = error.committed {
                    if self.spawn_identity_matches(child_id, generation, epoch) {
                        self.destroy_object_with_effects(child_id, presentation_effects)?;
                    }
                }
                return Err(error.error);
            }
        };
        // Creation callbacks may remove or replace the intended master. C++
        // holds the original Object pointer; never bind by its recycled ID.
        if !self.spawn_identity_matches(master_id, master_spawn_birth.0, master_spawn_birth.1) {
            if self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1) {
                self.destroy_object_with_effects(drone_id, presentation_effects)?;
            }
            return Err(generals_sim::GameLogicError::InvalidObject(master_id.0));
        }
        if !self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1) {
            return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0));
        }

        if let Some(drone) = self.objects.get_mut(&drone_id) {
            // C++ SpawnBehavior.cpp:637 sets producer before invoking the
            // first SlavedUpdateInterface::onEnslave callback.
            drone.producer_id = Some(master_id);
        } else {
            return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0));
        }
        if !self.enslave_owned_drone(drone_id, master_id, master_spawn_birth) {
            if self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1) {
                self.destroy_object_with_effects(drone_id, presentation_effects)?;
            }
            return Err(generals_sim::GameLogicError::ModuleError(
                "spawned slave drone could not bind to its original master birth".into(),
            ));
        }

        // C++ startSlavedEffects (SlavedUpdate.cpp:700-701) OBJECT_STATUS_UNSELECTABLE.
        if let Some(drone) = self.objects.get_mut(&drone_id) {
            drone.set_status_unselectable(true);
            // UpgradeDie is bound at create from the drone's authored module
            // (UpgradeDie.cpp m_upgradeName); attach never names one by kind.
        }
        if !self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1)
            || !self.spawn_identity_matches(master_id, master_spawn_birth.0, master_spawn_birth.1)
        {
            return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0));
        }

        // SpawnBehavior aggregate rank synchronization occurs at spawn.
        // SlavedUpdate itself does not resynchronize veterancy every frame.
        let (master_level, drone_level) =
            match (self.objects.get(&master_id), self.objects.get(&drone_id)) {
                (Some(m), Some(d)) => (m.experience.level, d.experience.level),
                _ => return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0)),
            };
        let (sync_master, sync_drone) =
            crate::game_logic::host_slave_drones::synced_spawn_veterancy(master_level, drone_level);
        let health_bonus = self.veterancy_health_bonus;
        if sync_master != master_level {
            self.with_object_veterancy_feedback_and_locomotors(
                master_id,
                |master, audio, feedback, locomotors| {
                    master.set_min_veterancy_level_with_health_bonus_table(
                        sync_master,
                        &health_bonus,
                        audio,
                        feedback,
                        locomotors,
                    )
                },
            );
        }
        if !self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1)
            || !self.spawn_identity_matches(master_id, master_spawn_birth.0, master_spawn_birth.1)
        {
            return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0));
        }
        if sync_drone != drone_level {
            self.with_object_veterancy_feedback_and_locomotors(
                drone_id,
                |drone, audio, feedback, locomotors| {
                    drone.set_min_veterancy_level_with_health_bonus_table(
                        sync_drone,
                        &health_bonus,
                        audio,
                        feedback,
                        locomotors,
                    )
                },
            );
        }
        if !self.spawn_identity_matches(drone_id, drone_birth.0, drone_birth.1)
            || !self.spawn_identity_matches(master_id, master_spawn_birth.0, master_spawn_birth.1)
        {
            return Err(generals_sim::GameLogicError::InvalidObject(drone_id.0));
        }

        // C++ ObjectCreationUpgrade never sets the master upgrade bit; that is
        // Object::giveUpgrade's job before the creation module fires.
        match kind {
            SlaveDroneKind::Scout => {
                self.scout_drone_residual_attaches =
                    self.scout_drone_residual_attaches.saturating_add(1);
            }
            SlaveDroneKind::Hellfire => {
                self.hellfire_drone_residual_attaches =
                    self.hellfire_drone_residual_attaches.saturating_add(1);
            }
            SlaveDroneKind::Battle => {
                self.battle_drone_residual_attaches =
                    self.battle_drone_residual_attaches.saturating_add(1);
            }
        }

        Ok(Some(drone_id))
    }

    /// Host bunker-buster residual registry (tests / HUD honesty).
    pub fn bunker_buster_residual(
        &self,
    ) -> &crate::game_logic::host_bunker_buster::HostBunkerBusterRegistry {
        &self.bunker_buster
    }

    /// Apply BunkerBuster residual to a structure target:
    /// 100 typed occupant damage + force-exit (C++ harmAndForceExitAllContained)
    /// and amplified structure damage vs bunkers.
    ///
    /// Returns (occupants_killed, structure_damage_applied, structure_destroyed).
    pub(in super::super) fn apply_bunker_buster_to_target(
        &mut self,
        target_id: ObjectId,
        attacker_team: Team,
        base_weapon_damage: f32,
        attacker_id: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, f32, bool)> {
        self.apply_bunker_buster_to_target_with_effects(
            target_id,
            attacker_team,
            base_weapon_damage,
            attacker_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn apply_bunker_buster_to_target_with_effects(
        &mut self,
        target_id: ObjectId,
        attacker_team: Team,
        base_weapon_damage: f32,
        attacker_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, f32, bool)> {
        use crate::game_logic::host_bunker_buster::{
            BUNKER_BUSTER_AUDIO, BUNKER_BUSTER_HARM_AMOUNT, BUNKER_BUSTER_OCCUPANT_WEAPON,
            BUNKER_BUSTER_SHOCKWAVE_DAMAGE, BUNKER_BUSTER_SHOCKWAVE_RADIUS,
            BUNKER_BUSTER_SHOCKWAVE_WEAPON, STEALTH_JET_MISSILE_DAMAGE_TYPE,
            STEALTH_JET_MISSILE_DEATH_TYPE, bunker_buster_structure_damage,
            is_bunker_structure_name,
        };

        let (occupants, is_bunker, target_pos, is_tunnel) = {
            let Some(target) = self.objects.get(&target_id) else {
                return Ok((0, 0.0, false));
            };
            let tunnel = target.is_tunnel_network_style_container();
            let occ = if tunnel {
                self.tunnel_network.contained_for_player(target.tunnel_system_key())
            } else {
                target.contained_units()
            };
            let bunker = is_bunker_structure_name(&target.template_name)
                || target
                    .building_data
                    .as_ref()
                    .map(|b| {
                        matches!(
                            b.building_type,
                            crate::game_logic::buildings::BuildingType::Bunker
                        ) || b.max_garrison > 0
                    })
                    .unwrap_or(false);
            (occ, bunker, target.get_position(), tunnel)
        };
        let had_occupants = !occupants.is_empty();
        let mut kills = 0u32;
        let mut destroy_ids: Vec<ObjectId> = Vec::new();
        let rail_birth = self.objects.get(&target_id).and_then(|target| {
            (target.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport)
                .then_some(target.visual_object_generation)
        });
        let rail = rail_birth.is_some();

        // OpenContain::harmAndForceExitAllContained removes and harms each
        // rider before visiting the next; bonus restarts belong to that order.
        let mut occupants = occupants.into_iter();
        loop {
            let occ_id = if rail {
                let Some(id) = self.objects.get(&target_id)
                    .filter(|target| Some(target.visual_object_generation) == rail_birth)
                    .and_then(|target| target.contained_unit_ids().first().copied()) else { break };
                let Some(rider_birth) = self.objects.get(&id).map(|rider| rider.visual_object_generation) else { break };
                if !self.railed_remove_contained_with_effects(target_id, id, presentation_effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?
                {
                    break;
                }
                if !self.objects.get(&id).is_some_and(|rider| rider.visual_object_generation == rider_birth) {
                    continue;
                }
                id
            } else {
                let Some(id) = occupants.next() else { break };
                let Some(birth) = self.objects.get(&id).map(|rider| rider.visual_object_generation)
                else {
                    continue;
                };
                let epoch = self.visual_world_epoch;
                if is_tunnel {
                    if !self.exit_tunnel_network_unit_with_effects(id, target_id, presentation_effects) {
                        continue;
                    }
                } else {
                    self.remove_owned_occupant_with_bonus_callback(target_id, id, presentation_effects);
                }
                if !self.spawn_identity_matches(id, birth, epoch) {
                    continue;
                }
                let Some(occupant) = self.objects.get(&id) else { continue };
                if !occupant.is_alive() { continue; }
                if !is_tunnel {
                    Self::set_owned_containment_in_parts(
                        &mut self.objects,
                        &mut self.partition_manager,
                        &mut self.ai_groups,
                        &mut self.pathfinding_system,
                        id,
                        None,
                        true,
                    );
                }
                self.objects.get_mut(&id).unwrap().set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                id
            };
            // C++ bustTheBunker (BunkerBusterBehavior.cpp:186-197): with an
            // OccupantDamageWeaponTemplate, harmAndForceExitAllContained deals
            // 100 of its damage/death type; without one, killAllContained
            // (Object::kill: DAMAGE_UNRESISTABLE, DEATH_NORMAL).
            let occupant_weapon = self.weapon_definitions.as_ref()
                .and_then(|catalog| catalog.get_by_name(BUNKER_BUSTER_OCCUPANT_WEAPON))
                .map(generals_sim::weapon::WeaponDefinition::combat_damage_types);
            let Some(occ) = self.objects.get(&occ_id) else {
                continue;
            };
            if !occ.is_alive() {
                continue;
            }
            let identity = self.live_draw_playback_identity(occ);
            let killed = if let Some((occupant_damage_type, occupant_death_type)) = occupant_weapon {
                let context = crate::game_logic::object::DamageHitContext::new(
                    attacker_id.and_then(|id| self.objects.get(&id)),
                    Some(BUNKER_BUSTER_OCCUPANT_WEAPON),
                    occupant_damage_type,
                );
                self.apply_owned_damage_with_killer_team_with_effects(
                    occ_id,
                    BUNKER_BUSTER_HARM_AMOUNT,
                    attacker_id,
                    occupant_damage_type,
                    occupant_death_type,
                    None,
                    &context,
                    Some(attacker_team),
                    presentation_effects,
                )?
                .is_some_and(|result| result.destroyed())
            } else {
                self.apply_owned_kill_with_effects(
                    occ_id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    presentation_effects,
                )?
                .is_some_and(|result| result.destroyed())
            };
            // Body/Die callbacks may reenter this owner. Never classify or
            // queue a same-number replacement using the old occupant hit.
            let current = self
                .objects
                .get(&occ_id)
                .filter(|object| self.live_draw_playback_identity(object) == identity);
            if killed
                || current.is_some_and(|occ| {
                    !occ.is_alive() || occ.health.current <= 0.0 || occ.status.destroyed
                })
            {
                kills = kills.saturating_add(1);
                if current.is_some() {
                    destroy_ids.push(occ_id);
                }
            }
        }

        for id in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(
                id,
                Some(attacker_team),
                presentation_effects,
            );
        }

        // C++ BunkerBusterBehavior::bustTheBunker FXList::doFXObj(DetonationFX, building).
        // Leftover authored FX_BunkerBusterExplosion — not weapon ProjectileDetonationFX.
        let _ = self.dispatch_fx_list_at_host_object_with_effects(
            crate::game_logic::host_bunker_buster::BUNKER_BUSTER_DETONATION_FX,
            target_id,
            None,
            presentation_effects,
        );
        let structure_dmg =
            bunker_buster_structure_damage(base_weapon_damage, is_bunker, had_occupants);
        let mut destroyed = false;
        if let Some(target) = self.objects.get_mut(&target_id) {
            let receiving_damage_target_id = target.id;
            destroyed = self.apply_residual_damage_owned_with_effects(
                receiving_damage_target_id,
                structure_dmg,
                attacker_id,
                crate::game_logic::armor::damage_type_from_legacy_name(
                    STEALTH_JET_MISSILE_DAMAGE_TYPE,
                ),
                crate::game_logic::armor::death_type_from_legacy_name(
                    STEALTH_JET_MISSILE_DEATH_TYPE,
                ),
                None,
                presentation_effects,
            )?;
            if destroyed {
                let _ = self.mark_object_for_destruction_with_effects(
                    target_id,
                    Some(attacker_team),
                    presentation_effects,
                );
            }
        }

        // C++ BunkerBusterBehavior::bustTheBunker createAndFireTempWeapon
        // leftover BunkerBusterShockwaveWeaponSmall (10 / r50) at the bunker.
        {
            use crate::game_logic::host_temporary_weapon_behavior::{
                FireWeaponWhenDeadEphemeralWeaponSpec, TemporaryWeaponSlot,
            };
            let spec = FireWeaponWhenDeadEphemeralWeaponSpec {
                module_source_index: 0,
                weapon_template_name: BUNKER_BUSTER_SHOCKWAVE_WEAPON.to_string(),
                weapon_slot: TemporaryWeaponSlot::Primary,
            };
            if self
                .create_and_fire_temp_weapon_with_effects(target_id, &spec, presentation_effects)?
                .is_none()
                && self.weapon_definitions.is_none()
            {
                self.apply_instant_hit_splash_at_with_effects(
                    target_pos,
                    BUNKER_BUSTER_SHOCKWAVE_DAMAGE,
                    0.0,
                    BUNKER_BUSTER_SHOCKWAVE_RADIUS,
                    0.0,
                    attacker_id.unwrap_or(target_id),
                    attacker_team,
                    target_id,
                    None,
                    presentation_effects,
                )?;
            }
        }

        self.bunker_buster.record_bunker_buster_blast(
            kills,
            structure_dmg,
            is_bunker && structure_dmg > base_weapon_damage + 0.01,
        );

        self.queue_audio_event(
            AudioEventRequest::new(BUNKER_BUSTER_AUDIO)
                .with_position(target_pos)
                .with_priority(160),
        );

        Ok((kills, structure_dmg, destroyed))
    }

    /// Apply KILL_GARRISONED residual: kill `floor(damage)` garrisoned occupants.

    /// Consume object-level DAMAGE_KILL_GARRISONED pending count into contain kills.
    pub(in super::super) fn flush_pending_kill_garrisoned(
        &mut self,
        target_id: ObjectId,
        attacker_id: Option<ObjectId>,
        attacker_team: Team,
    ) -> generals_sim::GameLogicResult<u32> {
        self.flush_pending_kill_garrisoned_with_effects(
            target_id,
            attacker_id,
            attacker_team,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn flush_pending_kill_garrisoned_with_effects(
        &mut self,
        target_id: ObjectId,
        attacker_id: Option<ObjectId>,
        attacker_team: Team,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let pending = self
            .objects
            .get_mut(&target_id)
            .map(|o| o.take_pending_kill_garrisoned())
            .unwrap_or(0);
        if pending == 0 {
            return Ok(0);
        }
        self.apply_kill_garrisoned_to_target_with_effects(
            target_id,
            attacker_team,
            pending as f32,
            attacker_id,
            presentation_effects,
        )
    }

    /// Fail-closed: no structure HP damage (C++ ActiveBody KillGarrisoned path).
    pub(in super::super) fn apply_kill_garrisoned_to_target(
        &mut self,
        target_id: ObjectId,
        attacker_team: Team,
        damage_amount: f32,
        attacker_id: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.apply_kill_garrisoned_to_target_with_effects(
            target_id,
            attacker_team,
            damage_amount,
            attacker_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn apply_kill_garrisoned_to_target_with_effects(
        &mut self,
        target_id: ObjectId,
        attacker_team: Team,
        damage_amount: f32,
        attacker_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        use crate::game_logic::host_bunker_buster::kill_garrisoned_count;

        let immune = self
            .objects
            .get(&target_id)
            .is_some_and(|t| !t.is_garrison_contain() || t.is_immune_to_clear_building_attacks());
        if immune {
            return Ok(0);
        }

        let occupants = self
            .objects
            .get(&target_id)
            .map(|t| t.contained_units())
            .unwrap_or_default();
        let alive: Vec<ObjectId> = occupants
            .into_iter()
            .filter(|id| self.objects.get(id).is_some_and(|o| o.is_alive()))
            .collect();
        let kill_n = kill_garrisoned_count(damage_amount, alive.len());
        if kill_n == 0 {
            return Ok(0);
        }
        let to_kill: Vec<ObjectId> = alive.into_iter().take(kill_n).collect();

        let mut kills = 0u32;
        let mut destroy_ids: Vec<(ObjectId, std::sync::Weak<()>)> = Vec::new();
        for occ_id in to_kill {
            let Some(occ) = self.objects.get_mut(&occ_id) else {
                continue;
            };
            if !occ.is_alive() {
                continue;
            }
            let occ_birth = std::sync::Arc::downgrade(&occ.visual_draw_identity_token);
            // C++ ActiveBody.cpp:445-448 invokes scoreTheKill before victim->kill().
            // Object.cpp:1930-1940 carries an invalid source, UNRESISTABLE/NORMAL,
            // max-health amount, and the unconditional kill bit.
            if let Some(aid) = attacker_id {
                self.score_the_kill_experience_with_effects_and_interpreter(
                    aid,
                    occ_id,
                    None,
                    presentation_effects,
                )?;
            }
            self.apply_owned_kill_with_effects(
                occ_id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                presentation_effects,
            )?;
            if !self.objects.get(&occ_id).is_some_and(|occ| {
                occ_birth.ptr_eq(&std::sync::Arc::downgrade(&occ.visual_draw_identity_token))
            }) {
                continue;
            }
            let (dead, owner_pid) = {
                let occ = self
                    .objects
                    .get(&occ_id)
                    .expect("bounded residual victim remains installed");
                (
                    !occ.is_alive() || occ.health.current <= 0.0 || occ.status.destroyed,
                    occ.owner_player_id,
                )
            };
            if !dead {
                continue;
            }
            if let Some(pid) = owner_pid {
                if let Some(player) = self.players.get_mut(&pid) {
                    player.academy_stats.record_cleared_garrisoned_building();
                }
            }
            self.remove_owned_occupant_with_bonus_callback(target_id, occ_id, presentation_effects);
            let containment_actor_id = occ_id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let occ = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            occ.set_ai_state(
                AIState::Idle,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            {}
            kills = kills.saturating_add(1);
            destroy_ids.push((occ_id, occ_birth));
        }
        for (id, victim_birth) in destroy_ids {
            if !self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                continue;
            }
            if let Some(player_id) = self.tunnel_network.player_holding_unit(id) {
                let _ = self.tunnel_network.record_exit(player_id, id, target_id);
            }
            let _ = self.mark_object_for_destruction_with_effects(
                id,
                Some(attacker_team),
                presentation_effects,
            );
        }

        self.bunker_buster.record_kill_garrisoned(kills);
        Ok(kills)
    }
}

#[cfg(test)]
#[path = "drone_weapon_owner_tests.rs"]
mod drone_weapon_owner_tests;
