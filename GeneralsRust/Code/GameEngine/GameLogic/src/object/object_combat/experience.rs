//! Kill scoring, veterancy promotion/demotion, and experience tracker methods for [`Object`].

use super::*;

impl Object {
    // Experience and veterancy
    /// Score a kill for this object (called when this object kills another)
    /// C++ Reference: Object.cpp lines 2896-2948 (scoreTheKill)
    ///
    /// This method handles:
    /// - Score tracking for both killer and victim players
    /// - Skill points and bounty rewards
    /// - Experience point gains
    /// - No experience for killing objects under construction
    ///
    /// # Arguments
    /// * `victim` - The object that was killed by this object
    pub fn score_the_kill(&mut self, victim: &Object) {
        // Do stuff that has nothing to do with experience points here, like tell our Player we killed something
        // Multiplayer score hook location?

        // Get victim's controlling player
        // if the other player is not a playable side (i.e. they are civilian, observer, whatever)
        // we shouldn't count the kill.
        if !victim
            .with_controlling_player(|g| g.is_playable_side())
            .unwrap_or(false)
        {
            return;
        }

        // Ignore kills on GUI-ignored objects
        if victim.is_kind_of(KindOf::IgnoredInGui) {
            return;
        }

        // Record object lost for victim's player
        victim.with_controlling_player_mut(|guard| {
            guard.get_score_keeper_mut().add_object_lost_obj(victim);
        });

        // Check relationship - only score kills on enemies
        let relationship = self.relationship_to(victim);
        if relationship != Relationship::Enemies {
            return;
        }

        // Don't count kills that I do on my own buildings or units, cause that's just silly.
        if let Some(controller_idx) = self.with_controlling_player(|g| g.get_player_index()) {
            if let Some(victim_idx) = victim.with_controlling_player(|g| g.get_player_index()) {
                if controller_idx == victim_idx {
                    return;
                }
            }
        }

        // Record kill for controlling player
        self.with_controlling_player_rank_capped_mut(|guard, rank_level_limit| {
            guard
                .get_score_keeper_mut()
                .add_object_destroyed_obj(victim);
            guard.add_skill_points_for_kill_obj(self, victim, rank_level_limit);
            guard.do_bounty_for_kill_obj(self, victim);
        });

        // C++: no XP for objects under construction. Route the award through
        // this borrowed Object so every sink uses its own template and effects.
        if !victim.test_status(ObjectStatusTypes::UnderConstruction) {
            let victim_level = victim.get_veterancy_level() as usize;
            let experience_value = victim.get_template().get_experience_value(victim_level);
            self.add_experience_points_with_side_effects(experience_value, true);
        }
    }

    /// C++ Object::scoreTheKill when killer and victim are the same object.
    /// The playable/non-ignored victim loss is recorded before the relationship
    /// check; self-relationship means no killer rewards are issued.
    pub(crate) fn score_self_kill(&mut self) {
        if !self
            .with_controlling_player(|player| player.is_playable_side())
            .unwrap_or(false)
            || self.is_kind_of(KindOf::IgnoredInGui)
        {
            return;
        }
        self.with_controlling_player_mut(|player| {
            player.get_score_keeper_mut().add_object_lost_obj(self);
        });
    }

