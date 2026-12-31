use super::*;

mod battle_bus;

mod containment;

impl Object {
    /// DeliverPayloadAIUpdate.cpp:137–145, 1155–1162. HeadOffMap keeps
    /// driving its own locomotor while refusing newly issued AI orders.
    pub(crate) fn refuses_ai_orders(&self) -> bool {
        self.aircraft.flights.artillery_barrage_transport
            .as_ref()
            .is_some_and(|flight| flight.is_departing())
    }

    /// CPP Object.cpp2878: AI command mobility reads KINDOF_IMMOBILE and
    /// the object's disabled mask. Construction status is a separate flag.
    pub(crate) fn is_mobile_for_ai_command(&self) -> bool {
        !self.is_kind_of(KindOf::Immobile) && !self.has_disabled_type()
    }

    /// Original DISABLED mask, independent of construction and weapon jamming.
    #[inline]
    pub(crate) fn has_disabled_type(&self) -> bool {
        self.status.disabled.held || self.has_disabled_type_except_held()
    }

    #[inline]
    pub(crate) fn has_disabled_type_except_held(&self) -> bool {
        self.status.disabled.any_except_held()
    }

    // Command system compatibility methods
    #[inline]
    pub fn can_move(&self) -> bool {
        // C++ Object::isMobile: KINDOF_IMMOBILE or isDisabled() → false.
        // weapons_jammed intentionally does NOT block movement (weapons-only residual).
        // Docked aircraft may move (takeoff/sortie residual).
        // Shock flailing: block commanded move while STUNNED_FLAILING
        // (stun_frames > 15). Settled STUNNED phase may still stagger via velocity.
        if !self.is_mobile()
            || !self.is_alive()
            || self.status.deployed
            || self.motion.shock.stun_frames > 15
            || self.is_disabled()
        {
            return false;
        }
        !matches!(self.ai_state(), AIState::Docked | AIState::Garrisoned)
            || self.is_parked_at_airfield()
    }

    #[cfg(test)]
    pub(crate) fn set_destination(
        &mut self,
        destination: Vec3,
        frame: u32,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        let _ =
            self.takeoff_from_airfield_parking_with_operation(audio, frame, &mut Default::default());
        if self.status.deployed {
            self.set_deployed(false, audio);
        }
        self.move_to(destination, frame, movement_events, audio);
    }

    pub(crate) fn set_destination_with_operation(
        &mut self,
        destination: Vec3,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let _ = self.takeoff_from_airfield_parking_with_operation(
            audio,
            operation_frame,
            operation_effects,
        );
        // C++ DeployStyle: ordered move packs up (undeploy) residual.
        if self.status.deployed {
            self.set_deployed(false, audio);
        }
        self.move_to_at_frame(destination, operation_frame, movement_events, audio);
    }

    pub fn clear_target(&mut self, _audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.targeting.target = None;
        self.targeting.target_location = None;
        self.set_status_force_attack(false);
        self.set_status_attacking(false);
    }

    pub fn set_target(
        &mut self,
        target: Option<ObjectId>,
        frame: u32,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_target_with_operation(target, attack_events, audio, frame, &mut Default::default())
    }

    pub fn set_target_with_operation(
        &mut self,
        target: Option<ObjectId>,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if target.is_some() {
            let _ = self.takeoff_from_airfield_parking_with_operation(
                audio,
                operation_frame,
                operation_effects,
            );
        }
        self.targeting.target = target;
        if target.is_some() {
            self.targeting.target_location = None;

            self.set_ai_state(AIState::Attacking, operation_frame, audio);
            self.set_status_attacking(true);
        } else {
            self.targeting.target_location = None;
            self.set_status_force_attack(false);
            self.set_status_attacking(false);
        }
        if let Some(target) = target {
            attack_events.record(self.id, target);
        }
    }

    pub fn note_attack_target_with_operation(
        &mut self,
        target: ObjectId,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let _ = self.takeoff_from_airfield_parking_with_operation(
            audio,
            operation_frame,
            operation_effects,
        );
        if self.targeting.target != Some(target) {
            self.targeting.target_location = None;

            attack_events.record(self.id, target);
        }
        self.targeting.target = Some(target);
        self.set_status_attacking(true);
    }

    /// Set order target without forcing AIState::Attacking.
    /// Used by capture/hijack/gather/special-ability pathing where
    /// `path_to_goal_with_state` owns the AI state residual.
    /// Records the positive targeting observation after the canonical write.
    pub fn clear_order_target(&mut self, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.set_order_target_state(None, audio);
    }

