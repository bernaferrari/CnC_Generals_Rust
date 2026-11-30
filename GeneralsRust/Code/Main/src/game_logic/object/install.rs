use super::*;
use crate::game_logic::thing::AuthoredCrateCollide;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::game_logic) enum TimedDisable {
    Emp,
    Hacked,
    Held,
    Paralyzed,
    Unmanned,
    Underpowered,
    Awestruck,
    Brainwashed,
    ScriptDisabled,
    ScriptUnderpowered,
}

/// The script bit and the propagated disabled mask are distinct in C++.
#[derive(Clone, Copy)]
pub(crate) enum ScriptDisable {
    Disabled,
    Underpowered,
}

impl ScriptDisable {
    pub(in crate::game_logic) fn effect(self) -> TimedDisable {
        match self {
            Self::Disabled => TimedDisable::ScriptDisabled,
            Self::Underpowered => TimedDisable::ScriptUnderpowered,
        }
    }

    pub(in crate::game_logic) fn flag_mut(self, status: &mut ObjectStatus) -> &mut bool {
        match self {
            Self::Disabled => &mut status.script_status_disabled,
            Self::Underpowered => &mut status.script_status_underpowered,
        }
    }
}

impl TimedDisable {
    pub(in crate::game_logic) fn is_power_style(self) -> bool {
        matches!(self, Self::Emp | Self::Hacked | Self::Underpowered)
    }

    fn state_mut(self, status: &mut ObjectStatus) -> (&mut bool, Option<&mut u32>) {
        let (active, deadline) = match self {
            Self::Emp => (
                &mut status.disabled_emp,
                &mut status.disabled_emp_until_frame,
            ),
            Self::Hacked => (
                &mut status.disabled_hacked,
                &mut status.disabled_hacked_until_frame,
            ),
            Self::Held => (
                &mut status.disabled_held,
                &mut status.disabled_held_until_frame,
            ),
            Self::Paralyzed => (
                &mut status.disabled_paralyzed,
                &mut status.disabled_paralyzed_until_frame,
            ),
            // The owned UNMANNED entry points use setDisabled (FOREVER).
            Self::Unmanned => return (&mut status.disabled_unmanned, None),
            Self::Underpowered => (
                &mut status.disabled_underpowered,
                &mut status.disabled_underpowered_until_frame,
            ),
            Self::Awestruck => (
                &mut status.disabled_awestruck,
                &mut status.disabled_awestruck_until_frame,
            ),
            Self::Brainwashed => (
                &mut status.disabled_brainwashed,
                &mut status.disabled_brainwashed_until_frame,
            ),
            Self::ScriptDisabled => (
                &mut status.disabled_script_disabled,
                &mut status.disabled_script_disabled_until_frame,
            ),
            Self::ScriptUnderpowered => (
                &mut status.disabled_script_underpowered,
                &mut status.disabled_script_underpowered_until_frame,
            ),
        };
        (active, Some(deadline))
    }
}

impl Object {
    pub(crate) fn is_power_style_disabled(&self) -> bool {
        self.status.disabled_underpowered
            || self.status.disabled_emp
            || self.status.disabled_subdued
            || self.status.disabled_hacked
    }

    /// C++ `Object::getTemplate` / `Thing::getTemplate`.
    pub fn get_template(&self) -> &crate::game_logic::ThingTemplate {
        &self.thing.template
    }

    /// Live active RemoteDemoCharge bond to its planter, read from `mine_data`
    /// — the placement bond, not the generic producer field.
    pub(crate) fn remote_charge_planter(&self) -> Option<ObjectId> {
        let data = self.mine_data.as_ref()?;
        if data.kind == crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge
            && data.is_active()
            && self.is_alive()
        {
            data.producer_id
        } else {
            None
        }
    }

    pub(crate) fn authored_crate_collides(
        &self,
    ) -> Option<&std::sync::Arc<[AuthoredCrateCollide]>> {
        self.get_template()
            .receiving_client_template
            .as_ref()?
            .crate_collides()
    }

    /// C++ Object.cpp:2078-2088 / 2237-2247 Building/Vehicle Disabled/Reenabled.
    pub(crate) fn queue_power_disable_misc_audio(
        &self,
        becoming: bool,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        let token = if self.is_kind_of(crate::game_logic::KindOf::Structure) {
            if becoming {
                "BuildingDisabled"
            } else {
                "BuildingReenabled"
            }
        } else if self.is_kind_of(crate::game_logic::KindOf::Vehicle) {
            if becoming {
                "VehicleDisabled"
            } else {
                "VehicleReenabled"
            }
        } else {
            return;
        };
        let pos = self.get_position();
        health_events.record_disable_audio(self.id, [pos.x, pos.y, pos.z], token);
    }

    /// C++ Object.cpp:2062-2067 SplatterVehiclePilotsBrain on UNMANNED enter.
    pub(in crate::game_logic) fn queue_unmanned_splatter_audio(
        &self,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        if self.is_kind_of(crate::game_logic::KindOf::Drone) {
            return;
        }
        let pos = self.get_position();
        health_events.record_disable_audio(
            self.id,
            [pos.x, pos.y, pos.z],
            "SplatterVehiclePilotsBrain",
        );
    }

    /// Consume pending DAMAGE_DEPLOY assault signal (GameLogic combat path).
    pub fn take_pending_deploy_assault(&mut self) -> bool {
        let v = self.status.pending_deploy_assault;
        self.status.pending_deploy_assault = false;
        v
    }

    /// Consume pending DAMAGE_KILL_GARRISONED occupant kill count.
    pub fn take_pending_kill_garrisoned(&mut self) -> u32 {
        let v = self.status.pending_kill_garrisoned;
        self.status.pending_kill_garrisoned = 0;
        v
    }

    /// Consume GarrisonContain ReallyDamaged walk-out request.
    pub fn take_pending_garrison_really_damaged_eject(&mut self) -> bool {
        let v = self.status.pending_garrison_really_damaged_eject;
        self.status.pending_garrison_really_damaged_eject = false;
        v
    }

    /// Consume C++ `orderAllPassengersToIdle` edge from `onSubdualChange`.
    pub fn take_pending_subdual_passenger_idle(&mut self) -> bool {
        let v = self.status.pending_subdual_passenger_idle;
        self.status.pending_subdual_passenger_idle = false;
        v
    }

    /// Consume C++ IC `orderAllPassengersToHackInternet` un-subdual edge.
    pub fn take_pending_internet_center_resume_hack(&mut self) -> bool {
        let v = self.status.pending_internet_center_resume_hack;
        self.status.pending_internet_center_resume_hack = false;
        v
    }

