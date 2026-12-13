use super::*;

impl Object {
    /// C++ residual: STEALTHED && !DETECTED && !DISGUISED.
    /// Stealthed-and-undetected units are not legal auto/manual attack targets.
    /// Disguised units are visible as their disguise team (not pure-stealth hide).
    pub fn is_effectively_stealthed(&self) -> bool {
        self.status.stealthed && !self.status.detected && !self.status.disguised
    }

    /// C++ `Object::getStealth() != NULL` for GPS GrantStealth: the
    /// authored StealthUpdate or the inherited DefaultThingTemplate module.
    pub fn has_gps_stealth_module(&self) -> bool {
        self.stealth_update_data().is_some()
    }

    /// C++ OBJECT_STATUS_DISGUISED residual.
    pub fn is_disguised(&self) -> bool {
        self.status.disguised
    }

    /// C++ `StealthUpdate::isDisguised` (`m_disguiseAsTemplate != NULL`).
    pub fn has_disguise_template(&self) -> bool {
        self.disguise_as_template
            .as_deref()
            .is_some_and(|name| !name.is_empty())
            || self
                .disguise_pending_template
                .as_deref()
                .is_some_and(|name| !name.is_empty())
    }

    /// C++ `StealthUpdate::loadPostProcess` + `changeVisualDisguise` restore.
    /// Persist writes identity/transition; this rebuilds the apparent look
    /// after load without replaying halfpoint FX.
    pub fn restore_disguise_from_save(
        &mut self,
        as_template: Option<String>,
        as_team: Option<Team>,
        as_player_id: Option<u32>,
        pending_template: Option<String>,
        pending_team: Option<Team>,
        pending_player_id: Option<u32>,
        disguised: bool,
        transition_frames: u32,
        transitioning_to: bool,
        halfpoint: bool,
    ) {
        self.disguise_as_template = as_template.filter(|name| !name.is_empty());
        self.disguise_as_team = as_team;
        self.disguise_as_player_id = as_player_id;
        self.disguise_pending_template = pending_template.filter(|name| !name.is_empty());
        self.disguise_pending_team = pending_team;
        self.disguise_pending_player_id = pending_player_id;
        self.set_status_disguised(disguised);
        self.status.disguise_transition_frames = transition_frames;
        self.set_status_disguise_transitioning_to(transitioning_to);
        self.set_status_disguise_halfpoint_reached(halfpoint);
        if transition_frames == 0 {
            self.status.disguise_transition_opacity = 1.0;
        }
    }

    /// Apply Bomb Truck disguise residual (StealthUpdate::disguiseAsObject).
    ///
    /// C++ residual: start DisguiseTransitionTime frames; at halfpoint
    /// `changeVisualDisguise` sets DISGUISED + model. Host residual: arm
    /// pending template/team, tick opacity, commit at halfpoint.
    pub fn apply_disguise(
        &mut self,
        template_name: &str,
        as_team: Team,
        as_player_id: Option<u32>,
    ) {
        // C++ disguiseAsObject requires a real controlling player. A missing
        // recipient follows the original reveal/no-op branch, never a neutral guess.
        let Some(as_player_id) = as_player_id else {
            self.clear_disguise();
            return;
        };
        if self.status.destroyed {
            return;
        }
        self.stealth_update.enabled = true;
        self.stealth_update_awake = true;
        self.disguise_pending_template = Some(template_name.to_string());

        self.disguise_pending_team = Some(as_team);
        self.disguise_pending_player_id = Some(as_player_id);
        // Not fully disguised until halfpoint residual.
        self.set_status_disguised(false);
        self.set_status_stealthed(true);
        // C++ disguiseAsObject does NOT clear DETECTED or m_detectionExpiresFrame:
        // re-disguising must not erase an active detection lock (exploit).
        self.status.disguise_transition_frames = self.stealth_update_data()
            .map_or(0, |data| data.disguise_transition_frames);
        self.set_status_disguise_transitioning_to(true);
        self.set_status_disguise_halfpoint_reached(false);
        self.status.disguise_transition_opacity = 1.0;
        // Keep previous appearance until halfpoint if any.
    }

    /// Clear disguise residual (reveal transition).
    ///
    /// C++ residual: DisguiseRevealTransitionTime frames; halfpoint restores
    /// true visual; end clears STEALTHED.
    pub fn clear_disguise(&mut self) {
        if !self.status.disguised
            && self.disguise_as_template.is_none()
            && self.disguise_pending_template.is_none()
            && self.status.disguise_transition_frames == 0
        {
            return;
        }
        // Begin reveal transition residual (losing disguise look).
        self.status.disguise_transition_frames = self.stealth_update_data()
            .map_or(0, |data| data.disguise_reveal_transition_frames);
        self.set_status_disguise_transitioning_to(false);
        self.set_status_disguise_halfpoint_reached(false);
        self.status.disguise_transition_opacity = 1.0;
        // Keep disguise_as_* until halfpoint swap back.
    }

    /// Force-clear disguise residual immediately (no transition).
    pub fn clear_disguise_instant(&mut self) {
        self.set_status_disguised(false);
        self.disguise_as_template = None;
        self.disguise_as_team = None;
        self.disguise_as_player_id = None;
        self.disguise_pending_template = None;

        self.disguise_pending_team = None;
        self.disguise_pending_player_id = None;
        self.set_status_stealthed(false);
        self.set_status_detected(false);
        self.stealth_update.detection_expires_frame = 0;
        self.stealth_update.enabled = false;
        self.stealth_update_awake = false;
        self.status.disguise_transition_frames = 0;
        self.set_status_disguise_transitioning_to(false);
        self.set_status_disguise_halfpoint_reached(false);
        self.status.disguise_transition_opacity = 1.0;
    }

    /// C++ StealthUpdate disguise transition residual tick.
    ///
    /// Returns true when halfpoint model-swap residual fired this frame.
    #[inline]
    pub fn tick_disguise_transition(&mut self) -> bool {
        if self.status.disguise_transition_frames == 0 {
            return false;
        }
        self.status.disguise_transition_frames =
            self.status.disguise_transition_frames.saturating_sub(1);
        let total = self.stealth_update_data().map_or(0, |data| {
            if self.status.disguise_transitioning_to {
                data.disguise_transition_frames
            } else {
                data.disguise_reveal_transition_frames
            }
        }).max(1);
        let remaining = self.status.disguise_transition_frames;
        // factor 0 → 1 over transition (C++).
        let factor = 1.0 - (remaining as f32 / total as f32);
        // Opacity: full → none at midpoint → full (fabs(1 - factor*2)).
        let opacity = (1.0 - factor * 2.0).abs();
        self.status.disguise_transition_opacity = opacity;

        let mut halfpoint = false;
        if factor >= 0.5 && !self.status.disguise_halfpoint_reached {
            self.set_status_disguise_halfpoint_reached(true);
            halfpoint = true;
            if self.status.disguise_transitioning_to {
                // changeVisualDisguise residual: commit pending appearance.
                if let Some(tpl) = self.disguise_pending_template.take() {
                    self.disguise_as_template = Some(tpl);
                }
                if let Some(team) = self.disguise_pending_team.take() {
                    self.disguise_as_team = Some(team);
                }
                self.disguise_as_player_id = self.disguise_pending_player_id.take();
                self.set_status_disguised(true);

                self.set_status_stealthed(true);
                self.set_status_detected(false);
            } else {
                // Reveal halfpoint: restore true look residual.
                self.set_status_disguised(false);
                self.disguise_as_template = None;
                self.disguise_as_team = None;
                self.disguise_as_player_id = None;
                self.disguise_pending_template = None;

                self.disguise_pending_team = None;
                self.disguise_pending_player_id = None;
            }
        }

        if remaining == 0 && !self.status.disguise_transitioning_to {
            self.stealth_update.enabled = false;
            self.stealth_update_awake = false;
            // Finished removing disguise — clear stealth residual.
            self.set_status_stealthed(false);
            self.set_status_detected(false);
            self.stealth_update.detection_expires_frame = 0;
            self.status.disguise_transition_opacity = 1.0;
        }

        halfpoint
    }