    pub fn set_order_target(
        &mut self,
        target: Option<ObjectId>,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_order_target_with_operation(
            target,
            attack_events,
            audio,
            0,
            &mut Default::default(),
        )
    }

    pub fn set_order_target_with_operation(
        &mut self,
        target: Option<ObjectId>,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.set_order_target_state_with_operation(
            target,
            audio,
            operation_frame,
            operation_effects,
        );
        if let Some(target) = target {
            attack_events.record(self.id, target);
        }
    }

    /// Reconstruct the saved order without admitting a new player/AI order.
    /// Presentation receipts are transient and must not be replayed by load.
    pub(crate) fn restore_order_target(
        &mut self,
        target: Option<ObjectId>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_order_target_state(target, audio);
    }

    fn set_order_target_state(
        &mut self,
        target: Option<ObjectId>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_order_target_state_with_operation(target, audio, 0, &mut Default::default())
    }

    fn set_order_target_state_with_operation(
        &mut self,
        target: Option<ObjectId>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if target.is_some() {
            let _ = self.takeoff_from_airfield_parking_with_operation(
                audio,
                operation_frame,
                operation_effects,
            );
        }
        self.targeting.target = target;
        self.targeting.target_location = None;

        self.set_status_force_attack(false);
        self.set_status_attacking(false);
    }

    /// Check whether this object can fire the requested special power.
    ///
    /// Per-power residual: only this power's timer must be clear (other SWs may
    /// still be reloading). Aggregate `special_power_ready` is refreshed for HUD.
    pub fn is_special_power_ready(&self, power: &SpecialPowerType) -> bool {
        if !self.is_alive() || self.is_disabled() {
            return false;
        }
        // C++ SpecialPowerModule::isReady requires m_pausedCount == 0.
        if self.is_special_power_countdown_paused(power) {
            return false;
        }
        if let Some(module) = self.thing().template.special_power_module_for_command(power) {
            return self.abilities.special_powers.authored_special_power_timers.get(&module.source_index)
                .is_none_or(|(remaining, paused)| *remaining <= 0.0 && *paused == 0);
        }
        let remaining = self
            .abilities.special_powers.cooldowns
            .get(power)
            .copied()
            .unwrap_or(0.0);
        remaining <= 0.0
    }

    /// C++ SpecialPowerModule::pauseCountdown — refcount, not a set.
    ///
    /// First pause increments the count. Nested pauses only increment.
    /// Final unpause (count → 0) leaves remaining cooldown unchanged: live
    /// ticks already freeze while paused, so a power that was ready stays
    /// ready (`availableOnFrame` slides with pause duration in C++).
    pub fn pause_special_power_countdown(&mut self, power: &SpecialPowerType, pause: bool) {
        if let Some(index) = self.thing().template.special_power_module_for_command(power).map(|m| m.source_index) {
            let state = self.abilities.special_powers.authored_special_power_timers.entry(index).or_default();
            if pause {
                state.1 = state.1.saturating_add(1);
            } else {
                state.1 = state.1.saturating_sub(1);
            }
            return;
        }
        if pause {
            let count = self.abilities.special_powers.paused.entry(power.clone()).or_insert(0);
            *count = count.saturating_add(1);
        } else if let Some(count) = self.abilities.special_powers.paused.get_mut(power) {
            if *count > 0 {
                *count -= 1;
            }
            if *count == 0 {
                self.abilities.special_powers.paused.remove(power);
            }
        }
    }

    /// UnpauseSpecialPowerUpgrade.cpp:59-68 walks every matching module.
    /// Several modules may share a template, regardless of command support.
    pub(in crate::game_logic) fn unpause_matching_power_modules(&mut self, template: &str) {
        use crate::game_logic::CapturePowerKind;
        let definition = &self.thing.template;
        let timers = &mut self.abilities.special_powers.authored_special_power_timers;
        for module in &definition.powers.special_power_modules {
            if module.special_power_template.eq_ignore_ascii_case(template)
                && let Some((_, paused)) = timers.get_mut(&module.source_index)
            {
                *paused = paused.saturating_sub(1);
            }
        }
        // Mirror init_special_power_ctor_arms. Capture uses the command timer
        // only when no admitted SpecialAbility owns that command's clock.
        if definition.capture.starts_paused
            && let Some(power) = definition.capture.power.special_power_type()
            && definition.special_power_module_for_command(&power).is_none()
            && CapturePowerKind::from_special_power_template(template) == definition.capture.power
        {
            self.pause_special_power_countdown(&power, false);
        }
    }