    /// Weapon.cpp:601–608 estimates DISARM damage for these authored kinds.
    pub fn is_disarmable_mine(&self) -> bool {
        self.is_kind_of(KindOf::Mine)
            || self.is_kind_of(KindOf::BoobyTrap)
            || self.is_kind_of(KindOf::DemoTrap)
    }

    /// C++ LandMineInterface::disarm residual (safe clear, no splash).
    /// Regenerates pads stay at MIN_HEALTH rubble so AutoHeal can refill.
    pub fn disarm_mine_safe(&mut self) -> bool {
        if !self.is_disarmable_mine() || self.mine_data.as_ref().is_some_and(|mine| mine.detonated)
        {
            return false;
        }
        let keep_regen = self.mine_data.as_ref().is_some_and(|md| md.regenerates);
        if keep_regen {
            use crate::game_logic::host_enum_table_residual::rubble_model_bit;
            use crate::game_logic::host_mines::MINE_MIN_HEALTH;
            if let Some(md) = self.mine_data.as_mut() {
                let _ = md.disarm_regenerating_pad();
            }
            self.internal_change_health(MINE_MIN_HEALTH - self.health.current);
            self.model_condition_bits |= 1u128 << rubble_model_bit();
            self.set_status_masked(true);
            return false;
        }
        if let Some(md) = self.mine_data.as_mut() {
            md.detonated = true;
            md.proximity_enabled = false;
            md.detonate_at_frame = None;
        }
        self.internal_change_health(-self.health.current);
        self.status.destroyed = true;
        true
    }

    /// C++ ActiveBody::isSubdued residual (`currentSubdual >= maxHealth`).
    #[inline]
    pub fn is_subdued(&self) -> bool {
        generals_sim::object::body_damage::active_body_is_subdued(
            self.health.maximum,
            self.subdual_damage,
        )
    }

    /// C++ ActiveBody::canBeSubdued (`SubdualDamageCap > 0`).
    #[inline]
    pub fn can_be_subdued(&self) -> bool {
        generals_sim::object::body_damage::active_body_can_be_subdued(self.subdual_damage_cap)
    }

    /// C++ ActiveBody::internalAddSubdualDamage + onSubdualChange residual.
    pub fn apply_subdual_damage(
        &mut self,
        amount: f32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        let decision = generals_sim::object::body_damage::evaluate_subdual_damage(
            amount,
            generals_sim::object::body_damage::SubdualBodyFacts {
                subdual_damage_cap: self.subdual_damage_cap,
                current_subdual_damage: self.subdual_damage,
                maximum_health: self.health.maximum,
            },
        );
        let generals_sim::object::body_damage::SubdualDamageDecision::Apply(plan) = decision else {
            return;
        };
        self.subdual_damage = plan.new_subdual_damage;
        // Heal rate/amount come from INI module data (0 = no auto-heal).
        self.subdual_heal_countdown = self.subdual_heal_rate_frames;
        if plan.subdual_state_changed {
            self.set_disabled_subdued(plan.now_subdued, health_events, audio);
        } else if plan.now_subdued {
            self.set_disabled_subdued(true, health_events, audio);
        }
    }

    /// C++ SubdualDamageHelper::update residual heal step.
    pub fn tick_subdual_damage(
        &mut self,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if self.subdual_damage <= 0.0 {
            if self.status.disabled_subdued && !self.is_emp_disabled() {
                // Keep subdued clear if no other disable source.
                // Only clear subdual-driven disable when subdual healed out.
            }
            return;
        }
        if self.subdual_heal_rate_frames == 0 || self.subdual_heal_amount <= 0.0 {
            return;
        }
        if self.subdual_heal_countdown > 0 {
            self.subdual_heal_countdown -= 1;
            return;
        }
        let was = self.is_subdued();
        self.subdual_damage = (self.subdual_damage - self.subdual_heal_amount).max(0.0);
        self.subdual_heal_countdown = self.subdual_heal_rate_frames;
        let now = self.is_subdued();
        if was && !now {
            self.set_disabled_subdued(false, health_events, audio);
        }
    }

    /// C++ ActiveBody::onSubdualChange → ProjectileUpdateInterface::projectileNowJammed.
    /// DumbProjectileBehavior is empty; MissileAIUpdate scatters and loses lock.
    pub(crate) fn projectile_now_jammed(&mut self) {
        use crate::game_logic::host_ecm_jam::{
            ecm_missile_scatter_offset_with, is_dumb_projectile_shell_name,
            is_ecm_jam_projectile_flags,
        };
        if self.ecm_missile_jammed {
            return;
        }
        let proj = self.is_kind_of(KindOf::Projectile);
        if !is_ecm_jam_projectile_flags(proj, &self.template_name, false) {
            return;
        }
        if is_dumb_projectile_shell_name(&self.template_name)
            || self.fire_base_shell_projectile
            || self.technical_cannon_shell_projectile
        {
            return;
        }
        let pos = self.get_position();
        // Draws come from the world's scoped logic stream (GameLogicRandomValue).
        let (sx, sz) = ecm_missile_scatter_offset_with(
            game_engine::common::random_value::get_game_logic_random_value,
        );
        let new_aim = [pos.x + sx, 0.0, pos.z + sz];
        self.ecm_missile_jammed = true;
        if self.tomahawk_missile_aim.is_some() {
            self.tomahawk_missile_aim = Some(new_aim);
        }
    }

    pub fn set_disabled_subdued(
        &mut self,
        subdued: bool,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if subdued {
            let already_power = self.is_power_style_disabled();
            let becoming = !self.status.disabled_subdued;
            if !already_power {
                self.queue_power_disable_misc_audio(true, health_events);
            }
            self.set_status_disabled_subdued(true);
            // C++ orderAllPassengersToIdle residual: drop attack / move orders.
            self.status.attacking = false;
            self.set_status_force_attack(false);
            self.target = None;
            self.target_location = None;
            // Structures do not move; stop any residual production-related AI.
            if !self.is_kind_of(KindOf::Structure) {
                self.set_status_moving(false);
                self.stop_moving(audio);
            }
            // C++ ActiveBody::onSubdualChange: projectileNowJammed once on the
            // edge into subdued; non-projectile contain orderAllPassengersToIdle.
            if becoming && self.is_kind_of(KindOf::Projectile) {
                self.projectile_now_jammed();
            } else if becoming && !self.is_kind_of(KindOf::Projectile) {
                self.status.pending_subdual_passenger_idle = true;
            }
        } else {
            let was = self.status.disabled_subdued;
            if was
                && !(self.status.disabled_underpowered
                    || self.status.disabled_emp
                    || self.status.disabled_hacked)
            {
                self.queue_power_disable_misc_audio(false, health_events);
            }
            self.set_status_disabled_subdued(false);
            // C++ Patch 1.01: IC un-subdual → orderAllPassengersToHackInternet.
            if was
                && !self.is_kind_of(KindOf::Projectile)
                && self.is_kind_of(KindOf::FSInternetCenter)
            {
                self.status.pending_internet_center_resume_hack = true;
            }
        }
    }