    pub fn on_veterancy_level_changed(
        &mut self,
        old_level: VeterancyLevel,
        new_level: VeterancyLevel,
        provide_feedback: bool,
    ) {
        // Update upgrade modules (C++ Object.cpp line 3013)
        self.update_upgrade_modules_from_player();

        // Find and apply veterancy upgrade (C++ lines 3014-3016)
        let level_name = match new_level {
            VeterancyLevel::Regular => None,
            VeterancyLevel::Veteran => Some("VETERAN"),
            VeterancyLevel::Elite => Some("ELITE"),
            VeterancyLevel::Heroic => Some("HEROIC"),
        };
        if let Some(level_str) = level_name {
            if let Ok(center) = crate::upgrade::center::get_upgrade_center().read() {
                if let Some(upgrade) = center.find_veterancy_upgrade(level_str) {
                    self.give_upgrade(&upgrade);
                }
            }
        }

        // C++ ActiveBody::onVeterancyLevelChanged (ActiveBody.cpp:1393-1439):
        // only the promotion sound is gated by provideFeedback; the selected
        // (or contained-in-selected) markUIDirty runs on every promotion.
        if new_level > old_level {
            if provide_feedback {
                let mut sound = match new_level {
                    VeterancyLevel::Veteran => self.get_template().get_sound_promoted_veteran(),
                    VeterancyLevel::Elite => self.get_template().get_sound_promoted_elite(),
                    VeterancyLevel::Heroic => self.get_template().get_sound_promoted_hero(),
                    _ => game_engine::common::audio::AudioEventRts::default(),
                };
                sound.set_object_id(self.id as u32);
                if let Some(audio) = crate::helpers::TheAudio::of_object(self) {
                    audio.add_audio_event_for_owner(&sound, self);
                }
            }
            let __player_list_arc = crate::player::player_list();
            let selected = __player_list_arc
                .read()
                .ok()
                .and_then(|list| {
                    let index = list.get_local_player_index();
                    if index < 0 {
                        return None;
                    }
                    let services = crate::system::engine_stores::try_active_services()?;
                    let manager = crate::commands::selection::get_selection_manager_on(&services);
                    let manager = manager.read().ok()?;
                    let selection = manager.get_player_selection_ref(index)?;
                    Some(selection.get_selected_objects())
                })
                .unwrap_or_default();
            let container = self.get_contained_by();
            if selected.contains(&self.id)
                || (selected.len() == 1 && container.is_some_and(|id| selected.contains(&id)))
            {
                crate::control_bar::mark_ui_dirty_for(self);
            }
        }

        // Notify body module (C++ lines 3018-3020)
        if let Some(body) = &self.body {
            if let Ok(mut body_guard) = body.lock() {
                let _ =
                    body_guard.on_veterancy_level_changed(old_level, new_level, provide_feedback);
            }
        }
        self.sync_effectively_dead_from_body();

        // Determine if we should hide animation for stealth (C++ lines 3022-3029)
        let hide_animation_for_stealth = !self.is_locally_controlled()
            && self.test_status(ObjectStatusTypes::Stealthed)
            && !self.test_status(ObjectStatusTypes::Detected)
            && !self.test_status(ObjectStatusTypes::Disguised);

        // Plan to do animation if level went up
        let mut do_animation = !hide_animation_for_stealth
            && (new_level > old_level)
            && !self.is_kind_of(KindOf::IgnoredInGui);

        // Update weapon set flags and weapon bonus conditions based on veterancy level
        match new_level {
            VeterancyLevel::Regular => {
                self.clear_weapon_set_flag(WeaponSetType::Veteran);
                self.clear_weapon_set_flag(WeaponSetType::Elite);
                self.clear_weapon_set_flag(WeaponSetType::Hero);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Elite);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Hero);
                do_animation = false; // Not if somehow up to Regular
            }
            VeterancyLevel::Veteran => {
                self.set_weapon_set_flag(WeaponSetType::Veteran);
                self.clear_weapon_set_flag(WeaponSetType::Elite);
                self.clear_weapon_set_flag(WeaponSetType::Hero);
                self.set_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Elite);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Hero);
            }
            VeterancyLevel::Elite => {
                self.clear_weapon_set_flag(WeaponSetType::Veteran);
                self.set_weapon_set_flag(WeaponSetType::Elite);
                self.clear_weapon_set_flag(WeaponSetType::Hero);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
                self.set_weapon_bonus_condition(WeaponBonusConditionType::Elite);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Hero);
            }
            VeterancyLevel::Heroic => {
                self.clear_weapon_set_flag(WeaponSetType::Veteran);
                self.clear_weapon_set_flag(WeaponSetType::Elite);
                self.set_weapon_set_flag(WeaponSetType::Hero);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
                self.clear_weapon_bonus_condition(WeaponBonusConditionType::Elite);
                self.set_weapon_bonus_condition(WeaponBonusConditionType::Hero);
            }
        }

        // C++ Object::onVeterancyLevelChanged: animation + unitPromoted only when
        // doAnimation && TheGameLogic->getDrawIconUI() && provideFeedback.
        if do_animation && crate::helpers::TheGameLogic::get_draw_icon_ui() && provide_feedback {
            let pos = *self.get_position();
            let pos_with_offset = Coord3D::new(
                pos.x + self.health_box_offset.x,
                pos.y + self.health_box_offset.y,
                pos.z + self.health_box_offset.z,
            );

            if let Some(data) = game_engine::common::ini::get_global_data() {
                let data = data.read();
                if !data.level_gain_animation_name.is_empty()
                    && game_engine::common::ini::get_anim2d_collection().is_some()
                {
                    crate::helpers::TheInGameUI::add_world_animation(
                        self.owning_world_services().as_deref(),
                        &data.level_gain_animation_name,
                        &pos_with_offset,
                        true,
                        data.level_gain_animation_display_time_in_seconds,
                        data.level_gain_animation_z_rise_per_second,
                    );
                }
            }

            if let Some(audio) = crate::helpers::TheAudio::of_object(self) {
                let mut sound = audio
                    .misc_audio()
                    .unit_promoted
                    .clone();
                sound.set_object_id(self.id as u32);
                audio.add_audio_event_for_owner(&sound, self);
            }
        }

        // Fire veterancy event
        self.fire_veterancy_event(old_level, new_level);

        log::debug!(
            "Object {} veterancy changed from {:?} to {:?}",
            self.id,
            old_level,
            new_level
        );
    }

    /// Run `f` with shared access to this object's experience tracker.
    ///
    /// Returns `None` when the object has no tracker. Replaces the former
    /// Arc-cloning `get_experience_tracker`, so no caller can retain a
    /// lockable handle to per-object state.
    pub fn with_experience_tracker<R>(&self, f: impl FnOnce(&ExperienceTracker) -> R) -> Option<R> {
        self.experience_tracker.as_deref().map(f)
    }

    /// Run `f` with exclusive access to this object's experience tracker.
    pub fn with_experience_tracker_mut<R>(
        &mut self,
        f: impl FnOnce(&mut ExperienceTracker) -> R,
    ) -> Option<R> {
        self.experience_tracker.as_deref_mut().map(f)
    }

    pub fn get_veterancy_level(&self) -> VeterancyLevel {
        if let Some(tracker) = &self.experience_tracker {
            return tracker.get_veterancy_level();
        }
        VeterancyLevel::Regular
    }

    /// C++ ExperienceTracker mutators fire `Object::onVeterancyLevelChanged`
    /// internally on every actual level change (ExperienceTracker.cpp:82-95 and
    /// :158-164; Object.h:213 `provideFeedback = TRUE` gates only the promotion
    /// anim + UnitPromoted sound — weapon-set flags, veterancy upgrade, body
    /// notify/healthBonus/armor always run, ActiveBody.cpp:1388-1477). The Rust
    /// tracker is split from side effects, so explicit level-set call sites must
    /// forward the promotion to keep the C++ fan-out.
    ///
    /// C++ parity for `ExperienceTracker::setVeterancyLevel` (explicit setting;
    /// ignores IsTrainable). Returns true when the level actually changed.
    pub fn set_veterancy_level_with_side_effects(
        &mut self,
        new_level: VeterancyLevel,
        provide_feedback: bool,
    ) -> bool {
        let required: [i32; 4] =
            std::array::from_fn(|level| self.get_template().get_experience_required(level));
        let old_level = self
            .with_experience_tracker_mut(|tracker| {
                tracker.set_veterancy_level_with_requirements(new_level, &required)
            })
            .flatten();
        let Some(old_level) = old_level else {
            return false;
        };
        let current_level = self.get_veterancy_level();
        self.on_veterancy_level_changed(old_level, current_level, provide_feedback);
        true
    }

    /// C++ parity for `ExperienceTracker::setExperienceAndLevel` — demoting to
    /// Regular still fires `onVeterancyLevelChanged` (ExperienceTracker.cpp:169-207).
    pub fn set_experience_and_level_with_side_effects(
        &mut self,
        experience: i32,
        provide_feedback: bool,
    ) -> bool {
        let Some(experience_sink) =
            self.with_experience_tracker(|tracker| tracker.get_experience_sink())
        else {
            return false;
        };

        // C++ reads IsTrainable and ExperienceRequired from this Object's
        // template. Looking the owner up through ExperienceTracker while this
        // Object is write-locked would fail that self-read and silently skip
        // the reset. Resolve the owned facts directly, as addExperience does.
        let (trainable, experience_required) = {
            let template = self.get_template();
            (
                template.is_trainable(),
                [
                    template.get_experience_required(0),
                    template.get_experience_required(1),
                    template.get_experience_required(2),
                    template.get_experience_required(3),
                ],
            )
        };

        // C++ forwards the call to the sink Object's tracker. Route through
        // that Object so its own template thresholds and level-change effects
        // are used; never apply the sink's returned transition to this source.
        // Self/reciprocal sink edges have no supported CPP fixture (infinite
        // recurse); reject them before acquiring another Object write while
        // this source already holds write ownership (hq-lp5xr.1).
        if experience_sink != ExperienceTracker::INVALID_ID {
            if experience_sink == self.id {
                return false;
            }
            if let Some(sink) = crate::helpers::TheGameLogic::find_object_by_id(experience_sink) {
                if let Ok(sink_read) = sink.read() {
                    let reciprocal = sink_read
                        .with_experience_tracker(|tracker| tracker.get_experience_sink())
                        .is_some_and(|peer| peer == self.id);
                    if reciprocal {
                        return false;
                    }
                }
                let Ok(mut sink_guard) = sink.write() else {
                    return false;
                };
                return sink_guard
                    .set_experience_and_level_with_side_effects(experience, provide_feedback);
            }
            // C++ falls through to this Object's own trainability/reset path
            // if the configured sink ID no longer resolves to a live Object.
        }

        if !trainable {
            return false;
        }

        let old_level = self
            .with_experience_tracker_mut(|tracker_guard| {
                tracker_guard
                    .set_experience_and_level_already_accepted(experience, &experience_required)
            })
            .flatten();
        let Some(old_level) = old_level else {
            return false;
        };
        let current_level = self.get_veterancy_level();
        self.on_veterancy_level_changed(old_level, current_level, provide_feedback);
        true
    }

    /// C++ parity for `ExperienceTracker::addExperiencePoints`:
    /// `canScaleForBonus` defaults TRUE (ExperienceTracker.h:32) and promotion
    /// fires `onVeterancyLevelChanged` (ExperienceTracker.cpp:158-164).
    pub fn add_experience_points_with_side_effects(
        &mut self,
        experience_gain: i32,
        can_scale_for_bonus: bool,
    ) -> bool {
        let Some((sink_id, scalar)) = self.with_experience_tracker(|tracker| {
            (
                tracker.get_experience_sink(),
                tracker.get_experience_scalar(),
            )
        }) else {
            return false;
        };
        if sink_id != ExperienceTracker::INVALID_ID {
            if sink_id == self.id {
                // Self-sink is an unsupported cycle; do not re-enter this write lock.
                return false;
            }
            if let Some(sink) = crate::helpers::TheGameLogic::find_object_by_id(sink_id) {
                if let Ok(sink_read) = sink.read() {
                    let reciprocal = sink_read
                        .with_experience_tracker(|tracker| tracker.get_experience_sink())
                        .is_some_and(|peer| peer == self.id);
                    if reciprocal {
                        return false;
                    }
                }
                if let Ok(mut sink) = sink.write() {
                    // C++ scales the source unconditionally, even when the
                    // sink's optional bonus scaling is disabled.
                    sink.add_experience_points_with_side_effects(
                        (experience_gain as f32 * scalar) as i32,
                        can_scale_for_bonus,
                    );
                }
                return false; // Only the sink's level can change.
            }
        }
        // C++ checks source trainability after an absent sink, not before
        // forwarding. An untrainable projectile may forward but may not keep XP.
        if !self.get_template().is_trainable() {
            return false;
        }
        let required: [i32; 4] =
            std::array::from_fn(|level| self.get_template().get_experience_required(level));
        let old_level = self
            .with_experience_tracker_mut(|tracker| {
                tracker.add_experience_points_after_trainable_check(
                    experience_gain,
                    can_scale_for_bonus,
                    &required,
                )
            })
            .flatten();
        let Some(old_level) = old_level else {
            return false;
        };
        self.on_veterancy_level_changed(old_level, self.get_veterancy_level(), true);
        true
    }

    /// C++ `gainExpForLevel`: calculate the award from this owner's template,
    /// then perform the ordinary XP operation, including sink routing.
    /// Returns whether a higher requested level exists, even if XP is rejected.
    pub fn gain_exp_for_level_with_side_effects(
        &mut self,
        levels_to_gain: i32,
        can_scale_for_bonus: bool,
    ) -> bool {
        let Some((level, experience)) = self.with_experience_tracker(|tracker| {
            (
                tracker.get_veterancy_level() as i32,
                tracker.get_current_experience(),
            )
        }) else {
            return false;
        };
        if levels_to_gain <= 0 || level == VeterancyLevel::Heroic as i32 {
            return false;
        }
        let target = level
            .saturating_add(levels_to_gain)
            .min(VeterancyLevel::Heroic as i32);
        let needed = self.get_template().get_experience_required(target as usize) - experience;
        self.add_experience_points_with_side_effects(needed, can_scale_for_bonus);
        true
    }
}