    /// Whether disguise transition residual is active.
    pub fn is_disguise_transitioning(&self) -> bool {
        self.status.disguise_transition_frames > 0
    }

    /// C++ SpyVisionUpdate::setDisabledUntilFrame residual.
    pub fn apply_spy_vision_disabled_until(&mut self, until_frame: u32) {
        if until_frame > self.status.spy_vision_disabled_until_frame {
            self.status.spy_vision_disabled_until_frame = until_frame;
        }
    }

    /// Whether SpyVision residual is currently disabled by sabotage residual.
    pub fn is_spy_vision_disabled(&self, current_frame: u32) -> bool {
        self.status.spy_vision_disabled_until_frame > current_frame
    }

    /// Expire SpyVision sabotage disable residual when frame passes.
    #[inline]
    pub fn tick_spy_vision_disabled(&mut self, current_frame: u32) {
        if self.status.spy_vision_disabled_until_frame > 0
            && current_frame >= self.status.spy_vision_disabled_until_frame
        {
            self.status.spy_vision_disabled_until_frame = 0;
        }
    }

    /// Apparent team residual for a viewer (see host_bomb_truck_disguise).
    pub fn apparent_team_to(&self, viewer_team: Team) -> Team {
        crate::game_logic::host_bomb_truck_disguise::apparent_team_for_viewer(
            self.team,
            self.disguise_as_team,
            self.status.disguised,
            viewer_team,
        )
    }

    /// Effective detection radius for this unit when `is_detector`.
    /// C++: DetectionRange if > 0 else vision range.
    pub fn effective_detection_range(&self) -> f32 {
        generals_sim::stealth_detector::effective_detection_range(
            self.detector.range,
            self.get_template().sight_range,
        )
    }


    /// C++ StealthUpdate innate mine cloak + `setEffectiveOpacity(0,0)` residual.
    /// Land mines / demo traps / charges start stealthed and stay fully invisible.
    /// C++ MinefieldBehavior.cpp:105-106 ctor: `OBJECT_STATUS_NO_ATTACK_FROM_AI`
    /// so mood/auto-acquire will not target mines after a detector reveals them.
    /// Players can still click-attack (`from_player` skips the mood bit check).
    pub fn apply_mine_innate_stealth(&mut self) {
        use crate::game_logic::host_radar_stealth_vision_residual::MINE_STEALTH_OPACITY_RESIDUAL;
        self.innate_stealth = true;
        self.set_status_stealthed(true);
        self.set_status_detected(false);
        self.stealth_update.detection_expires_frame = 0;
        self.stealth_update.allowed_frame = 0;
        self.camo_friendly_opacity = MINE_STEALTH_OPACITY_RESIDUAL;
        // Mines aren't auto-acquirable (MinefieldBehavior ctor).
        self.apply_mine_no_attack_from_ai();
    }

    /// C++ MinefieldBehavior.cpp:105-106 ctor `OBJECT_STATUS_NO_ATTACK_FROM_AI`.
    /// Safe on already-stealthed / already-detected mines (does not clear DETECTED).
    pub fn apply_mine_no_attack_from_ai(&mut self) {
        if !self.has_object_status_bit("NO_ATTACK_FROM_AI") {
            let _ = self.apply_status_bits_upgrade_masks(&["NO_ATTACK_FROM_AI"], &[]);
        }
    }

    /// Clear DETECTED status (stealth may remain active).
    pub fn clear_detected(&mut self) {
        self.set_status_detected(false);
        self.stealth_update.detection_expires_frame = 0;
    }

    /// Break stealth entirely (script / disguise reveal path).
    /// Also clears disguise residual (attack reveal path for bomb truck).
    pub fn break_stealth(&mut self) {
        if self.status.disguised {
            self.clear_disguise();
            return;
        }
        self.set_status_stealthed(false);
        self.set_status_detected(false);
        self.stealth_update.detection_expires_frame = 0;
    }

    /// C++ StealthUpdate.cpp:178-201 `receiveGrant(true)`:
    /// `OBJECT_STATUS_CAN_STEALTH | OBJECT_STATUS_STEALTHED`,
    /// `m_stealthAllowedFrame = now`. CAN_STEALTH survives later fire destalth.
    pub fn apply_grant_stealth(&mut self, now: u32) {
        if self.status.destroyed || self.stealth_can_disguise() {
            return;
        }
        self.stealth_update.grant(now, 0);
        self.stealth_update_awake = true;
        self.innate_stealth = true;
        self.set_status_stealthed(true);
    }

    /// C++ StealthUpdate.cpp:203-214 `receiveGrant(false)`.
    /// Clears CAN_STEALTH/STEALTHED, `m_stealthAllowedFrame = FOREVER`,
    /// `m_framesGranted = 0`, `setEffectiveOpacity(1.0)`.
    pub fn revoke_grant_stealth(&mut self) {
        if self.stealth_can_disguise() {
            return;
        }
        self.stealth_update.revoke_grant();
        self.innate_stealth = false;
        self.set_status_stealthed(false);
        self.camo_friendly_opacity = 1.0;
    }

    /// C++ `StealthUpdate::update` drawable opacity (StealthUpdate.cpp:630-671):
    /// mines go fully transparent; outside a disguise transition every
    /// awake module pulses `0.5 + sin(m_pulsePhase) * 0.5` and advances the phase.
    pub(crate) fn apply_stealth_update_pulse(&mut self, data: &StealthUpdateData) {
        if self.is_kind_of(KindOf::Mine) {
            self.camo_friendly_opacity = 0.0;
            return;
        }
        if self.status.disguise_transition_frames > 0 {
            return;
        }
        let floor = if self.status.stealthed {
            data.friendly_opacity_min
        } else {
            1.0
        };
        let (op, _) = stealth_update_pulse_opacity(self.stealth_update.pulse_phase, floor);
        self.stealth_update.pulse_phase += self.stealth_update.pulse_phase_rate;
        self.camo_friendly_opacity = op;
    }

    /// C++ `OBJECT_STATUS_IS_FIRING_WEAPON` (AIAttackFireWeaponState, after approach).
    pub fn stealth_is_firing_weapon(&self) -> bool {
        self.status.is_firing_weapon
    }