    /// Apply kill-pilot residual: vehicle becomes unmanned (no HP change).
    /// Caller is responsible for team transfer (typically Neutral).
    /// Captures controller provenance for PilotFindVehicle/
    /// VeterancyCrateCollide same-player validation.
    pub fn apply_kill_pilot_unmanned(
        &mut self,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.apply_kill_pilot_unmanned_at_frame(health_events, audio, 0);
    }

    pub(crate) fn apply_kill_pilot_unmanned_at_frame(
        &mut self,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        frame: u32,
    ) {
        // Preserve original controller for same-player PartitionFilter residual.
        // Only snapshot on the edge into unmanned (refresh would overwrite Neutral).
        if !self.status.disabled_unmanned {
            self.status.unmanned_owner_team = Some(self.team);
            self.status.unmanned_owner_player_id = self.owner_player_id;
            self.queue_unmanned_splatter_audio(health_events);
        }
        self.set_status_disabled_unmanned(true);

        self.status.attacking = false;
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        self.target_location = None;
        self.set_status_force_attack(false);
        // C++ TheGameLogic->deselectObject(obj, PLAYERMASK_ALL, TRUE).
        self.deselect();
        // C++ Object.cpp:2145-2179 non-drone unmanned enter:
        // carbomb detonates elsewhere; else wipe XP and undo AutoHeal.
        if !self.is_kind_of(KindOf::Drone) && !self.authors_carbomb_weapon_set() {
            self.reset_unmanned_veterancy_and_healing(frame);
        }
    }

    pub(in crate::game_logic) fn reset_unmanned_veterancy_and_healing(&mut self, frame: u32) {
        self.set_rider_change_veterancy_level_at_frame(VeterancyLevel::Rookie, frame);
        if let Some(heal) = self.default_auto_heal.as_mut() {
            heal.undo_upgrade();
        }
    }

    /// Apply USA Pilot recrew residual onto this unmanned vehicle.
    ///
    /// Clears DISABLED_UNMANNED, transfers team to pilot team, merges pilot
    /// veterancy (retail VeterancyCrateCollide IsPilot + AddsOwnerVeterancy).
    /// Caller destroys the pilot infantry.
    pub fn apply_pilot_recrew(
        &mut self,
        pilot_team: Team,
        pilot_owner_player_id: Option<u32>,
        pilot_level: crate::game_logic::VeterancyLevel,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) -> bool {
        self.apply_pilot_recrew_with_partition_context(
            pilot_team,
            pilot_owner_player_id,
            pilot_level,
            ownership_events,
            audio,
            feedback,
            None,
            None,
            None,
        )
    }
    pub(crate) fn apply_pilot_recrew_with_veterancy_rules(
        &mut self,
        pilot_team: Team,
        pilot_owner_player_id: Option<u32>,
        pilot_level: crate::game_logic::VeterancyLevel,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        self.apply_pilot_recrew_with_partition_context(
            pilot_team,
            pilot_owner_player_id,
            pilot_level,
            ownership_events,
            audio,
            feedback,
            Some(partition),
            Some(health_bonus),
            locomotors,
        )
    }
    fn apply_pilot_recrew_with_partition_context(
        &mut self,
        pilot_team: Team,
        pilot_owner_player_id: Option<u32>,
        pilot_level: crate::game_logic::VeterancyLevel,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        self.require_partition_owner(partition.as_deref());
        use crate::game_logic::host_usa_pilot::{merged_recrew_veterancy, veterancy_rank};

        if !self.status.disabled_unmanned {
            return false;
        }
        self.set_status_disabled_unmanned(false);
        self.status.unmanned_owner_team = None;
        self.status.unmanned_owner_player_id = None;
        self.set_status_disabled_hacked(false);
        self.status.disabled_hacked_until_frame = 0;
        self.set_status_disabled_emp(false);
        self.status.disabled_emp_until_frame = 0;
        self.set_status_disabled_paralyzed(false);
        self.status.disabled_paralyzed_until_frame = 0;
        self.status.attacking = false;
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        self.target_location = None;
        self.set_status_force_attack(false);
        self.set_team_and_owner_with_partition_context(
            pilot_team,
            pilot_owner_player_id,
            ownership_events,
            partition.as_deref_mut(),
        );
        self.set_private_captured(true);

        let previous = self.experience.level;
        let merged = merged_recrew_veterancy(previous, pilot_level);
        let transferred = veterancy_rank(merged) > veterancy_rank(previous);
        if transferred {
            if let Some(health_bonus) = health_bonus {
                let _ = self.set_min_veterancy_level_with_health_bonus_table(
                    merged,
                    health_bonus,
                    audio,
                    feedback,
                    locomotors,
                );
            } else {
                let _ = self.set_min_veterancy_level_in(merged, audio, feedback, locomotors);
            }
        }
        transferred
    }

    /// Apply DISABLED_HACKED residual until `until_frame` (absolute host logic frame).
    /// C++ SpecialAbilityUpdate: setDisabledUntil(DISABLED_HACKED, now + EffectDuration).

    /// C++ Drawable::flashAsSelected residual (default white/house flash, decay 4).
    /// C++ OBJECT_STATUS_DEPLOYED residual.
    pub fn is_deployed(&self) -> bool {
        self.status.deployed
    }

    /// Toggle DeployStyle residual (artillery / missile humvee / etc.).
    pub fn set_deployed(&mut self, deployed: bool, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        // The installed object owns its deployed status.
        self.set_status_deployed(deployed);
        if deployed {
            // Deployed units typically stop locomoting residual.
            self.stop_moving(audio);
            self.set_status_moving(false);
        }
    }

    /// Install C++ DeployStyleAIUpdate from the exact Object INI module data
    /// retained on this object's template.  A vehicle-looking template with
    /// no authored DeployStyle behavior must remain an ordinary mobile unit.
    pub fn install_deploy_style_if_needed(&mut self) {
        if self.deploy_style.is_some() {
            return;
        }
        if let Some(metadata) = self.get_template().deploy_style_metadata.as_ref() {
            self.deploy_style = Some(
                crate::game_logic::host_deploy_style::HostDeployStyleData::from_metadata(metadata),
            );
        }
    }