    /// C++ `m_pausedCount > 0`.
    pub fn is_special_power_countdown_paused(&self, power: &SpecialPowerType) -> bool {
        if let Some(module) = self.thing().template.special_power_module_for_command(power) {
            return self.abilities.special_powers.authored_special_power_timers.get(&module.source_index).is_some_and(|state| state.1 > 0);
        }
        self.abilities.special_powers.paused.get(power).copied().unwrap_or(0) > 0
    }

    /// C++ `SpecialPowerModule::setReadyFrame`.
    ///
    /// `seconds` is remaining countdown (`LOGICFRAMES_PER_SECOND * seconds` in
    /// C++ ScriptActions.cpp:4094-4113). Zero or negative means ready now.
    pub fn set_special_power_ready_seconds(&mut self, power: &SpecialPowerType, seconds: f32) {
        if let Some(index) = self.thing().template.special_power_module_for_command(power).map(|m| m.source_index) {
            self.abilities.special_powers.authored_special_power_timers.entry(index).or_default().0 = seconds.max(0.0);
            self.refresh_special_power_aggregate_cooldown();
            return;
        }
        if seconds <= 0.0 {
            self.abilities.special_powers.cooldowns.remove(power);
        } else {
            self.abilities.special_powers.cooldowns.insert(power.clone(), seconds);
        }
        self.refresh_special_power_aggregate_cooldown();
    }

    /// Remaining per-power countdown seconds (0 = ready).
    pub fn special_power_countdown_seconds(&self, power: &SpecialPowerType) -> f32 {
        if let Some(module) = self.thing().template.special_power_module_for_command(power) {
            return self.abilities.special_powers.authored_special_power_timers.get(&module.source_index).map_or(0.0, |state| state.0);
        }
        self.abilities.special_powers.cooldowns
            .get(power)
            .copied()
            .unwrap_or(0.0)
    }

    /// C++ Object::setWeaponBonusCondition(PLAYER_UPGRADE).
    pub fn set_weapon_bonus_player_upgrade(&mut self, enabled: bool) {
        self.armament.upgrades.weapon_bonus_player_upgrade = enabled;
    }

    /// C++ Object::setWeaponBonusCondition(DRONE_SPOTTING).
    pub fn set_weapon_bonus_drone_spotting(&mut self, enabled: bool) {
        self.armament.bonuses.drone_spotting = enabled;
    }

    /// C++ BodyModule::setArmorSetFlag(ARMORSET_PLAYER_UPGRADE).
    pub fn set_armor_set_player_upgrade(&mut self, enabled: bool) {
        self.armament.upgrades.armor_set_player_upgrade = enabled;
    }

    /// C++ AIUpdateInterface::setLocomotorUpgrade.
    pub fn set_locomotor_upgrade(&mut self, enabled: bool) {
        self.set_locomotor_upgrade_in(enabled, None);
    }

    pub(crate) fn set_locomotor_upgrade_in(
        &mut self,
        enabled: bool,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        self.armament.upgrades.locomotor_upgrade = enabled;
        if self
            .motion.locomotor.cur_locomotor_set
            .as_deref()
            .is_none_or(|set| set == "SET_NORMAL" || set == "SET_NORMAL_UPGRADED")
        {
            crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in(
                self,
                crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
                0,
                locomotors,
            );
        }
    }

    /// C++ AIUpdateInterface::xfer (AIUpdate.cpp:5134-5146) restores the
    /// current set's members through `xferSelfAndCurLocoPtr` and then
    /// `m_curLocomotorSet`; it does not rerun `chooseLocomotorSet`. The members
    /// are the template's authored row for the saved set.
    pub fn restore_saved_locomotor(&mut self, upgrade: bool, set: Option<String>) {
        self.armament.upgrades.locomotor_upgrade = upgrade;
        let members = set
            .as_deref()
            .and_then(crate::game_logic::host_upgrade_module::locomotor_set_kind_from_token)
            .and_then(|kind| {
                self.thing()
                    .template
                    .locomotion.authored_locomotor_sets
                    .as_ref()?
                    .iter()
                    .find(|row| row.kind == kind)
                    .map(|row| row.members.clone())
            });
        if let Some(members) = members {
            self.motion.locomotor.locomotor_set_names = members;
        }
        self.motion.locomotor.cur_locomotor_set = set;
    }

    /// C++ Drawable::setTerrainDecal(TERRAIN_DECAL_CHEMSUIT).
    pub(crate) fn apply_chemical_suit_decal(&mut self) {
        use crate::game_logic::host_battlemaster::TERRAIN_DECAL_CHEMSUIT;
        self.set_terrain_decal(TERRAIN_DECAL_CHEMSUIT);
        if self.display.appearance.terrain_decal.size <= 0.0 {
            let major = if self.geometry_info().authored {
                self.geometry_info().major_radius
            } else {
                self.display.selection_radius.max(8.0)
            };
            self.set_terrain_decal_size(major * 2.0, major * 2.0);
        }
        self.set_terrain_decal_opacity_immediate(1.0);
        self.display.appearance.terrain_decal.fade_rate = 0.0;
    }