    /// C++ TAKING_DAMAGE: `lastDamageTimestamp >= now - 1` and the retained
    /// `lastDamageInfo` type is not `DAMAGE_HEALING` (StealthUpdate.cpp:299-309).
    pub fn stealth_taking_non_healing_damage(&self, now: u32) -> bool {
        let Some(ts) = self.last_damage_timestamp else {
            return false;
        };
        // C++ evaluates unsigned `m_lastDamageTimestamp >= now - 1`; frame zero
        // wraps to FOREVER, so a frame-zero timestamp is not yet a reveal.
        if ts == u32::MAX || ts < now.wrapping_sub(1) {
            return false;
        }
        self.last_damage_info_type != Some(crate::game_logic::combat::DamageType::Healing)
    }

    /// C++ `StealthDetectorUpdate.cpp:284-290` — every detector scan (not only first-spot).
    pub fn apply_detected_heat_vision_second_pass(&mut self) {
        // C++ StealthDetectorUpdate.cpp:284-290 excludes exactly KINDOF_MINE.
        // An excluded scan leaves an existing material residual untouched.
        if !self.is_kind_of(KindOf::Mine) {
            self.queue_second_material_pass(1.0);
        }
    }

    /// Leftover StealthUpdate / StealthDetectorUpdate `get_disabled_types_to_process = HELD`.
    /// C++ GameLogic.cpp:3677: tick if `!dis.any() || dis ∩ DISABLED_HELD`.
    pub fn stealth_or_detector_update_processes(&self) -> bool {
        let any_disabled = self.has_disabled_type();
        generals_sim::stealth_detector::stealth_update_allowed(
            any_disabled,
            self.status.disabled_held,
        )
    }


    /// C++ `FROM_CENTER_2D` horizontal XZ distance (StealthDetectorUpdate.cpp:179).
    pub fn stealth_detector_distance_2d(a: Vec3, b: Vec3) -> f32 {
        let dx = a.x - b.x;
        let dz = a.z - b.z;
        (dx * dx + dz * dz).sqrt()
    }



    /// C++ Object::setVisionSpied (Object.cpp:5220-5250) per-player refcount.
    /// When on, spying player treats this unit as a temporary looker / revealed target.
    pub fn set_vision_spied_by_player(&mut self, player_id: u32, on: bool) {
        self.set_vision_spied_with_partition_context(player_id, on, None);
    }
    pub(crate) fn set_vision_spied_by_player_with_partition_owner(
        &mut self,
        player_id: u32,
        on: bool,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.set_vision_spied_with_partition_context(player_id, on, Some(partition));
    }
    fn set_vision_spied_with_partition_context(
        &mut self,
        player_id: u32,
        on: bool,
        partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) {
        self.require_partition_owner(partition.as_deref());
        if self.vision_spies.update(player_id as usize, on) {
            if let Some(partition) = partition {
                self.handle_partition_cell_maintenance_with_partition_owner(partition);
            }
        }
    }

    /// True if the player can use this object's vision.
    pub fn is_vision_spied_by_player(&self, player_id: u32) -> bool {
        self.vision_spies.contains(player_id as usize)
    }

    /// C++ `Object::getShroudClearingRange` (Object.cpp:5128-5140).
    /// Foundations only see their footprint until construction completes.
    pub fn get_shroud_clearing_range(&self) -> f32 {
        if self.status.under_construction {
            return (*self.geometry_info()).bounding_circle_radius();
        }
        self.shroud_clearing_range
    }

    /// Whether an enemy of `attacker_team` may target this object.
    /// C++ WeaponSet::getCanAttackObject stealth gate residual + disguise
    /// relationship residual (disguised units appear as disguise team).
    pub fn is_targetable_by_enemy_of(&self, attacker_team: Team) -> bool {
        // C++ WeaponSet applies these two unconditional victim overrides
        // before visibility, relationship, or target acquisition.  Keeping
        // them in this shared query closes the AI/retaliation/area-attack
        // paths that do not enter an explicit player command first.
        if !self.is_alive()
            || !self.is_attackable()
            || self.is_kind_of(KindOf::Unattackable)
            || self.status.masked
            || crate::game_logic::host_angry_mob::is_angry_mob_nexus_template(&self.template_name)
        {
            return false;
        }
        // Disguise residual: auto-target uses apparent team (allies of disguise skip).
        if self.status.disguised {
            return crate::game_logic::host_bomb_truck_disguise::is_auto_targetable_as_enemy(
                self.team,
                self.disguise_as_team,
                true,
                attacker_team,
            ) && !self.is_effectively_stealthed();
        }
        if self.team == attacker_team {
            return false;
        }
        // Stealthed and not detected: not a valid target.
        !self.is_effectively_stealthed()
    }

    /// Whether `weapon` can legally hit `target` (air/ground + range + stealth).
    pub fn can_target_with(&self, target: &Object, weapon: &Weapon) -> bool {
        self.can_target_with_slot(target, weapon, None)
    }

    /// Slot-aware can_target (LeechRange uses per-slot active residual).
    pub fn can_target_with_slot(&self, target: &Object, weapon: &Weapon, slot: Option<u8>) -> bool {
        self.can_target_with_slot_and_solo_set(target, weapon, slot, None)
    }

    pub(crate) fn can_target_with_slot_and_solo_set(
        &self,
        target: &Object,
        weapon: &Weapon,
        slot: Option<u8>,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        // This helper is used by live acquisition and combat state paths, not
        // merely a range query.  Keep C++ WeaponSet's unconditional target
        // overrides here as well as at the command boundary so a masked or
        // UNATTACKABLE / Angry Mob nexus object cannot slip through.
        if target.is_kind_of(KindOf::Unattackable)
            || target.status.masked
            || crate::game_logic::host_angry_mob::is_angry_mob_nexus_template(&target.template_name)
        {
            return false;
        }
        // ActiveBody::estimateDamage rejects sniper damage against a structure
        // under construction, irrespective of either template's name.
        if target.is_kind_of(KindOf::Structure) && target.status.under_construction {
            let sniper = slot.is_some_and(|slot| {
                self.selected_native_weapon_rule(slot)
                    .map(|rule| rule.damage_type == generals_sim::damage::DamageType::Sniper)
                    .unwrap_or_else(|| {
                        self.weapon_name_for_slot(slot).is_some_and(
                            crate::game_logic::weapon_bootstrap::host_weapon_is_sniper_damage,
                        )
                    })
            });
            if sniper {
                return false;
            }
        }
        // C++ WeaponSet: stealthed + undetected cannot be attacked
        // (including force-fire against pure stealth; disguise exception not residual).
        // OBJECT_STATUS_IGNORING_STEALTH residual bypasses this gate.
        // DISARM exception: C++ DozerAIUpdate::clearMines scans the partition
        // manager for enemy mines without a stealth check (mines carry
        // OBJECT_STATUS_NO_ATTACK_FROM_AI, not attack-stealth), so an armed
        // but hidden mine stays a legal DAMAGE_DISARM victim.
        let disarm = slot.is_some_and(|slot| self.slot_uses_disarm(slot));
        let target_disarmable_mine = disarm && target.is_disarmable_mine();
        if disarm && !target_disarmable_mine {
            return false;
        }
        if target.is_effectively_stealthed()
            && target.team != self.team
            && !self.status.ignoring_stealth
            && !target_disarmable_mine
        {
            return false;
        }

        let target_anti_mask = target.weapon_target_anti_mask();
        if !self.weapon_allows_target_anti_mask(weapon, slot, target_anti_mask) {
            return false;
        }

        // C++ ATTACK_RANGE_IS_2D: FROM_BOUNDINGSPHERE_2D for air and ground.
        let distance = self.distance_to_object(target);
        let min_r = generals_sim::weapon::minimum_attack_range(weapon.min_range);
        // C++ Weapon::hasLeechRange residual: once activated, max range waived
        // for the remainder of the attack cycle.
        let leech = match slot {
            Some(1) => self.leech_range_active_secondary,
            Some(0) => self.leech_range_active_primary,
            Some(2) => self.leech_range_active_tertiary,
            Some(_) => false,
            None => {
                self.leech_range_active_primary
                    || self.leech_range_active_secondary
                    || self.leech_range_active_tertiary
            }
        };
        // SearchAndDestroy residual: BATTLEPLAN_SEARCHANDDESTROY RANGE 120%.
        let range_multiplier = solo_set.map_or_else(
            || self.weapon_bonus_fields().1,
            |set| self.weapon_bonus_fields_with_solo_set(set).1,
        );
        let max_range = generals_sim::weapon::attack_range_with_multiplier(
            weapon.range,
            range_multiplier,
        );
        generals_sim::weapon::within_attack_range_exact(distance, min_r, max_range, leech)
    }