    /// C++ TensileFormationUpdate install residual (AvalancheChunk peels).
    pub fn install_tensile_formation_if_needed(&mut self) {
        if self.tensile_formation.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_tensile_formation::HostTensileFormationData::for_template(
                &self.template_name,
            )
        {
            self.tensile_formation = Some(data);
        }
    }

    pub fn install_fire_spread_if_needed(&mut self) {
        if self.fire_spread.is_none() {
            self.fire_spread =
                crate::game_logic::host_fire_spread::HostFireSpreadData::from_authored(
                    self.get_template(),
                );
        }
    }

    /// C++ Object::setShroudRange residual (ActiveShroudUpgrade).
    pub fn set_shroud_range(&mut self, new_range: f32) {
        self.shroud_range =
            crate::game_logic::host_active_shroud_upgrade::apply_active_shroud_range(
                self.shroud_range,
                new_range,
            );
    }

    pub fn install_animation_steering_if_needed(&mut self) {
        if self.animation_steering.is_none() {
            self.animation_steering =
                crate::game_logic::host_animation_steering::HostAnimationSteeringData::from_authored(
                    self.get_template(),
                );
        }
    }

    pub fn install_float_update_if_needed(&mut self) {
        if self.float_update.is_some() {
            return;
        }
        if let Some(data) = crate::game_logic::host_float_update::HostFloatUpdateData::for_template(
            &self.template_name,
        ) {
            self.float_update = Some(data);
        }
    }

    pub fn install_prone_update_if_needed(&mut self) {
        if self.prone_update.is_some() {
            return;
        }
        if let Some(data) = crate::game_logic::host_prone_update::HostProneUpdateData::for_template(
            &self.template_name,
        ) {
            self.prone_update = Some(data);
        }
    }

    pub fn install_radius_decal_update_if_needed(&mut self) {
        if self.radius_decal_update.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateData::for_template(
                &self.template_name,
            )
        {
            self.radius_decal_update = Some(data);
        }
    }

    pub fn install_checkpoint_update_if_needed(&mut self) {
        if self.checkpoint_update.is_some() {
            return;
        }
        if let Some(mut data) =
            crate::game_logic::host_checkpoint_update::HostCheckpointUpdateData::for_template(
                &self.template_name,
                self.vision_range,
            )
        {
            data.vision_range = self.vision_range.max(data.vision_range);
            self.checkpoint_update = Some(data);
        }
    }

    pub fn install_spectre_gunship_deployment_if_needed(&mut self) {
        if self.spectre_gunship_deployment.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentData::for_template(
                &self.template_name,
            )
        {
            self.spectre_gunship_deployment = Some(data);
        }
    }

    pub fn install_spectre_gunship_update_if_needed(&mut self) {
        if self.spectre_gunship_update.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData::for_template(
                &self.template_name,
            )
        {
            self.spectre_gunship_update = Some(data);
        }
    }

    pub fn install_smart_bomb_target_homing_if_needed(&mut self) {
        if self.smart_bomb_target_homing.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingData::for_template(
                &self.template_name,
            )
        {
            self.smart_bomb_target_homing = Some(data);
        }
    }

    pub fn set_smart_bomb_target(&mut self, target: glam::Vec3) -> bool {
        self.install_smart_bomb_target_homing_if_needed();
        self.smart_bomb_target_homing
            .as_mut()
            .map(|h| h.set_target_position(target))
            .unwrap_or(false)
    }

    pub fn create_delivery_radius_decal(&mut self, pos: glam::Vec3, frame: u32) -> bool {
        let radius =
            crate::game_logic::host_radius_decal_update::default_delivery_decal_radius_for_template(
                &self.template_name,
            );
        self.create_delivery_radius_decal_with_radius(pos, frame, radius)
    }

    /// C++ DeliverPayloadAIUpdate::deliverPayload createRadiusDecal on the transport.
    /// Cargo-plane templates have no RadiusDecalUpdate module — force-install so the ring exists.
    pub fn create_delivery_radius_decal_with_radius(
        &mut self,
        pos: glam::Vec3,
        frame: u32,
        radius: f32,
    ) -> bool {
        self.create_delivery_radius_decal_with_player_view(pos, frame, radius, Default::default())
    }

    pub(crate) fn create_delivery_radius_decal_with_player_view(
        &mut self,
        pos: glam::Vec3,
        frame: u32,
        radius: f32,
        players: crate::game_logic::host_radius_decal_update::RadiusDecalPlayerView,
    ) -> bool {
        let (rd, tmpl, radius, owner, kill_when_idle) = self.prepare_delivery_radius_decal(radius);
        rd.create_radius_decal_with_player_view(tmpl, radius, pos, frame, owner, players);
        rd.set_kill_when_no_longer_attacking(kill_when_idle);
        !rd.delivery_decal.is_empty()
    }

    pub(crate) fn create_delivery_radius_decal_with_player_view_and_effects(
        &mut self,
        pos: glam::Vec3,
        frame: u32,
        radius: f32,
        players: crate::game_logic::host_radius_decal_update::RadiusDecalPlayerView,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let (rd, tmpl, radius, owner, kill_when_idle) = self.prepare_delivery_radius_decal(radius);
        rd.create_radius_decal_with_player_view_and_effects(
            tmpl, radius, pos, frame, owner, players, effects,
        );
        rd.set_kill_when_no_longer_attacking(kill_when_idle);
        !rd.delivery_decal.is_empty()
    }

    fn prepare_delivery_radius_decal(
        &mut self,
        radius: f32,
    ) -> (
        &mut crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateData,
        crate::game_logic::host_radius_decal_update::HostRadiusDecalTemplate,
        f32,
        Option<i32>,
        bool,
    ) {
        let radius = if radius > 0.0 {
            radius
        } else {
            crate::game_logic::host_radius_decal_update::default_delivery_decal_radius_for_template(
                &self.template_name,
            )
        };
        self.install_radius_decal_update_if_needed();
        let rd = self
            .radius_decal_update
            .get_or_insert_with(Default::default);
        let tmpl =
            crate::game_logic::host_radius_decal_update::default_delivery_decal_template_for_host(
                &self.template_name,
            );
        // DeliverPayloadAIUpdate keeps this until HeadOffMapState; AttackNugget
        // uses RadiusDecalUpdate's killWhenNoLongerAttacking rule.
        (
            rd,
            tmpl,
            radius.max(1.0),
            self.owner_player_id.map(|id| id as i32),
            self.anthrax_bomb_transport.is_none(),
        )
    }