    /// C++ Drawable::setTerrainDecal (HordeUpdate rings).
    pub fn set_terrain_decal(&mut self, decal_type: u8) {
        self.display.appearance.terrain_decal.set_type(decal_type);
    }

    /// C++ Drawable::getTerrainDecalType.
    pub fn get_terrain_decal_type(&self) -> u8 {
        self.display.appearance.terrain_decal.decal_type
    }

    /// C++ Drawable::setTerrainDecalSize.
    pub fn set_terrain_decal_size(&mut self, x: f32, _y: f32) {
        self.display.appearance.terrain_decal.set_size(x);
    }

    /// C++ Drawable::setTerrainDecalFadeTarget.
    pub fn set_terrain_decal_fade_target(&mut self, target: f32, rate: f32) {
        self.display.appearance.terrain_decal.set_fade_target(target, rate);
    }

    fn set_terrain_decal_opacity_immediate(&mut self, opacity: f32) {
        self.display.appearance.terrain_decal.set_opacity_immediate(opacity);
    }

    pub(crate) fn presentation_terrain_decal_opacity(&self) -> f32 {
        self.display.appearance.terrain_decal.presentation_opacity()
    }

    /// C++ `Drawable::update` LERP `m_decalOpacity` by fade rate; clear at 0.
    #[inline]
    pub fn tick_terrain_decal_fade(&mut self) {
        self.display.appearance.terrain_decal.tick_fade();
    }

    /// C++ CreateCrateDie.cpp:219-223 crate glow.
    pub fn apply_crate_terrain_decal(&mut self) {
        use crate::game_logic::host_battlemaster::{
            CRATE_DECAL_FADE_IN_RATE, CRATE_DECAL_SIZE_MULT, TERRAIN_DECAL_CRATE,
        };
        let major = if self.geometry_info().authored {
            self.geometry_info().major_radius
        } else {
            self.display.selection_radius.max(4.0)
        };
        let size = CRATE_DECAL_SIZE_MULT * major.max(1.0);
        self.set_terrain_decal(TERRAIN_DECAL_CRATE);
        self.set_terrain_decal_size(size, size);
        self.set_terrain_decal_opacity_immediate(0.0);
        self.set_terrain_decal_fade_target(1.0, CRATE_DECAL_FADE_IN_RATE);
    }

    /// C++ `Drawable::friend_bindToObject` / `changedTeam` for `KINDOF_FS_FAKE`.
    pub fn apply_fake_building_terrain_decal(&mut self) {
        use crate::game_logic::KindOf;
        use crate::game_logic::host_battlemaster::TERRAIN_DECAL_SHADOW_TEXTURE;
        if !self.is_kind_of(KindOf::FSFake) {
            return;
        }
        self.set_terrain_decal(TERRAIN_DECAL_SHADOW_TEXTURE);
        if self.display.appearance.terrain_decal.size <= 0.0 {
            let major = if self.geometry_info().authored {
                self.geometry_info().major_radius
            } else {
                self.display.selection_radius.max(20.0)
            };
            self.set_terrain_decal_size(major * 2.0, major * 2.0);
        }
        self.set_terrain_decal_opacity_immediate(1.0);
        self.display.appearance.terrain_decal.fade_rate = 0.0;
    }