    pub(crate) fn slot_uses_disarm(&self, slot: u8) -> bool {
        self.selected_native_weapon_rule(slot).map_or_else(
            || {
                self.weapon_name_for_slot(slot).is_some_and(
                    crate::game_logic::weapon_bootstrap::host_weapon_is_disarm_damage,
                )
            },
            |rule| rule.damage_type == generals_sim::damage::DamageType::Disarm,
        )
    }

    /// True if any slot can currently hit the target.
    pub fn can_target(&self, target: &Object) -> bool {
        // DISARM exception (see can_target_with_slot): a hidden enemy mine
        // stays a legal DAMAGE_DISARM victim for mine-clearing weapons.
        let any_slot_disarm = [0u8, 1, 2].into_iter().any(|slot| self.slot_uses_disarm(slot));
        if target.is_effectively_stealthed()
            && target.team != self.team
            && !(any_slot_disarm && target.is_disarmable_mine())
        {
            return false;
        }
        if let Some(weapon) = self.weapon_slot(0) {
            if self.can_target_with_slot(target, weapon, Some(0)) {
                return true;
            }
        }
        if let Some(weapon) = &self.secondary_weapon {
            if self.can_target_with_slot(target, weapon, Some(1)) {
                return true;
            }
        }
        if let Some(weapon) = &self.tertiary_weapon {
            if self.can_target_with_slot(target, weapon, Some(2)) {
                return true;
            }
        }
        false
    }

    /// C++ `Drawable::fadeIn` (Drawable.cpp:1059-1065).
    pub fn start_drawable_fade_in(&mut self, frames: u32, now: u32) {
        self.drawable_fade_mode = DRAWABLE_FADE_IN;
        self.drawable_fade_start_frame = now;
        self.drawable_fade_frames = frames.max(1);
    }

    /// C++ `Drawable::fadeOut` (Drawable.cpp:1048-1054).
    pub fn start_drawable_fade_out(&mut self, frames: u32, now: u32) {
        self.drawable_fade_mode = DRAWABLE_FADE_OUT;
        self.drawable_fade_start_frame = now;
        self.drawable_fade_frames = frames.max(1);
    }

    /// C++ `updateDrawable` fade ramp sampled at `now`.
    pub fn drawable_fade_opacity(&self, now: u32) -> f32 {
        drawable_explicit_fade_opacity(
            self.drawable_fade_mode,
            self.drawable_fade_start_frame,
            self.drawable_fade_frames,
            now,
        )
    }

    /// Drawable::drawHealing uses the last actual heal, independent of
    /// how long a healer has reserved this object.
    pub(crate) fn should_show_healing_icon(&self, now: u32) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;
        const DISPLAY_FRAMES: u32 = 3 * 30;
        !self.status.sold
            && self.health.current != self.health.maximum
            && now > DISPLAY_FRAMES
            && self.last_healing_timestamp.is_some_and(|last| now.wrapping_sub(last) <= DISPLAY_FRAMES)
            && !self.get_template().receiving_client_template.as_ref().is_some_and(|template| {
                template.authored_kind_of_bits() & KindOfMask::NO_HEAL_ICON.bits() != 0
            })
    }

    /// C++ `Drawable::xfer` overlay keepTillFrame still active at `now`.
    pub fn overlay_icon_active(&self, names: &[&str], now: u32) -> bool {
        self.drawable_overlay_icons.iter().any(|icon| {
            icon.keep_till_frame > now
                && names
                    .iter()
                    .any(|name| icon.name.eq_ignore_ascii_case(name))
        })
    }
}

/// C++ `ThingTemplate::getSoundStealthOn` residual default.
pub const SOUND_STEALTH_ON: &str = "StealthOn";
/// C++ `ThingTemplate::getSoundStealthOff` residual default.
pub const SOUND_STEALTH_OFF: &str = "StealthOff";

/// C++ `Drawable` fade mode residual: none.
pub const DRAWABLE_FADE_NONE: u8 = 0;
/// C++ `FADING_IN`.
pub const DRAWABLE_FADE_IN: u8 = 1;
/// C++ `FADING_OUT`.
pub const DRAWABLE_FADE_OUT: u8 = 2;

/// C++ `updateDrawable` fade: `numer/timeToFade`, complete when elapsed > time.
pub fn drawable_explicit_fade_opacity(mode: u8, start_frame: u32, frames: u32, now: u32) -> f32 {
    if mode != DRAWABLE_FADE_IN && mode != DRAWABLE_FADE_OUT {
        return 1.0;
    }
    let frames = frames.max(1);
    let elapsed = now.saturating_sub(start_frame);
    if elapsed > frames {
        return if mode == DRAWABLE_FADE_IN { 1.0 } else { 0.0 };
    }
    let t = (elapsed as f32 / frames as f32).clamp(0.0, 1.0);
    if mode == DRAWABLE_FADE_IN { t } else { 1.0 - t }
}

/// C++ `StealthUpdate` pulse rate (`m_pulsePhaseRate = 0.2`).
pub use generals_sim::object::stealth_update::STEALTH_UPDATE_PULSE_PHASE_RATE;