    /// C++ HeadOffMapState::onEnter killDeliveryDecal.
    pub fn kill_delivery_radius_decal(&mut self) {
        if let Some(rd) = self.radius_decal_update.as_mut() {
            rd.kill_radius_decal();
        }
        self.status.attacking = false;
    }

    pub fn install_enemy_near_if_needed(&mut self) {
        if self.enemy_near.is_some() {
            return;
        }
        if let Some(data) = crate::game_logic::host_enemy_near::HostEnemyNearData::for_template(
            &self.template_name,
            self.vision_range,
        ) {
            self.enemy_near = Some(data);
        }
    }

    pub fn install_base_regenerate_if_needed(&mut self) {
        if self.base_regenerate.is_some() {
            return;
        }
        let is_structure = self.is_kind_of(crate::game_logic::KindOf::Structure);
        if let Some(data) =
            crate::game_logic::host_base_regenerate::HostBaseRegenerateData::for_structure_template(
                &self.template_name,
                is_structure,
            )
        {
            self.base_regenerate = Some(data);
        }
    }

    pub fn install_default_auto_heal_if_needed(&mut self) {
        if self.default_auto_heal.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_heal::HostDefaultAutoHealData::for_trainable_template(
                &self.template_name,
                self.is_trainable(),
            )
        {
            self.default_auto_heal = Some(data);
        }
    }

    pub fn notify_default_auto_heal_damage(&mut self, current_frame: u32) {
        if let Some(ah) = self.default_auto_heal.as_mut() {
            ah.on_damage(current_frame);
        }
    }

    pub fn notify_base_regenerate_damage(&mut self, current_frame: u32, is_healing: bool) {
        if let Some(br) = self.base_regenerate.as_mut() {
            br.on_damage(current_frame, is_healing);
        }
    }

    pub fn has_fire_spread(&self) -> bool {
        self.fire_spread.is_some()
    }

    pub fn try_ignite_fire_spread(&mut self, current_frame: u32) -> bool {
        self.try_ignite_fire_spread_with_body_fx(current_frame, &mut Object::standalone_body_fx)
    }

    pub(in crate::game_logic) fn try_ignite_fire_spread_with_body_fx(
        &mut self,
        current_frame: u32,
        body_fx: &mut crate::game_logic::object::BodyStateFxReceiver<'_>,
    ) -> bool {
        let can_ignite = self
            .fire_spread
            .as_ref()
            .is_some_and(|fire| fire.would_ignite());
        if !can_ignite {
            false
        } else {
            self.apply_flammable_ignite_visuals_with_body_fx(None, current_frame, body_fx);
            true
        }
    }

    pub fn has_tensile_formation(&self) -> bool {
        self.tensile_formation.is_some()
    }

    /// Health fraction for BODY_DAMAGED residual gate.
    pub fn health_fraction(&self) -> f32 {
        let max_h = if self.health.maximum > 0.0 {
            self.health.maximum
        } else {
            self.max_health.max(1.0)
        };
        (self.health.current / max_h).clamp(0.0, 1.0)
    }

    /// True when DeployStyle residual allows firing this frame.
    pub fn deploy_style_allows_fire(&self) -> bool {
        match self.deploy_style.as_ref() {
            None => true,
            Some(d) => d.is_ready_to_attack(),
        }
    }

    /// True when DeployStyle residual allows pathing this frame.
    pub fn deploy_style_allows_move(&self) -> bool {
        match self.deploy_style.as_ref() {
            None => true,
            Some(d) => d.is_ready_to_move(),
        }
    }

    /// Store the selected command button data before its receiving AI callback.
    /// C++ CommandButtonHuntUpdate::setCommandButton invokes aiIdle separately
    /// through the object's selected AIUpdate module.
    pub(crate) fn arm_command_button_hunt(
        &mut self,
        mode: crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode,
        current_frame: u32,
    ) {
        self.command_button_hunt = Some(
            crate::game_logic::host_command_button_hunt::HostCommandButtonHuntData::new(
                mode,
                current_frame,
            ),
        );
    }

    pub fn clear_command_button_hunt(&mut self) {
        if let Some(h) = self.command_button_hunt.as_mut() {
            h.clear();
        }
        self.command_button_hunt = None;
    }

    pub fn flash_as_selected(&mut self) {
        self.selection_flash_remaining =
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES;
        self.selection_flash_color = None;
    }

    /// C++ `Drawable::flashAsSelected(&color)` — explicit envelope RGB (already saturated).
    pub fn flash_as_selected_with_color(&mut self, color: [f32; 3]) {
        self.selection_flash_remaining =
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES;
        self.selection_flash_color = Some(color);
    }

    /// True while selection flash envelope residual is active.
    pub fn is_selection_flashing(&self) -> bool {
        self.selection_flash_remaining > 0
    }

    /// Tick selection flash residual once per logic frame.
    pub fn tick_selection_flash(&mut self) {
        self.selection_flash_remaining = self.selection_flash_remaining.saturating_sub(1);
        if self.selection_flash_remaining == 0 {
            self.selection_flash_color = None;
        }
    }

    #[cfg(test)]
    pub fn apply_disabled_hacked(
        &mut self,
        until_frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        let was_disabled = self.has_disabled_type();
        if !self.is_power_style_disabled() {
            self.queue_power_disable_misc_audio(true, health_events);
        }
        let changed = self.begin_timed_disable(TimedDisable::Hacked, until_frame, audio);
        if changed && !was_disabled {
            self.on_disabled_edge(true);
        }
    }

    /// Apply the local part of Object::setDisabledUntil. The caller delivers
    /// the aggregate disabled edge after dispatching any child disables.
    fn begin_timed_disable(
        &mut self,
        effect: TimedDisable,
        until_frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        let (active, deadline) = effect.state_mut(&mut self.status);
        let deadline = deadline.expect("the standalone timed setter needs a stored deadline");
        if *deadline == until_frame {
            return false;
        }
        *active = true;
        *deadline = until_frame;
        self.set_status_attacking(false);
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        self.target_location = None;
        self.set_status_force_attack(false);
        true
    }