    /// C++ HordeUpdate terrain-decal type / size / fade matrix.
    pub fn apply_horde_terrain_decal(
        &mut self,
        was_in_horde: bool,
        now_in_horde: bool,
        draw_icon_ui: bool,
    ) {
        use crate::game_logic::host_battlemaster::{
            TERRAIN_DECAL_NONE, hide_horde_flag_subobjects, horde_decal_fade,
            horde_decal_type, horde_major_radius,
            infantry_horde_decal_size_or_bbox, template_shadow_size,
            vehicle_horde_decal_size,
        };
        if self.thing.template.upgrades.horde_update.is_some() {
            hide_horde_flag_subobjects(&mut self.display.appearance.sub_object_visibility);
        }
        if !self.is_alive() {
            return;
        }
        let is_infantry = self.is_kind_of(crate::game_logic::KindOf::Infantry);
        if draw_icon_ui {
            // HordeUpdate.cpp:296: not a KINDOF_PORTABLE_STRUCTURE overlord ride-on.
            if now_in_horde && !self.is_kind_of(crate::game_logic::KindOf::PortableStructure) {
                let has_nationalism = self.armament.bonuses.nationalism;
                // evaluateMoraleBonus already nested FANATICISM inside NATIONALISM.
                let has_fanaticism = self.armament.bonuses.fanaticism;
                let ty = horde_decal_type(is_infantry, has_nationalism, has_fanaticism);
                if is_infantry {
                    let (sx, sy) = template_shadow_size(
                        &self.identity.template_name,
                        self.thing.template.draw.shadow_size_x,
                        self.thing.template.draw.shadow_size_y,
                    );
                    let geom = self.geometry_info();
                    let major = horde_major_radius(
                        geom.authored,
                        geom.major_radius,
                        self.display.selection_radius,
                    );
                    let minor = if geom.authored && geom.minor_radius > 0.0 {
                        geom.minor_radius
                    } else {
                        major
                    };
                    let size = infantry_horde_decal_size_or_bbox(sx, sy, major, minor);
                    self.set_terrain_decal_size(size, size);
                } else {
                    let geom = self.geometry_info();
                    let major = horde_major_radius(
                        geom.authored,
                        geom.major_radius,
                        self.display.selection_radius,
                    );
                    let size = vehicle_horde_decal_size(major);
                    self.set_terrain_decal_size(size, size);
                }
                if self.get_terrain_decal_type() != ty {
                    self.set_terrain_decal(ty);
                }
            }
        } else {
            self.set_terrain_decal(TERRAIN_DECAL_NONE);
        }

        if let Some((target, rate)) = horde_decal_fade(was_in_horde, now_in_horde) {
            self.set_terrain_decal_fade_target(target, rate);
        }
    }

    /// C++ SpecialPowerCompletionDie::setCreator.
    pub fn set_special_power_completion(
        &mut self,
        special_power_name: impl Into<String>,
        creator_id: u32,
    ) {
        if self
            .life.death_effects.special_power_completion
            .as_ref()
            .map(|d| d.creator_set)
            .unwrap_or(false)
        {
            return;
        }
        self.life.death_effects.special_power_completion = Some(
            crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionDieData::new(
                special_power_name,
                creator_id,
            ),
        );
    }

    /// C++ ObjectCreationList.cpp:386-393 / Weapon.cpp:1103-1113 setCreator.
    /// Stamps the creator only when this template carries SpecialPowerCompletionDie.
    pub fn bind_special_power_completion_creator(&mut self, creator_id: u32) {
        let Some(power) =
            crate::game_logic::host_special_power_completion_die::completion_die_power_for_template(
                &self.identity.template_name,
            )
        else {
            return;
        };
        self.set_special_power_completion(power, creator_id);
    }

    /// C++ SpecialPowerModule::startPowerRecharge (non-SharedNSync path).
    ///
    /// Sets this power's cooldown to full ReloadTime so PublicTimer SWs start
    /// charging when the structure is created/completed — not ready-to-fire.
    pub fn start_power_recharge(&mut self, power: &crate::command_system::SpecialPowerType) {
        if let Some(frames) = self.thing().template.special_power_module_for_command(power).map(|module| module.reload_time_frames) {
            self.start_power_recharge_with_frames(power, frames);
            return;
        }
        let cd = crate::game_logic::host_special_power_enum::special_power_reload_seconds(
            power,
        )
        .unwrap_or(self.abilities.powers.special_power_cooldown)
        .max(0.0);
        if cd > 0.0 {
            self.abilities.special_powers.cooldowns.insert(power.clone(), cd);
            // Legacy aggregate timer residual for single-slot HUD paths.
            self.abilities.powers.special_power_cooldown = cd;
            self.abilities.powers.special_power_cooldown_remaining = cd;
            self.set_special_power_ready(false);
        } else {
            self.abilities.special_powers.cooldowns.remove(power);
            // Flag-only: a zero-reload arm must not express force-ready for
            // the whole object (set_special_power_ready(true) clears every
            // power's countdown map entry).
            self.abilities.powers.special_power_ready = true;
            self.abilities.powers.special_power_cooldown_remaining = 0.0;
        }
        self.refresh_special_power_aggregate_cooldown();
    }