/// C++ `StealthUpdate.cpp:668-670` + `Drawable::setEffectiveOpacity`.
///
/// Pulse factor is `0.5 + sin(phase)*0.5`. Effective stealth is
/// `floor + (1-floor)*pulse` so friendly cloak shimmers between min and 1.0.
/// Returns `(effective_opacity, next_phase)`.
pub fn stealth_update_pulse_opacity(phase: f32, floor: f32) -> (f32, f32) {
    let pulse = (0.5 + phase.sin() * 0.5).clamp(0.0, 1.0);
    let floor = floor.clamp(0.0, 1.0);
    let opacity = (floor + (1.0 - floor) * pulse).clamp(0.0, 1.0);
    (opacity, phase + STEALTH_UPDATE_PULSE_PHASE_RATE)
}

/// Presentation-owned pulse when the host has not yet written `camo_friendly_opacity`.
///
/// Prefer [`stealth_update_pulse_opacity`] / host `camo_friendly_opacity` for leftover
/// StealthUpdate parity (`m_pulsePhase` stored on the object).
pub fn friendly_stealth_pulse_opacity(min: f32, object_id: u32, logic_frame: u32) -> f32 {
    let phase = (object_id as f32) * 0.37 + (logic_frame as f32) * 0.2;
    stealth_update_pulse_opacity(phase, min).0
}

/// C++ `VERY_TRANSPARENT_MATERIAL_PASS_OPACITY` (`Drawable.cpp:67`).
pub const VERY_TRANSPARENT_MATERIAL_PASS_OPACITY: f32 = 0.001;
/// C++ `MATERIAL_PASS_OPACITY_FADE_SCALAR` (`Drawable.cpp:68`).
pub const MATERIAL_PASS_OPACITY_FADE_SCALAR: f32 = 0.8;

/// C++ `Drawable::setStealthLook` second-material *arm* value for the local viewer.
///
/// Detected stealth (enemy or friendly) is 1.0 except mines. Destalth HintDetectable
/// (`IS_FIRING_WEAPON` / `IS_USING_ABILITY`) is 1.0 for the local owner.
/// Per-frame drawn opacity belongs to the receiving Drawable after `Drawable::draw`
/// multiplies by `MATERIAL_PASS_OPACITY_FADE_SCALAR` (0.8).
pub fn stealth_second_material_pass_opacity(
    stealthed: bool,
    detected: bool,
    can_disguise: bool,
    is_mine: bool,
    is_dead: bool,
    hint_detectable: bool,
) -> f32 {
    if is_dead || is_mine || can_disguise {
        return 0.0;
    }
    if stealthed && detected {
        return 1.0;
    }
    if !stealthed && hint_detectable {
        return 1.0;
    }
    0.0
}

