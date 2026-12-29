use super::*;

impl Object {
    /// C++ `Object::setSafeOcclusionFrame(frame + getOcclusionDelay())`.
    /// GarrisonContain/TunnelContain `onRemoving` and Object create.
    pub fn stamp_safe_occlusion_frame(&mut self, current_frame: u32) {
        self.display.appearance.safe_occlusion_frame =
            current_frame.saturating_add(template_occlusion_delay_frames(&self.thing().template));
    }

    /// C++ `GarrisonContain::update` dead-occupant stamp:
    /// `HUGE_FRAME_IN_FUTURE = LOGICFRAMES_PER_SECOND * 1000`.
    pub fn stamp_safe_occlusion_frame_huge(&mut self, current_frame: u32) {
        self.display.appearance.safe_occlusion_frame = current_frame.saturating_add(30_000);
    }

    #[inline]
    pub fn is_kind_of(&self, kind: KindOf) -> bool {
        self.thing.is_kind_of(kind)
    }

    /// C++ `ThingTemplate::m_kindof` bits for PartitionFilterAcceptByKindOf.
    pub fn kind_of_cpp_mask(&self) -> u128 {
        crate::game_logic::host_radar_stealth_vision::kind_of_set_cpp_mask(
            &self.thing.template.kind_of,
        )
    }

    /// C++ `Thing::isKindOfMulti`.
    pub fn is_kind_of_multi(&self, required: u128, forbidden: u128) -> bool {
        generals_sim::stealth_detector::detector_accepts_kindof(
            self.kind_of_cpp_mask(),
            required,
            forbidden,
        )
    }

    /// C++ PoisonedBehavior::onDamage.
    pub fn notify_poisoned_on_damage(
        &mut self,
        current_frame: u32,
        damage_type: crate::game_logic::combat::DamageType,
        damage_dealt: f32,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) {
        use crate::game_logic::host_poisoned_behavior::{
            HostPoisonedBehaviorData, is_poison_damage_type, legacy_retail_timing,
            timing_from_object_definition,
        };
        if !is_poison_damage_type(damage_type) || damage_dealt <= 0.0 {
            return;
        }
        let authored_timing = self
            .thing
            .template
            .modules.receiving_object_definition
            .as_deref()
            .and_then(timing_from_object_definition);
        if self.condition.damage.poisoned_behavior.is_none() {
            // C++ Object::onDamage only reaches modules actually instantiated
            // from the template. DAMAGE_POISON alone does not create one.
            if authored_timing.is_none() {
                return;
            }
            self.condition.damage.poisoned_behavior = Some(HostPoisonedBehaviorData::default());
        }
        if let Some(p) = self.condition.damage.poisoned_behavior.as_mut() {
            p.start_poisoned_effects_with_timing(
                current_frame,
                damage_dealt,
                death_type,
                authored_timing.unwrap_or_else(legacy_retail_timing),
            );
        }
    }

    /// C++ PoisonedBehavior::onHealing.
    pub fn clear_poisoned_on_healing(&mut self) {
        if let Some(p) = self.condition.damage.poisoned_behavior.as_mut() {
            p.stop_poisoned_effects();
        }
    }

    /// C++ PoisonedBehavior::update residual. Returns DoT damage to apply.
    pub fn tick_poisoned_behavior(
        &mut self,
        current_frame: u32,
    ) -> Option<(f32, crate::game_logic::host_usa_pilot::HostDeathType)> {
        let alive = !self.status.destroyed
            && !self.status.effectively_dead
            && !self.status.death.keep_as_rubble
            && self.active_body_ledger.health.is_alive();
        let Some(p) = self.condition.damage.poisoned_behavior.as_mut() else {
            return None;
        };
        let timing = self
            .thing
            .template
            .modules.receiving_object_definition
            .as_deref()
            .and_then(crate::game_logic::host_poisoned_behavior::timing_from_object_definition)
            .unwrap_or_else(crate::game_logic::host_poisoned_behavior::legacy_retail_timing);
        let dmg = p.tick_with_timing(current_frame, timing);
        if p.should_stop(current_frame) && alive {
            p.stop_poisoned_effects();
        }
        dmg
    }