    /// Start one authored SpecialPower timer with its parsed C++ ReloadTime.
    ///
    /// The legacy helper above still services broad residual powers whose
    /// timings live in a handwritten table.  Paired Object INI abilities must
    /// never borrow that table (or `ThingTemplate::special_power_cooldown`)
    /// merely because they share a command enum.
    pub fn start_power_recharge_with_frames(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        reload_time_frames: u32,
    ) {
        if let Some(index) = self.thing().template.special_power_module_for_command(power).map(|m| m.source_index) {
            self.abilities.special_powers.authored_special_power_timers.entry(index).or_default().0 = reload_time_frames as f32 / 30.0;
            self.refresh_special_power_aggregate_cooldown();
            return;
        }
        let seconds = reload_time_frames as f32 / 30.0;
        if seconds > 0.0 {
            self.abilities.special_powers.cooldowns.insert(power.clone(), seconds);
            self.abilities.powers.special_power_cooldown = seconds;
            self.abilities.powers.special_power_cooldown_remaining = seconds;
            self.set_special_power_ready(false);
        } else {
            self.abilities.special_powers.cooldowns.remove(power);
        }
        self.refresh_special_power_aggregate_cooldown();
    }

    /// Consume a charge for the special power and start per-power cooldown.
    pub fn consume_special_power_charge(
        &mut self,
        power: &SpecialPowerType,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if !self.is_special_power_ready(power) {
            return;
        }
        // Prefer retail SpecialPower ReloadTime residual when known; else template cooldown.
        let cd = crate::game_logic::host_special_power_enum::special_power_reload_seconds(
            power,
        )
        .unwrap_or(self.abilities.powers.special_power_cooldown)
        .max(0.0);
        if cd > 0.0 {
            self.abilities.special_powers.cooldowns.insert(power.clone(), cd);
        } else {
            self.abilities.special_powers.cooldowns.remove(power);
        }
        self.refresh_special_power_aggregate_cooldown();
        if self.installed_missile_launcher_power().as_ref() == Some(power) {
            if let Some(data) = self.abilities.powers.missile_launcher_building.as_mut() {
                data.pending_initiate = true;
            } else if let Some(ini) = self.missile_launcher_ini() {
                let mut data = crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherBuildingUpdateData::from_ini(ini);
                data.pending_initiate = true;
                self.abilities.powers.missile_launcher_building = Some(Box::new(data));
            }
        }
        self.set_ai_state(AIState::Idle, frame, audio);
    }

    /// Refresh legacy aggregate ready/remaining from per-power residual timers.
    ///
    /// `special_power_ready` remains a compatibility aggregate for old HUD and
    /// script residuals; command buttons must use the exact module state.  A
    /// paused module is not ready even when its remaining countdown is zero, so
    /// it contributes a nonzero effective remainder to this conservative aggregate.
    pub fn refresh_special_power_aggregate_cooldown(&mut self) {
        let mut max_rem = 0.0_f32;
        for (remaining, paused) in self.abilities.special_powers.authored_special_power_timers.values() {
            let effective = if *paused > 0 { remaining.max(f32::EPSILON) } else { *remaining };
            max_rem = max_rem.max(effective);
        }
        for (power, remaining) in &self.abilities.special_powers.cooldowns {
            let effective = if self.abilities.special_powers.paused.get(power).copied().unwrap_or(0) > 0 {
                remaining.max(f32::EPSILON)
            } else {
                *remaining
            };
            max_rem = max_rem.max(effective);
        }
        if let Some(timers) = self.abilities.special_powers.present_mut() {
            timers.cooldowns.retain(|_, remaining| *remaining > 0.0);
        }
        // Also consider legacy single timer if still non-zero (older save residual).
        if self.abilities.special_powers.authored_special_power_timers.is_empty() && self.abilities.special_powers.cooldowns.is_empty()
            && self.abilities.powers.special_power_cooldown_remaining > max_rem {
            max_rem = self.abilities.powers.special_power_cooldown_remaining;
        }
        self.abilities.powers.special_power_cooldown_remaining = max_rem;
        self.abilities.powers.special_power_ready = max_rem <= 0.0;
        if self.status.under_construction && self.abilities.powers.special_power_ready {
            self.abilities.powers.eva_superweapon_ready_pending = true;
        }
    }

    pub fn apply_upgrade_tag(&mut self, upgrade: &str) {
        if upgrade.is_empty() {
            return;
        }
        if self.armament.upgrades.applied_upgrades.insert(upgrade.to_string()) {
            // Admitted templates govern XP scalars via ExperienceScalarUpgrade
            // in the ordered mux; only unadmitted non-structure templates use
            // the legacy Upgrade_AmericaAdvancedTraining name peel.
            if self.get_template().draw.receiving_client_template.is_none()
                && !self.is_kind_of(KindOf::Structure)
                && let Some(add) =
                    crate::game_logic::host_unit_training::add_xp_scalar_for_upgrade(upgrade)
            {
                self.add_experience_scalar(add);
            }
        }
    }