/// C++ `Drawable::updateDrawable` tint-status colors (signed additive).
pub fn drawable_status_tint_rgb(
    disabled_dark: bool,
    subdual: bool,
    frenzy: bool,
    infantry: bool,
) -> [f32; 3] {
    if disabled_dark {
        [-0.5, -0.5, -0.5]
    } else if subdual {
        [-0.2, -0.2, 0.8]
    } else if frenzy {
        if infantry {
            [0.0, -0.7, -0.7]
        } else {
            [0.2, -0.2, -0.2]
        }
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// C++ `DARK_GRAY_DISABLED_COLOR`.
pub const TINT_DISABLED_COLOR: [f32; 3] = [-0.5, -0.5, -0.5];
/// C++ `SUBDUAL_DAMAGE_COLOR`.
pub const TINT_SUBDUAL_COLOR: [f32; 3] = [-0.2, -0.2, 0.8];
/// C++ `FRENZY_COLOR`.
pub const TINT_FRENZY_COLOR: [f32; 3] = [0.2, -0.2, -0.2];
/// C++ `FRENZY_COLOR_INFANTRY`.
pub const TINT_FRENZY_COLOR_INFANTRY: [f32; 3] = [0.0, -0.7, -0.7];
/// C++ disabled/frenzy TintEnvelope attack+decay frames (1s @ 30 FPS).
pub const TINT_DISABLED_ATTACK_FRAMES: u32 = 30;
/// C++ subdual TintEnvelope attack+decay frames (5s @ 30 FPS).
pub const TINT_SUBDUAL_ATTACK_FRAMES: u32 = 150;

const TINT_KIND_NONE: u8 = 0;
const TINT_KIND_DISABLED: u8 = 1;
const TINT_KIND_SUBDUAL: u8 = 2;
const TINT_KIND_FRENZY: u8 = 3;
const TINT_ENV_REST: u8 = 0;
const TINT_ENV_ATTACK: u8 = 1;
const TINT_ENV_SUSTAIN: u8 = 2;
const TINT_ENV_DECAY: u8 = 3;
const TINT_FADE_EPS: f32 = 1.0e-5;

/// C++ `Object::setDisabledUntil` tint exceptions: HELD / SCRIPT_DISABLED / UNMANNED
/// do not set `TINT_STATUS_DISABLED`. Every other disable type does.
pub fn drawable_disabled_dark_tint(
    emp: bool,
    hacked: bool,
    paralyzed: bool,
    underpowered: bool,
    freefall: bool,
    subdued: bool,
    default: bool,
    script_underpowered: bool,
) -> bool {
    emp || hacked
        || paralyzed
        || underpowered
        || freefall
        || subdued
        || default
        || script_underpowered
}

fn tint_kind(disabled_dark: bool, subdual: bool, frenzy: bool) -> u8 {
    if disabled_dark {
        TINT_KIND_DISABLED
    } else if subdual {
        TINT_KIND_SUBDUAL
    } else if frenzy {
        TINT_KIND_FRENZY
    } else {
        TINT_KIND_NONE
    }
}

fn tint_peak(kind: u8, infantry: bool) -> [f32; 3] {
    match kind {
        TINT_KIND_DISABLED => TINT_DISABLED_COLOR,
        TINT_KIND_SUBDUAL => TINT_SUBDUAL_COLOR,
        TINT_KIND_FRENZY if infantry => TINT_FRENZY_COLOR_INFANTRY,
        TINT_KIND_FRENZY => TINT_FRENZY_COLOR,
        _ => [0.0, 0.0, 0.0],
    }
}

fn tint_attack_frames(kind: u8) -> u32 {
    if kind == TINT_KIND_SUBDUAL {
        TINT_SUBDUAL_ATTACK_FRAMES
    } else {
        TINT_DISABLED_ATTACK_FRAMES
    }
}

fn vec_len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn vec_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn vec_scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[derive(Debug, Clone, Copy)]
struct HostTintEnvelope {
    current: [f32; 3],
    peak: [f32; 3],
    attack_rate: [f32; 3],
    decay_rate: [f32; 3],
    state: u8,
    last_kind: u8,
    last_frame: u32,
    seen: bool,
}

impl Default for HostTintEnvelope {
    fn default() -> Self {
        Self {
            current: [0.0; 3],
            peak: [0.0; 3],
            attack_rate: [0.0; 3],
            decay_rate: [0.0; 3],
            state: TINT_ENV_REST,
            last_kind: TINT_KIND_NONE,
            last_frame: 0,
            seen: false,
        }
    }
}

impl HostTintEnvelope {
    fn play(&mut self, peak: [f32; 3], attack_frames: u32, decay_frames: u32) {
        self.peak = peak;
        let attack = 1.0 / attack_frames.max(1) as f32;
        self.attack_rate = vec_scale(vec_sub(peak, self.current), attack);
        self.decay_rate = vec_scale(peak, -1.0 / decay_frames.max(1) as f32);
        self.state = TINT_ENV_ATTACK;
        if vec_len(vec_sub(self.current, peak)) <= TINT_FADE_EPS {
            self.state = TINT_ENV_SUSTAIN;
        }
    }

    fn release(&mut self) {
        self.state = TINT_ENV_DECAY;
    }

    fn update(&mut self) {
        match self.state {
            TINT_ENV_REST => {
                self.current = [0.0; 3];
            }
            TINT_ENV_DECAY => {
                let decay_len = vec_len(self.decay_rate);
                let current_len = vec_len(self.current);
                if decay_len > current_len || current_len <= TINT_FADE_EPS {
                    self.state = TINT_ENV_REST;
                    self.current = [0.0; 3];
                } else {
                    self.current = vec_add(self.decay_rate, self.current);
                }
            }
            TINT_ENV_ATTACK => {
                let delta = vec_sub(self.current, self.peak);
                let delta_len = vec_len(delta);
                if vec_len(self.attack_rate) > delta_len || delta_len <= TINT_FADE_EPS {
                    self.state = TINT_ENV_SUSTAIN;
                    self.current = self.peak;
                } else {
                    self.current = vec_add(self.attack_rate, self.current);
                }
            }
            _ => {}
        }
    }
}

/// Client-only drawable state belonging to one world. Construction is inert;
/// sampling requires this explicit owner and the completed presentation frame.
#[derive(Debug, Default)]
pub(crate) struct DrawableTintEnvelopes {
    envelopes: game_engine::common::fast_hash::FxHashMap<u32, HostTintEnvelope>,
}

impl DrawableTintEnvelopes {
    pub(crate) fn sample(
        &mut self,
        object_id: u32,
        logic_frame: u32,
        disabled_dark: bool,
        subdual: bool,
        frenzy: bool,
        infantry: bool,
    ) -> [f32; 3] {
        let kind = tint_kind(disabled_dark, subdual, frenzy);
        let env = self.envelopes.entry(object_id).or_default();
        if !env.seen || env.last_kind != kind {
            if kind == TINT_KIND_NONE {
                if env.seen {
                    env.release();
                }
            } else {
                let frames = tint_attack_frames(kind);
                env.play(tint_peak(kind, infantry), frames, frames);
            }
            env.last_kind = kind;
        }
        let steps = if !env.seen {
            1
        } else if logic_frame > env.last_frame {
            (logic_frame - env.last_frame).min(300)
        } else {
            0
        };
        for _ in 0..steps {
            env.update();
        }
        env.last_frame = logic_frame;
        env.seen = true;
        env.current
    }
}

/// C++ `TintEnvelope` snapshot for live save/load (current ADSR sample).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct DrawableTintEnvelopePersist {
    pub current: [f32; 3],
    pub peak: [f32; 3],
    pub attack_rate: [f32; 3],
    pub decay_rate: [f32; 3],
    pub state: u8,
    pub last_kind: u8,
    pub last_frame: u32,
    pub seen: bool,
}

impl DrawableTintEnvelopes {
    pub(crate) fn capture(&self, object_id: u32) -> Option<DrawableTintEnvelopePersist> {
        self.envelopes
            .get(&object_id)
            .map(|env| DrawableTintEnvelopePersist {
                current: env.current,
                peak: env.peak,
                attack_rate: env.attack_rate,
                decay_rate: env.decay_rate,
                state: env.state,
                last_kind: env.last_kind,
                last_frame: env.last_frame,
                seen: env.seen,
            })
    }
    pub(crate) fn restore(&mut self, object_id: u32, persist: DrawableTintEnvelopePersist) {
        self.envelopes.insert(
            object_id,
            HostTintEnvelope {
                current: persist.current,
                peak: persist.peak,
                attack_rate: persist.attack_rate,
                decay_rate: persist.decay_rate,
                state: persist.state,
                last_kind: persist.last_kind,
                last_frame: persist.last_frame,
                seen: persist.seen,
            },
        );
    }
    pub(crate) fn retain(&mut self, mut alive: impl FnMut(u32) -> bool) {
        self.envelopes.retain(|id, _| alive(*id));
    }
    pub(crate) fn clear(&mut self) {
        self.envelopes.clear();
    }
}

#[cfg(test)]
mod stealth_grant_tests {
    use super::{Object, STEALTH_UPDATE_PULSE_PHASE_RATE, ThingTemplate, stealth_update_pulse_opacity};
    use super::{StealthForbiddenConditions as C, StealthUpdateData, StealthWorldFacts};

    #[test]
    fn disguise_uses_authored_gain_and_reveal_durations() {
        let mut template = ThingTemplate::new("CustomDisguise");
        template.stealth_update = Some(StealthUpdateData {
            disguise_transition_frames: 4,
            disguise_reveal_transition_frames: 6,
            ..Default::default()
        });
        let mut unit = Object::new(template, super::ObjectId(81), super::Team::GLA);
        unit.apply_disguise("Target", super::Team::USA, Some(1));
        assert_eq!(unit.status.disguise_transition_frames, 4);
        assert!(!unit.tick_disguise_transition());
        assert!(unit.tick_disguise_transition());
        assert!(unit.status.disguised);
        unit.clear_disguise();
        assert_eq!(unit.status.disguise_transition_frames, 6);
        assert!(!unit.tick_disguise_transition());
        assert!(!unit.tick_disguise_transition());
        assert!(unit.tick_disguise_transition());
        assert!(!unit.status.disguised);
    }

    #[test]
    fn grant_recloaks_after_fire_and_rolling_delay() {
        let mut unit = Object::new(ThingTemplate::new("TestTank"), super::ObjectId(1), super::Team::GLA);
        unit.apply_grant_stealth(0);
        assert!(unit.status.stealthed && unit.innate_stealth);
        let data = StealthUpdateData::default();
        let facts = StealthWorldFacts { flags: C::ATTACKING, owner_can_stealth: true, ..Default::default() };
        unit.set_status_firing_weapon(true);
        for frame in [10, 20] {
            let allowed = unit.allowed_to_stealth(&data, facts, frame);
            assert!(!allowed);
            unit.apply_stealth_allowed(frame, allowed, 30);
        }
        assert!(!unit.status.stealthed);
        assert!(unit.innate_stealth);
        assert_eq!(unit.stealth_update.allowed_frame, 50);
        unit.set_status_firing_weapon(false);
        let allowed = unit.allowed_to_stealth(&data, facts, 40);
        unit.apply_stealth_allowed(40, allowed, 30);
        assert!(!unit.status.stealthed);
        unit.apply_stealth_allowed(50, allowed, 30);
        assert!(unit.status.stealthed);
    }

    #[test]
    fn authored_spawn_delay_and_upgrade_wait_for_deadline() {
        let mut template = ThingTemplate::new("Hero");
        template.stealth_update = Some(StealthUpdateData { innate_stealth: true, stealth_delay_frames: 60, ..Default::default() });
        let mut hero = Object::new(template, super::ObjectId(2), super::Team::USA);
        let mut random = game_engine::common::random_value::RandomState::default();
        hero.construct_stealth_update(0, &mut random);
        assert!(hero.innate_stealth);
        hero.apply_stealth_allowed(59, true, 60);
        assert!(!hero.status.stealthed);
        hero.apply_stealth_allowed(60, true, 60);
        assert!(hero.status.stealthed);

        let mut rebel = Object::new(ThingTemplate::new("Rebel"), super::ObjectId(3), super::Team::GLA);
        rebel.apply_stealth_allowed(0, false, 75);
        rebel.innate_stealth = true;
        rebel.apply_stealth_allowed(10, true, 75);
        assert!(!rebel.status.stealthed);
        rebel.apply_stealth_allowed(75, true, 75);
        assert!(rebel.status.stealthed);
    }

    #[test]
    fn forbidden_conditions_use_world_facts_and_primary_fire() {
        let mut unit = Object::new(ThingTemplate::new("TestUnit"), super::ObjectId(4), super::Team::USA);
        let data = StealthUpdateData::default();
        let mut facts = StealthWorldFacts { owner_can_stealth: true, ..Default::default() };
        facts.flags = C::NO_BLACK_MARKET.union(C::RIDERS_ATTACKING);
        facts.black_market_missing = true;
        assert!(!unit.allowed_to_stealth(&data, facts, 10));
        facts.black_market_missing = false;
        facts.riders_attacking = true;
        assert!(!unit.allowed_to_stealth(&data, facts, 10));
        facts.riders_attacking = false;
        facts.contained_by_non_garrisonable = true;
        assert!(!unit.allowed_to_stealth(&data, facts, 10));
        facts.contained_by_non_garrisonable = false;
        assert!(unit.allowed_to_stealth(&data, facts, 10));
        unit.core.script_unstealthed = true;
        assert!(!unit.allowed_to_stealth(&data, facts, 10));
        unit.set_status_stealthed(true);
        unit.apply_stealth_allowed(10, false, 0);
        assert!(!unit.status.stealthed);
        unit.core.script_unstealthed = false;
        facts.flags = C::FIRING_PRIMARY;
        unit.set_status_firing_weapon(true);
        unit.secondary_weapon = Some(crate::game_logic::Weapon {
            last_fire_frame: 10,
            ..Default::default()
        });
        assert!(unit.allowed_to_stealth(&data, facts, 10));
        unit.weapon = Some(crate::game_logic::Weapon {
            last_fire_frame: 10,
            ..Default::default()
        });
        assert!(!unit.allowed_to_stealth(&data, facts, 10));
        assert!(!unit.allowed_to_stealth(&data, facts, 11));
        assert!(unit.allowed_to_stealth(&data, facts, 12));
        // C++ compares each extant slot, including the initial frame-zero
        // value, and unsigned subtraction wraps at frame zero.
        unit.weapon.as_mut().unwrap().last_fire_frame = 0;
        assert!(!unit.allowed_to_stealth(&data, facts, 1));
        assert!(unit.allowed_to_stealth(&data, facts, 0));
        unit.set_status_firing_weapon(false);
        facts.flags = C::MOVING;
        unit.movement.velocity = glam::Vec3::new(10.0, 0.0, 0.0);
        assert!(!unit.allowed_to_stealth(&data, facts, 12));
        unit.movement.velocity = glam::Vec3::ZERO;
        assert!(unit.allowed_to_stealth(&data, facts, 12));
    }

    #[test]
    fn heat_vision_second_pass_skips_mines_and_hints_owner_fire() {
        assert_eq!(
            super::stealth_second_material_pass_opacity(true, true, false, false, false, false),
            1.0
        );
        assert_eq!(
            super::stealth_second_material_pass_opacity(true, true, false, true, false, false),
            0.0
        );
        assert_eq!(
            super::stealth_second_material_pass_opacity(false, false, false, false, false, true),
            1.0
        );
        assert_eq!(
            super::stealth_second_material_pass_opacity(true, false, false, false, false, false),
            0.0
        );
    }

    #[test]
    fn stealth_attacking_is_fire_state_not_approach() {
        let mut unit = Object::new(
            ThingTemplate::new("TestTank"),
            super::ObjectId(5),
            super::Team::USA,
        );
        unit.status.attacking = true;
        unit.set_ai_state(
            super::AIState::AttackMoving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(!unit.stealth_is_firing_weapon());
        unit.set_status_firing_weapon(true);
        assert!(unit.stealth_is_firing_weapon());
    }

    #[test]
    fn stealth_detector_distance_is_horizontal_xz() {
        let a = glam::Vec3::new(0.0, 0.0, 0.0);
        let b = glam::Vec3::new(30.0, 400.0, 40.0);
        let d = Object::stealth_detector_distance_2d(a, b);
        assert!(
            (d - 50.0).abs() < 0.01,
            "altitude must not shrink 2D range, got {d}"
        );
        assert!(a.distance(b) > 400.0);
    }

    #[test]
    fn healing_icon_uses_actual_heal_and_three_second_window() {
        let mut unit = Object::new(
            ThingTemplate::new("TestTank"),
            super::ObjectId(6),
            super::Team::USA,
        );
        unit.health.current = 50.0;
        unit.health.maximum = 100.0;
        unit.sole_healing_benefactor_expiration_frame = 999;
        assert!(!unit.should_show_healing_icon(100));
        unit.last_healing_timestamp = Some(51);
        assert!(!unit.should_show_healing_icon(90));
        assert!(unit.should_show_healing_icon(91));
        assert!(unit.should_show_healing_icon(141));
        assert!(!unit.should_show_healing_icon(142));
        unit.status.sold = true;
        assert!(!unit.should_show_healing_icon(95));
        unit.status.sold = false;
        unit.health.current = unit.health.maximum;
        assert!(!unit.should_show_healing_icon(95));
    }

    #[test]
    fn stealth_taking_damage_uses_retained_damage_info_type() {
        let mut unit = Object::new(
            ThingTemplate::new("TestTank"),
            super::ObjectId(6),
            super::Team::USA,
        );
        unit.last_damage_timestamp = Some(10);
        unit.last_damage_info_type = Some(crate::game_logic::combat::DamageType::Bullet);
        assert!(unit.stealth_taking_non_healing_damage(10));
        assert!(unit.stealth_taking_non_healing_damage(11));
        assert!(!unit.stealth_taking_non_healing_damage(12));
        unit.last_damage_info_type = Some(crate::game_logic::combat::DamageType::Healing);
        assert!(!unit.stealth_taking_non_healing_damage(10));

        // A same-frame non-healing hit after healing keeps the healing timestamp
        // but may replace the retained DamageInfo. C++ reads that DamageInfo type,
        // not the healing clock.
        unit.last_healing_timestamp = Some(10);
        unit.last_damage_info_type = Some(crate::game_logic::combat::DamageType::Bullet);
        assert!(unit.stealth_taking_non_healing_damage(10));
    }

    #[test]
    fn stealth_taking_damage_uses_cpp_unsigned_frame_zero_boundary() {
        let mut unit = Object::new(
            ThingTemplate::new("TestTank"),
            super::ObjectId(8),
            super::Team::USA,
        );
        unit.last_damage_timestamp = Some(0);
        assert!(
            !unit.stealth_taking_non_healing_damage(0),
            "C++ unsigned `now - 1` wraps to FOREVER on frame zero"
        );
        assert!(unit.stealth_taking_non_healing_damage(1));
        assert!(!unit.stealth_taking_non_healing_damage(2));
    }

    #[test]
    fn stealth_update_pulse_matches_cpp_set_effective_opacity() {
        let (op0, ph1) = stealth_update_pulse_opacity(0.0, 0.5);
        assert!((op0 - 0.75).abs() < 1e-5);
        assert!((ph1 - STEALTH_UPDATE_PULSE_PHASE_RATE).abs() < 1e-5);
        let (op_hi, _) = stealth_update_pulse_opacity(std::f32::consts::FRAC_PI_2, 0.5);
        assert!((op_hi - 1.0).abs() < 1e-5);
        let (op_lo, _) = stealth_update_pulse_opacity(3.0 * std::f32::consts::FRAC_PI_2, 0.5);
        assert!((op_lo - 0.5).abs() < 1e-5);

        let mut hero = Object::new(
            ThingTemplate::new("AmericaInfantryColonelBurton"),
            super::ObjectId(7),
            super::Team::USA,
        );
        let data = crate::game_logic::object::StealthUpdateData::default();
        hero.status.stealthed = true;
        hero.apply_stealth_update_pulse(&data);
        assert!(
            hero.camo_friendly_opacity >= 0.5 - 1e-4
                && hero.camo_friendly_opacity <= 1.0 + 1e-4
                && (hero.camo_friendly_opacity - 1.0).abs() > 1e-3,
            "cloaked unit must pulse away from full opacity, got {}",
            hero.camo_friendly_opacity
        );
        assert!(hero.stealth_update.pulse_phase > 0.0);
        let phase_after = hero.stealth_update.pulse_phase;
        hero.status.stealthed = false;
        hero.apply_stealth_update_pulse(&data);
        assert!((hero.camo_friendly_opacity - 1.0).abs() < 1e-4);
        assert!(hero.stealth_update.pulse_phase > phase_after);
    }


    #[test]
    fn temp_grant_revoke_clears_innate_latch_and_cannot_recloak() {
        // C++ receiveGrant(FALSE): clear CAN_STEALTH|STEALTHED, FOREVER delay,
        // opacity 1.0. Live apply_grant_stealth latches innate_stealth; expire
        // must leftover-revoke instead of no-op on that latch.
        let mut worker = Object::new(
            ThingTemplate::new("GLAInfantryWorker"),
            super::ObjectId(12),
            super::Team::GLA,
        );
        worker.apply_grant_stealth(10);
        worker.stealth_update.frames_granted = 600;
        worker.camo_friendly_opacity = 0.5;
        assert!(worker.innate_stealth);
        assert!(worker.status.stealthed);

        worker.revoke_grant_stealth();
        assert!(
            !worker.innate_stealth,
            "receiveGrant(false) clears CAN_STEALTH"
        );
        assert!(!worker.status.stealthed);
        assert_eq!(worker.stealth_update.frames_granted, 0);
        assert_eq!(worker.stealth_update.allowed_frame, u32::MAX);
        assert!((worker.camo_friendly_opacity - 1.0).abs() < 1e-5);
        let facts = StealthWorldFacts { owner_can_stealth: worker.innate_stealth, ..Default::default() };
        assert!(!worker.allowed_to_stealth(&StealthUpdateData::default(), facts, 700));
    }

    #[test]
    fn unmanned_does_not_dark_tint_underpowered_does() {
        assert!(!super::drawable_disabled_dark_tint(
            false, false, false, false, false, false, false, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, false, true, false, false, false, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, true, false, false, false, false, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, false, false, true, false, false, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, false, false, false, true, false, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, false, false, false, false, true, false
        ));
        assert!(super::drawable_disabled_dark_tint(
            false, false, false, false, false, false, false, true
        ));
    }

    #[test]
    fn status_tint_envelope_ramps_disabled_then_releases() {
        let mut owner = super::DrawableTintEnvelopes::default();
        let first = owner.sample(9001, 0, true, false, false, false);
        assert!(first[0] < -0.01 && first[0] > -0.5);
        let mut color = first;
        for frame in 1..=30 {
            color = owner.sample(9001, frame, true, false, false, false);
        }
        assert!((color[0] + 0.5).abs() < 0.02);
        assert!((color[1] + 0.5).abs() < 0.02);
        let mut faded = color;
        for frame in 31..=61 {
            faded = owner.sample(9001, frame, false, false, false, false);
        }
        assert!(faded[0].abs() < 0.05);
        assert!(faded[1].abs() < 0.05);
        assert!(faded[2].abs() < 0.05);
    }

    #[test]
    fn subdual_envelope_uses_150_frame_attack() {
        let mut owner = super::DrawableTintEnvelopes::default();
        let early = owner.sample(9002, 0, false, true, false, false);
        assert!(early[2] > 0.0 && early[2] < 0.8);
        let mut color = early;
        for frame in 1..=30 {
            color = owner.sample(9002, frame, false, true, false, false);
        }
        assert!(color[2] < 0.79, "subdual must not finish in 1s");
        for frame in 31..=150 {
            color = owner.sample(9002, frame, false, true, false, false);
        }
        assert!((color[2] - 0.8).abs() < 0.03);
    }
}

#[cfg(test)]
mod detector_material_tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team, ThingTemplate};

    #[test]
    fn detector_material_excludes_only_mines_and_preserves_their_residual() {
        let mut object = Object::new(
            ThingTemplate::new("DetectorMaterial"),
            ObjectId(77),
            Team::USA,
        );
        object.thing.template.kind_of.insert(KindOf::DemoTrap);
        object.apply_detected_heat_vision_second_pass();
        assert_eq!(
            object.pending_second_material_pass(),
            Some(1.0),
            "demo traps without MINE are eligible"
        );
        object.thing.template.kind_of.insert(KindOf::Mine);
        object.queue_second_material_pass(0.375);
        object.apply_detected_heat_vision_second_pass();
        assert_eq!(
            object.pending_second_material_pass(),
            Some(0.375),
            "excluded scans are inert"
        );
    }
}

#[cfg(test)]
mod vision_spied_refcount_tests {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn vision_spied_two_sources_one_off_keeps_vision_like_cpp_refcount() {
        // C++ Object.cpp:5220-5250 m_visionSpiedBy[] refcount; mask rebuilt only on 0<->1.
        let mut obj = Object::new(ThingTemplate::new("SpiedTank"), ObjectId(9), Team::GLA);
        obj.set_vision_spied_by_player(2, true);
        obj.set_vision_spied_by_player(2, true);
        obj.set_vision_spied_by_player(2, false);
        assert!(obj.is_vision_spied_by_player(2), "one spy source still on");
        assert_eq!(obj.vision_spies.mask(), 1 << 2);
        obj.set_vision_spied_by_player(2, false);
        assert!(!obj.is_vision_spied_by_player(2));
        assert_eq!(obj.vision_spies.mask(), 0);
    }
}