    pub(in crate::game_logic) fn timed_disable_deadline(
        &self,
        effect: TimedDisable,
    ) -> Option<u32> {
        let (active, deadline) = match effect {
            TimedDisable::Emp => (
                self.status.disabled_emp,
                self.status.disabled_emp_until_frame,
            ),
            TimedDisable::Hacked => (
                self.status.disabled_hacked,
                self.status.disabled_hacked_until_frame,
            ),
            TimedDisable::Held => (self.status.disabled_held, self.held_disable_deadline()),
            TimedDisable::Paralyzed => (
                self.status.disabled_paralyzed,
                self.status.disabled_paralyzed_until_frame,
            ),
            TimedDisable::Unmanned => (
                self.status.disabled_unmanned,
                game_engine::common::game_common::FOREVER,
            ),
            TimedDisable::Underpowered => (
                self.status.disabled_underpowered,
                self.underpowered_disable_deadline(),
            ),
            TimedDisable::Awestruck => (
                self.status.disabled_awestruck,
                self.status.disabled_awestruck_until_frame,
            ),
            TimedDisable::Brainwashed => (
                self.status.disabled_brainwashed,
                self.status.disabled_brainwashed_until_frame,
            ),
            TimedDisable::ScriptDisabled => (
                self.status.disabled_script_disabled,
                self.script_disable_deadline(ScriptDisable::Disabled),
            ),
            TimedDisable::ScriptUnderpowered => (
                self.status.disabled_script_underpowered,
                self.script_disable_deadline(ScriptDisable::Underpowered),
            ),
        };
        active.then_some(deadline)
    }

    pub(in crate::game_logic) fn timed_disable_expires_at(
        &self,
        effect: TimedDisable,
        frame: u32,
    ) -> bool {
        self.timed_disable_deadline(effect).is_some_and(|deadline| {
            frame >= deadline
                && (deadline != 0
                    || matches!(effect, TimedDisable::Awestruck | TimedDisable::Brainwashed))
        })
    }

    pub(in crate::game_logic) fn queue_timed_disable_reenabled_audio(
        &self,
        effect: TimedDisable,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        let other_power_disable = (self.status.disabled_underpowered
            && effect != TimedDisable::Underpowered)
            || self.status.disabled_subdued
            || (self.status.disabled_emp && !matches!(effect, TimedDisable::Emp))
            || (self.status.disabled_hacked && !matches!(effect, TimedDisable::Hacked));
        if effect.is_power_style() && !other_power_disable {
            self.queue_power_disable_misc_audio(false, health_events);
        }
    }

    /// The owning world's clearDisabled checks other due flags before the
    /// recovery callback. Standalone object callers dispatch their local edge.
    pub(in crate::game_logic) fn clear_timed_disable_mask(&mut self, effect: TimedDisable) -> bool {
        let (active, deadline) = effect.state_mut(&mut self.status);
        if !*active {
            return false;
        }
        *active = false;
        if let Some(deadline) = deadline {
            *deadline = 0;
        }
        true
    }

    pub(crate) fn underpowered_disable_deadline(&self) -> u32 {
        use game_engine::common::game_common::{FOREVER, NEVER};
        let deadline = self.status.disabled_underpowered_until_frame;
        if deadline == NEVER && self.status.disabled_underpowered {
            return FOREVER;
        }
        deadline
    }

    pub(crate) fn script_disable_deadline(&self, flag: ScriptDisable) -> u32 {
        use game_engine::common::game_common::{FOREVER, NEVER};
        let (active, deadline) = match flag {
            ScriptDisable::Disabled => (
                self.status.disabled_script_disabled,
                self.status.disabled_script_disabled_until_frame,
            ),
            ScriptDisable::Underpowered => (
                self.status.disabled_script_underpowered,
                self.status.disabled_script_underpowered_until_frame,
            ),
        };
        if active && deadline == NEVER {
            FOREVER
        } else {
            deadline
        }
    }

    /// Object::setDisabledUntil updates the mask and module pause count
    /// before dispatching contained and spawned objects.
    pub(in crate::game_logic) fn begin_owned_timed_disable(
        &mut self,
        effect: TimedDisable,
        deadline: u32,
        frame: u32,
    ) -> bool {
        let (was_active, stored_deadline) = {
            let (active, deadline) = effect.state_mut(&mut self.status);
            (*active, deadline.map_or(0, |deadline| *deadline))
        };
        let stored_deadline = match effect {
            TimedDisable::Held => self.held_disable_deadline(),
            TimedDisable::Underpowered => self.underpowered_disable_deadline(),
            TimedDisable::ScriptDisabled => self.script_disable_deadline(ScriptDisable::Disabled),
            TimedDisable::ScriptUnderpowered => {
                self.script_disable_deadline(ScriptDisable::Underpowered)
            }
            TimedDisable::Unmanned => {
                use game_engine::common::game_common::{FOREVER, NEVER};
                debug_assert_eq!(deadline, FOREVER);
                if was_active {
                    FOREVER
                } else {
                    NEVER
                }
            }
            _ => stored_deadline,
        };
        if stored_deadline == deadline {
            return false;
        }
        if !was_active && effect != TimedDisable::Held {
            self.pause_authored_powers_for_disable(true);
        }
        let (active, stored_deadline) = effect.state_mut(&mut self.status);
        *active = frame < deadline;
        if let Some(stored_deadline) = stored_deadline {
            *stored_deadline = deadline;
        }
        true
    }

    pub(in crate::game_logic) fn pause_authored_powers_for_disable(&mut self, pause: bool) {
        for module in &self.thing.template.special_power_modules {
            let state = self
                .authored_special_power_timers
                .entry(module.source_index)
                .or_default();
            if pause {
                state.1 = state.1.saturating_add(1);
            } else {
                state.1 = state.1.saturating_sub(1);
            }
        }
    }

    fn clear_timed_disable(&mut self, effect: TimedDisable) {
        if self.clear_timed_disable_mask(effect) && !self.has_disabled_type() {
            self.on_disabled_edge(false);
        }
    }

    pub fn tick_disabled_hacked(
        &mut self,
        current_frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        if self.timed_disable_expires_at(TimedDisable::Hacked, current_frame) {
            self.queue_timed_disable_reenabled_audio(TimedDisable::Hacked, health_events);
            self.clear_timed_disable(TimedDisable::Hacked);
        }
    }

    /// Apply DISABLED_EMP residual until `until_frame` (absolute host logic frame).
    /// C++ Object::setDisabledUntil overwrites `m_disabledTillFrame[DISABLED_EMP]`;
    /// a later pulse does not max-extend a longer residual.
    pub fn apply_disabled_emp(
        &mut self,
        until_frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        let was_disabled = self.has_disabled_type();
        if !self.is_power_style_disabled() {
            self.queue_power_disable_misc_audio(true, health_events);
        }
        if self.begin_timed_disable(TimedDisable::Emp, until_frame, audio) && !was_disabled {
            self.on_disabled_edge(true);
        }
    }

    pub fn tick_disabled_emp(
        &mut self,
        current_frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        if self.timed_disable_expires_at(TimedDisable::Emp, current_frame) {
            self.queue_timed_disable_reenabled_audio(TimedDisable::Emp, health_events);
            self.clear_timed_disable(TimedDisable::Emp);
        }
    }