    /// Presentation: poisoned tint residual.
    pub fn is_poison_tinted(&self) -> bool {
        self.condition.damage.poisoned_behavior
            .as_ref()
            .map(|p| p.tint_poisoned)
            .unwrap_or(false)
    }

    /// C++ Object::defect / friend_setUndetectedDefector + DefectionHelper timer.
    pub fn begin_undetected_defection(&mut self, now: u32, protection_frames: u32, with_fx: bool) {
        if self.abilities.interactions.defection_helper.is_none() {
            self.abilities.interactions.defection_helper =
                Some(crate::game_logic::host_defection_helper::HostDefectionHelperData::default());
        }
        if let Some(d) = self.abilities.interactions.defection_helper.as_mut() {
            crate::game_logic::host_defection_helper::defect_team(
                d,
                now,
                protection_frames,
                with_fx,
            );
        }
    }

    pub fn is_undetected_defector(&self) -> bool {
        self.abilities.interactions.defection_helper
            .as_ref()
            .map(|d| d.is_undetected_defector())
            .unwrap_or(false)
    }

    pub fn blow_defector_cover(&mut self) {
        if let Some(d) = self.abilities.interactions.defection_helper.as_mut() {
            d.blow_cover();
        }
    }

    /// C++ ObjectDefectionHelper::update.
    pub(in crate::game_logic) fn tick_defection_helper(
        &mut self,
        now: u32,
        has_drawable: bool,
    ) -> Option<crate::game_logic::host_defection_helper::DefectionFlash> {
        let firing = self.status.weapon.firing;
        let dead =
            self.status.destroyed || self.status.effectively_dead || self.active_body_ledger.health.current <= 0.0;
        self.abilities.interactions.defection_helper
            .as_mut()
            .and_then(|helper| helper.tick(now, firing, dead, has_drawable))
    }

    /// C++ FireWeaponPower::doSpecialPower.
    pub fn activate_fire_weapon_power(&mut self, target: Option<(f32, f32)>, frame: u32) -> bool {
        if self.is_disabled() {
            return false;
        }
        let shots =
            crate::game_logic::host_fire_weapon_power::max_shots_for_template(&self.identity.template_name);
        self.abilities.powers.fire_weapon_power = Some(match target {
            Some((x, z)) => {
                crate::game_logic::host_fire_weapon_power::HostFireWeaponPowerRequest::at_location(
                    shots, x, z,
                )
            }
            None => crate::game_logic::host_fire_weapon_power::HostFireWeaponPowerRequest::at_self(
                shots,
            ),
        });
        // C++ reloadAllAmmo(TRUE).
        self.reload_all_ammo_at_frame(frame);
        true
    }

    /// C++ FireWeaponPower::doSpecialPowerAtObject.
    pub fn activate_fire_weapon_power_at_object(
        &mut self,
        target_id: crate::game_logic::ObjectId,
        frame: u32,
    ) -> bool {
        if self.is_disabled() {
            return false;
        }
        let shots =
            crate::game_logic::host_fire_weapon_power::max_shots_for_template(&self.identity.template_name);
        self.abilities.powers.fire_weapon_power = Some(
            crate::game_logic::host_fire_weapon_power::HostFireWeaponPowerRequest::at_object(
                shots, target_id,
            ),
        );
        self.reload_all_ammo_at_frame(frame);
        true
    }

    /// Restore the receiving RepairDock module after snapshot identity validation.
    pub(crate) fn restore_repair_dock_state(
        &mut self,
        frames: f32,
        last: Option<ObjectId>,
        per_frame: f32,
    ) {
        self.thing.template.docking.repair_dock_frames_for_full_heal = Some(frames);
        self.work.docking.repair = generals_sim::docking::RepairDockCache {
            last_repair: last,
            health_per_frame: per_frame,
        };
    }
}