    /// C++ Object::removeUpgrade.
    pub fn remove_upgrade_tag(&mut self, upgrade: &str) -> bool {
        self.armament.upgrades.applied_upgrades.remove(upgrade)
    }

    pub fn has_upgrade_tag(&self, upgrade: &str) -> bool {
        self.armament.upgrades.applied_upgrades.contains(upgrade)
    }

    /// C++ Object::hasUpgrade for a completed OBJECT-scoped upgrade tag.
    pub fn has_object_upgrade_complete(&self, upgrade: &str) -> bool {
        self.armament.upgrades.completed_object_upgrades
            .iter()
            .any(|name| name.eq_ignore_ascii_case(upgrade))
    }

    /// C++ Object::affectedByUpgrade residual for host objects (no leftover modules).
    /// Leftover UpgradeMux::wouldUpgrade already matches; drone ObjectCreationUpgrade
    /// ConflictsWith is the live name residual (one Scout/Battle/Hellfire per vehicle).
    pub fn affected_by_object_upgrade(&self, upgrade: &str) -> bool {
        crate::game_logic::host_slave_drones::slave_drone_affected_by_upgrade(
            upgrade,
            self.armament.upgrades.applied_upgrades.iter().map(String::as_str),
        )
    }

    /// C++ ProductionUpdate::queueUpgrade OBJECT: hasUpgrade || !affectedByUpgrade.
    pub fn refuses_object_upgrade(&self, upgrade: &str) -> bool {
        self.has_object_upgrade_complete(upgrade) || !self.affected_by_object_upgrade(upgrade)
    }

    /// Install C++ HighlanderBody.
    pub fn install_highlander_body(&mut self) {
        self.condition.damage.highlander_body = true;
    }

    /// Install C++ UpgradeDie.
    pub fn install_upgrade_die(&mut self, upgrade_to_remove: impl Into<String>) {
        self.life.death_effects.upgrade_die =
            Some(crate::game_logic::host_upgrade_die::HostUpgradeDieData::new(upgrade_to_remove));
    }

    pub fn set_target_location(
        &mut self,
        location: Option<Vec3>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if self.targeting.target_location != location && self.armament.firing.pre_attack_ready_at > 0.0 {
            self.armament.firing.pre_attack_target = None;
            self.armament.firing.pre_attack_ready_at = 0.0;
            self.clear_leech_range_mode_for_all_weapons();
            self.refresh_weapon_fire_status(frame as f32 / 30.0);
        }
        self.targeting.target_location = location;
        if location.is_some() {
            self.targeting.target = None;
            self.set_ai_state(AIState::Attacking, frame, audio);
            self.status.attacking = true;
        } else {
            self.set_status_force_attack(false);
        }
    }

    pub fn set_force_attack(&mut self, force: bool) {
        self.set_status_force_attack(force);
    }

    pub fn stop(&mut self, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        // A held move must not resume after Stop. pending_move is not a
        // locomotor goal, so stop_moving does not clear it.
        self.motion.navigation.pending_move = None;
        self.stop_moving(audio);
        self.stop_attack(audio);
    }