    /// C++ BattlePlanUpdate::paralyzeTroop sets an absolute deadline.
    pub fn apply_disabled_paralyzed(
        &mut self,
        until_frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        let was_disabled = self.has_disabled_type();
        if self.begin_timed_disable(TimedDisable::Paralyzed, until_frame, audio) && !was_disabled {
            self.on_disabled_edge(true);
        }
    }

    pub fn tick_disabled_paralyzed(&mut self, current_frame: u32) {
        if self.timed_disable_expires_at(TimedDisable::Paralyzed, current_frame) {
            self.clear_timed_disable(TimedDisable::Paralyzed);
        }
    }

    /// Object.cpp:3826–3854. Only a positive authored base invokes the
    /// Energy edge, even if another module has given this object a bonus.
    pub(in crate::game_logic) fn producer_energy_on_disabled_edge(&self) -> Option<i32> {
        self.get_template()
            .energy_production
            .filter(|&base| base > 0)
            .map(|_| self.power_provided)
            .filter(|&delta| delta != 0)
    }

    /// leftover `Object::on_disabled_edge` (object_upgrade.rs:278-319).
    /// Applied RadarUpgrade calls Player::removeRadar/addRadar. Disable does
    /// not turn Overcharge off; EnergyBonus is folded out of the live power
    /// scan while `is_disabled`.
    pub(crate) fn on_disabled_edge(&mut self, becoming_disabled: bool) {
        // Older compound setters also announce this edge after the canonical
        // status setter. Preserve one callback per actual aggregate transition.
        if self
            .pending_radar_disabled_edges
            .last()
            .is_some_and(|edge| edge.becoming_disabled == becoming_disabled)
        {
            return;
        }
        self.queue_radar_disabled_callback(becoming_disabled);
    }

    /// A dispatched Object::onDisabledEdge may repeat after a nested clear.
    pub(in crate::game_logic) fn queue_radar_disabled_callback(&mut self, becoming_disabled: bool) {
        if let Some(rules) = &self.thing.template.radar_upgrade_rules {
            for (module_index, rule) in rules.iter().enumerate().take(1) {
                if self
                    .radar_upgrade_executed
                    .get(module_index)
                    .copied()
                    .unwrap_or(false)
                {
                    self.radar_upgrade_contributors
                        .resize(rules.len(), Vec::new());
                    if let Some(owner) = self.owner_player_id {
                        let contributions = &mut self.radar_upgrade_contributors[module_index];
                        if becoming_disabled {
                            if let Some(position) = contributions.iter().position(|&id| id == owner)
                            {
                                contributions.remove(position);
                            }
                        } else {
                            contributions.push(owner);
                        }
                    }
                    self.pending_radar_disabled_edges.push(
                        crate::game_logic::host_radar::RadarDisabledEdge {
                            player_id: self.owner_player_id,
                            becoming_disabled,
                            disable_proof: rule.disable_proof,
                            module_index,
                        },
                    );
                }
            }
        }
        // Intentionally keep `overcharge_enabled`. C++ OverchargeBehavior
        // stays active and continues DAMAGE_PENALTY; Energy::adjustPower
        // only mutates the player's pool.
    }

    pub(crate) fn take_radar_disabled_edges(
        &mut self,
    ) -> Vec<crate::game_logic::host_radar::RadarDisabledEdge> {
        std::mem::take(&mut self.pending_radar_disabled_edges)
    }

    /// C++ goInvulnerable residual (OCL InvulnerableTime post-eject).
    pub fn is_eject_invulnerable(&self) -> bool {
        self.status.eject_invulnerable
    }

    /// Apply InvulnerableTime residual until `until_frame` (absolute host logic frame).
    /// Refresh extends the timer if a later expiry is provided.
    pub fn apply_eject_invulnerable_at(&mut self, until_frame: u32, now: u32) {
        self.set_status_eject_invulnerable(true);
        if until_frame > self.status.eject_invulnerable_until_frame {
            self.status.eject_invulnerable_until_frame = until_frame;
        }
        // C++ goInvulnerable uses defection helper without defector FX flash.
        let frames = until_frame.saturating_sub(now).max(1);
        self.begin_undetected_defection(
            now,
            frames.min(crate::game_logic::host_defection_helper::DEFECTION_DETECTION_TIME_MAX),
            false,
        );
    }

    /// Expire InvulnerableTime when the host frame passes the residual timer.
    /// Host residual: OCL_EjectPilotViaParachute parachuting state.
    pub fn is_parachuting(&self) -> bool {
        self.status.parachuting
    }

    /// Whether AmericaParachute residual chute is open (past OpenDist freefall).
    pub fn is_parachute_open(&self) -> bool {
        self.status.parachute_open
    }

    /// Begin air-eject parachute residual (elevated spawn + freefall → OpenDist → open).
    ///
    /// Applies C++ low-altitude open fudge: if height above ground < 2×OpenDist,
    /// fudge start height so the chute can still open.
    pub fn apply_eject_parachuting(&mut self) {
        use crate::game_logic::host_usa_pilot::fudge_parachute_start_height;
        let start_y = self.get_position().y;
        let ground_y = 0.0; // host residual ground plane
        let fudged = fudge_parachute_start_height(start_y, ground_y);
        self.set_status_parachuting(true);
        self.status.airborne_target = true;
        self.set_status_parachute_open(false);
        self.status.parachute_start_height = fudged;
        // Freefall residual: pitch/roll rates seed only when chute opens.
        self.status.parachute_pitch = 0.0;
        self.status.parachute_roll = 0.0;
        self.status.parachute_pitch_rate = 0.0;
        self.status.parachute_roll_rate = 0.0;
    }

    /// Begin AmericaCrateParachute residual for cargo crate payload.
    ///
    /// Uses crate OpenDist **12.5** low-altitude fudge (not pilot OpenDist 100).
    /// Fail-closed: not full PutInContainer AmericaCrateParachute Object.
    pub fn apply_crate_parachuting(&mut self) {
        use crate::game_logic::host_deliver_payload::fudge_crate_parachute_start_height;
        let start_y = self.get_position().y;
        let ground_y = 0.0;
        let fudged = fudge_crate_parachute_start_height(start_y, ground_y);
        self.set_status_parachuting(true);
        self.status.airborne_target = true;
        self.set_status_parachute_open(false);
        self.status.parachute_start_height = fudged;
        self.status.parachute_pitch = 0.0;
        self.status.parachute_roll = 0.0;
        self.status.parachute_pitch_rate = 0.0;
        self.status.parachute_roll_rate = 0.0;
    }

    /// Whether low-altitude open fudge residual applied for this parachute start.
    pub fn parachute_start_was_fudged(&self) -> bool {
        use crate::game_logic::host_usa_pilot::parachute_start_height_was_fudged;
        // Fudge rewrites start height; detect by comparing raw y vs stored start.
        // After apply, start_height is fudged value; raw spawn y is current y
        // only at apply time — host honesty uses registry counter instead.
        parachute_start_height_was_fudged(self.get_position().y, 0.0)
    }

    /// Mark AmericaParachute residual chute open (after OpenDist freefall).
    ///
    /// Seeds pitch/roll rates residual (C++ constructor random in ±Pitch/RollRateMax;
    /// host uses deterministic mid residual).
    pub fn open_eject_parachute(&mut self) {
        use crate::game_logic::host_usa_pilot::{
            parachute_initial_pitch_rate, parachute_initial_roll_rate,
        };
        self.set_status_parachute_open(true);
        // C++ ParachuteContain.cpp:385-386 — opening chute sets CloseEnoughDist 10
        // and CloseEnoughDist3D FALSE.
        self.close_enough_dist = Some(10.0);
        self.close_enough_dist_3d = false;
        self.status.parachute_pitch = 0.0;
        self.status.parachute_roll = 0.0;
        self.status.parachute_pitch_rate = parachute_initial_pitch_rate();
        self.status.parachute_roll_rate = parachute_initial_roll_rate();
    }

    /// Clear parachuting residual on land.
    pub fn clear_eject_parachuting(&mut self) {
        self.set_status_parachuting(false);
        self.status.airborne_target = false;
        self.set_status_parachute_open(false);
        self.status.parachute_start_height = 0.0;
        self.status.parachute_pitch = 0.0;
        self.status.parachute_roll = 0.0;
        self.status.parachute_pitch_rate = 0.0;
        self.status.parachute_roll_rate = 0.0;
        self.status.parachute_landing_override = None;
        self.set_status_parachute_landing_override_set(false);
    }

    /// C++ ParachuteContain::setOverrideDestination residual.
    ///
    /// DeliverPayload aims the open chute at an explicit LZ instead of
    /// findPositionAround drift. Host residual: store XZ target for open-chute
    /// horizontal step.
    pub fn set_parachute_override_destination(&mut self, dest: glam::Vec3) {
        self.status.parachute_landing_override = Some(dest);
        self.set_status_parachute_landing_override_set(true);
    }

    /// Whether landing override residual is armed.
    pub fn has_parachute_landing_override(&self) -> bool {
        self.status.parachute_landing_override_set
            && self.status.parachute_landing_override.is_some()
    }

    /// Landing override residual target (world XZ; y ignored for aim).
    pub fn parachute_landing_override(&self) -> Option<glam::Vec3> {
        if self.status.parachute_landing_override_set {
            self.status.parachute_landing_override
        } else {
            None
        }
    }

    /// AmericaParachute pitch residual (radians) while chute open.
    pub fn parachute_pitch(&self) -> f32 {
        self.status.parachute_pitch
    }

    /// AmericaParachute roll residual (radians) while chute open.
    pub fn parachute_roll(&self) -> f32 {
        self.status.parachute_roll
    }

    /// C++ `AIRappelState` residual.
    pub fn is_rappelling(&self) -> bool {
        self.status.rappelling
    }

    /// C++ `AIRappelState::onEnter`: dest Z + MODELCONDITION_RAPPELLING.
    pub fn begin_rappel(&mut self, dest_y: f32, target_is_bldg: bool, target: Option<ObjectId>) {
        self.status.rappelling = true;
        self.status.rappel_dest_y = dest_y;
        self.status.rappel_target_is_bldg = target_is_bldg;
        self.status.rappel_target = target;
        self.status.rappel_saved_speed = self.movement.max_speed;
        self.status.airborne_target = true;
        self.movement.velocity = glam::Vec3::ZERO;
        let bit = crate::game_logic::host_enum_table_residual::rappelling_model_bit();
        self.model_condition_bits |= 1u128 << bit;
    }

    /// C++ `AIRappelState::onExit`: clear RAPPELLING, restore FAST_AS_POSSIBLE.
    pub fn clear_rappel(&mut self) {
        let saved = self.status.rappel_saved_speed;
        self.status.rappelling = false;
        self.status.rappel_dest_y = 0.0;
        self.status.rappel_target_is_bldg = false;
        self.status.rappel_target = None;
        self.status.rappel_saved_speed = 0.0;
        self.status.airborne_target = false;
        if saved > 0.0 {
            self.movement.max_speed = saved;
        }
        let bit = crate::game_logic::host_enum_table_residual::rappelling_model_bit();
        self.model_condition_bits &= !(1u128 << bit);
    }

    pub fn tick_eject_invulnerable(&mut self, current_frame: u32) {
        if self.status.eject_invulnerable
            && self.status.eject_invulnerable_until_frame > 0
            && current_frame >= self.status.eject_invulnerable_until_frame
        {
            self.set_status_eject_invulnerable(false);
            self.status.eject_invulnerable_until_frame = 0;
        }
    }
}

#[cfg(test)]
mod receiving_ejection_frame_tests {
    use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn ejection_invulnerability_and_defection_use_each_receiving_frame() {
        let id = ObjectId(74001);
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        first.frame = 41;
        second.frame = 900;
        for world in [&mut first, &mut second] {
            world.objects.insert(
                id,
                Object::new(ThingTemplate::new("OwnedEjectedPilot"), id, Team::USA),
            );
            let now = world.frame;
            world
                .objects
                .get_mut(&id)
                .unwrap()
                .apply_eject_invulnerable_at(now + 60, now);
        }
        let first_pilot = first.objects.get_mut(&id).unwrap();
        let first_timer = first_pilot.defection_helper.as_ref().unwrap();
        assert_eq!(
            (first_timer.detection_start, first_timer.detection_end),
            (41, 101)
        );
        assert!(!first_timer.do_defector_fx);
        first_pilot.tick_eject_invulnerable(100);
        assert!(first_pilot.is_eject_invulnerable());
        first_pilot.tick_eject_invulnerable(101);
        assert!(!first_pilot.is_eject_invulnerable());
        let second_pilot = second.objects.get(&id).unwrap();
        let second_timer = second_pilot.defection_helper.as_ref().unwrap();
        assert_eq!(
            (second_timer.detection_start, second_timer.detection_end),
            (900, 960)
        );
        assert!(second_pilot.is_eject_invulnerable());
        assert_eq!(second_pilot.status.eject_invulnerable_until_frame, 960);
    }
}