    pub fn set_guard_position(
        &mut self,
        position: Option<Vec3>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if let Some(position) = position {
            self.unit_ai_runtime.set_raw_guard_position(Some(position));
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::Location);
            self.set_ai_state(AIState::GuardingArea, frame, audio);
        } else {
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::None);
        }
    }

    pub fn set_guard_mode(&mut self, mode: GuardMode) {
        self.orders.guard_mode = mode;
    }

    pub fn set_guard_target(
        &mut self,
        target: Option<ObjectId>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if let Some(target) = target {
            self.unit_ai_runtime.set_raw_guard_target(Some(target));
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::Object);
            self.set_ai_state(AIState::GuardingObject, frame, audio);
        } else {
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::None);
        }
    }

    /// Drop AIGuard inner/outer/aggressor chase exits (player order or return).
    pub fn clear_guard_chase(&mut self) {
        self.unit_ai_runtime.clear_guard_chase();
    }

    /// C++ AIUpdateInterface::notifyCrate.
    pub fn notify_crate(&mut self, crate_id: ObjectId) {
        self.orders.crate_created = Some(crate_id);
    }

    /// C++ AIUpdateInterface::checkForCrateToPickup.
    ///
    /// Saves id, clears marker (C++ clears before lookup — host saves first so
    /// the crate can actually be found), returns crate id if still pending.
    pub fn check_for_crate_to_pickup(&mut self) -> Option<ObjectId> {
        let id = self.orders.crate_created.take()?;
        Some(id)
    }

    pub fn begin_guard_retaliate(
        &mut self,
        victim: ObjectId,
        anchor: Option<glam::Vec3>,
        max_shots: Option<i32>,
        frame: u32,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if !self.is_alive() || self.status.destroyed {
            return;
        }
        if self.is_kind_of(KindOf::Immobile) || self.is_kind_of(KindOf::Structure) {
            return;
        }
        let anchor_pos = anchor.unwrap_or_else(|| self.get_position());
        self.set_guard_retaliate_victim(Some(victim));

        self.set_guard_retaliate_anchor(Some(anchor_pos));
        self.targeting.target = Some(victim);
        self.targeting.target_location = None;
        self.set_ai_state(AIState::GuardRetaliating, frame, audio);
        // C++ AttackAggressor onEnter: chase timer + radius/owner leash.
        // Give-up frame is stamped on the first GuardRetaliate tick (needs GameLogic.frame).
        self.set_guard_chase_phase(crate::game_logic::GUARD_CHASE_PHASE_RETALIATE);
        self.set_guard_chase_give_up_frame(None);
        // C++ JetAIUpdate::aiDoCommand GUARD_RETALIATE sets
        // ALLOW_INTERRUPT_AND_RESUME_OF_CUR_STATE_FOR_RELOAD.
        self.mark_jet_command_for_reload_interrupt(true);
        self.status.attacking = true;
        // AIUpdate.cpp:3450-3454: install maxShotsToFire after setState
        // (AttackState::onEnter resets it). `None` is the C++
        // NO_MAX_SHOTS_LIMIT caller (ActiveBody.cpp:696), not "keep stale".
        self.armament.firing.max_shots_to_fire = max_shots.unwrap_or(-1);
        attack_events.record(self.id, victim);
    }

    /// Clear GuardRetaliate data and report the C++ state-machine successor.
    /// The World applies the returned transition after this Object borrow ends.
    pub(crate) fn end_guard_retaliate_state(&mut self) -> AIState {
        self.set_guard_retaliate_victim(None);
        self.set_guard_retaliate_anchor(None);
        self.clear_guard_chase();
        self.unit_ai_runtime.exit_guard_target_type();
        self.targeting.target = None;
        self.status.attacking = false;
        // AIStates.cpp defines AI_GUARD_RETALIATE's success and failure
        // successors as AI_IDLE; it does not resume a previous guard root.
        AIState::Idle
    }

    /// Clear GuardRetaliate payload only. Its World state-machine caller owns
    /// the successor transition at the same update phase.
    pub fn end_guard_retaliate(&mut self, _audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.end_guard_retaliate_state();
    }

    /// Tick GuardRetaliate: drop when victim gone; return toward anchor if far.
    ///
    /// C++ AIGuardRetaliate RETURN stays inside the machine until idle finds
    /// nothing. Do not `move_to` (that flips to Moving and abandons Guard).
    pub(crate) fn tick_guard_retaliate(
        &mut self,
        victim_alive: bool,
        victim_pos: Option<glam::Vec3>,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
    ) -> Option<AIState> {
        if !matches!(self.ai_state(), AIState::GuardRetaliating) {
            return None;
        }
        if !victim_alive || self.guard_retaliate_victim().is_none() {
            if let Some(anchor) = self.guard_retaliate_anchor() {
                let us = self.get_position();
                let dx = us.x - anchor.x;
                let dz = us.z - anchor.z;
                // CLOSE_ENOUGH = 25
                if dx * dx + dz * dz > 25.0 * 25.0 && self.can_move() {
                    self.movement.target_position = Some(anchor);
                    self.set_status_moving(true);
                    self.targeting.target = None;
                    self.status.attacking = false;
                    movement_events.record(self.id, Some([anchor.x, anchor.y, anchor.z]));
                    return None;
                }
            }
            return Some(self.end_guard_retaliate_state());
        }
        // Keep target locked on victim.
        if let Some(vid) = self.guard_retaliate_victim()
            && self.targeting.target != Some(vid)
        {
            self.targeting.target = Some(vid);
            self.status.attacking = true;
        }
        let _ = victim_pos;
        None
    }

    pub fn can_repair(&self) -> bool {
        // C++ ActionManager::canRepairObject: only KINDOF_DOZER can repair.
        self.can_move() && self.is_kind_of(KindOf::Dozer)
    }

    pub fn can_construct(&self) -> bool {
        // C++ ActionManager::canResumeConstructionOf: only KINDOF_DOZER.
        self.can_move() && self.is_kind_of(KindOf::Dozer)
    }

}
