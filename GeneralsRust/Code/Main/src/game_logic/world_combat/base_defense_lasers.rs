//! Host combat `impl GameLogic` — `base_defense_lasers`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub fn technical_residual_weapon_upgrades(&self) -> u32 {
        self.technical_residual_weapon_upgrades
    }

    pub fn technical_residual_loads(&self) -> u32 {
        self.technical_residual_loads
    }

    pub fn technical_residual_unloads(&self) -> u32 {
        self.technical_residual_unloads
    }

    pub fn toxin_tractor_registry(
        &self,
    ) -> &crate::game_logic::host_toxin_tractor::HostToxinTractorRegistry {
        &self.toxin_tractor
    }

    pub fn marauder_residual_fires(&self) -> u32 {
        self.marauder_residual_fires
    }

    pub fn marauder_residual_units_hit(&self) -> u32 {
        self.marauder_residual_units_hit
    }

    pub fn marauder_residual_weapon_upgrades(&self) -> u32 {
        self.marauder_residual_weapon_upgrades
    }

    pub fn scorpion_residual_fires(&self) -> u32 {
        self.scorpion_residual_fires
    }

    pub fn scorpion_residual_units_hit(&self) -> u32 {
        self.scorpion_residual_units_hit
    }

    pub fn tomahawk_residual_fires(&self) -> u32 {
        self.tomahawk_residual_fires
    }

    pub fn tomahawk_residual_units_hit(&self) -> u32 {
        self.tomahawk_residual_units_hit
    }

    pub fn raptor_residual_fires(&self) -> u32 {
        self.raptor_residual_fires
    }

    pub fn raptor_residual_units_hit(&self) -> u32 {
        self.raptor_residual_units_hit
    }

    pub fn raptor_residual_laser_missiles_upgrades(&self) -> u32 {
        self.raptor_residual_laser_missiles_upgrades
    }

    pub fn mig_residual_fires(&self) -> u32 {
        self.mig_residual_fires
    }

    pub fn mig_residual_units_hit(&self) -> u32 {
        self.mig_residual_units_hit
    }

    pub fn mig_residual_black_napalm_upgrades(&self) -> u32 {
        self.mig_residual_black_napalm_upgrades
    }

    pub fn mig_residual_tactical_nuke_upgrades(&self) -> u32 {
        self.mig_residual_tactical_nuke_upgrades
    }

    pub fn mig_residual_fire_fields(&self) -> u32 {
        self.mig_residual_fire_fields
    }

    pub fn mig_residual_radiation_fields(&self) -> u32 {
        self.mig_residual_radiation_fields
    }

    pub fn fire_base_residual_fires(&self) -> u32 {
        self.fire_base_residual_fires
    }

    pub fn fire_base_residual_units_hit(&self) -> u32 {
        self.fire_base_residual_units_hit
    }

    pub fn stealth_fighter_residual_fires(&self) -> u32 {
        self.stealth_fighter_residual_fires
    }

    pub fn stealth_fighter_residual_units_hit(&self) -> u32 {
        self.stealth_fighter_residual_units_hit
    }

    pub fn helix_minigun_residual_fires(&self) -> u32 {
        self.helix_minigun_residual_fires
    }

    pub fn helix_minigun_residual_units_hit(&self) -> u32 {
        self.helix_minigun_residual_units_hit
    }

    pub fn inferno_black_napalm_residual_upgrades(&self) -> u32 {
        self.inferno_black_napalm_residual_upgrades
    }

    pub fn inferno_black_napalm_residual_zones(&self) -> u32 {
        self.inferno_black_napalm_residual_zones
    }

    pub fn comanche_cannon_residual_fires(&self) -> u32 {
        self.comanche_cannon_residual_fires
    }

    pub fn comanche_cannon_residual_units_hit(&self) -> u32 {
        self.comanche_cannon_residual_units_hit
    }

    pub fn comanche_antitank_residual_fires(&self) -> u32 {
        self.comanche_antitank_residual_fires
    }

    pub fn comanche_antitank_residual_units_hit(&self) -> u32 {
        self.comanche_antitank_residual_units_hit
    }

    pub fn battle_drone_residual_attaches(&self) -> u32 {
        self.battle_drone_residual_attaches
    }

    pub fn battle_drone_residual_fires(&self) -> u32 {
        self.battle_drone_residual_fires
    }

    pub fn battle_drone_residual_units_hit(&self) -> u32 {
        self.battle_drone_residual_units_hit
    }

    pub fn battle_drone_residual_repairs(&self) -> u32 {
        self.battle_drone_residual_repairs
    }

    pub fn battle_drone_residual_repair_amount(&self) -> f32 {
        self.battle_drone_residual_repair_amount
    }

    pub fn overlord_gun_residual_fires(&self) -> u32 {
        self.overlord_gun_residual_fires
    }

    pub fn overlord_gun_residual_units_hit(&self) -> u32 {
        self.overlord_gun_residual_units_hit
    }

    pub fn jarmen_kell_residual_fires(&self) -> u32 {
        self.jarmen_kell_residual_fires
    }

    pub fn jarmen_kell_residual_units_hit(&self) -> u32 {
        self.jarmen_kell_residual_units_hit
    }

    pub fn battlemaster_residual_fires(&self) -> u32 {
        self.battlemaster_residual_fires
    }

    pub fn battlemaster_residual_units_hit(&self) -> u32 {
        self.battlemaster_residual_units_hit
    }

    pub fn battlemaster_residual_uranium_upgrades(&self) -> u32 {
        self.battlemaster_residual_uranium_upgrades
    }

    pub fn battlemaster_residual_horde_grants(&self) -> u32 {
        self.battlemaster_residual_horde_grants
    }

    pub fn red_guard_residual_fires(&self) -> u32 {
        self.red_guard_residual_fires
    }

    pub fn red_guard_residual_bayonet_kills(&self) -> u32 {
        self.red_guard_residual_bayonet_kills
    }

    pub fn tank_hunter_residual_fires(&self) -> u32 {
        self.tank_hunter_residual_fires
    }

    pub fn tank_hunter_residual_units_hit(&self) -> u32 {
        self.tank_hunter_residual_units_hit
    }

    pub fn tank_hunter_residual_tnt_plants(&self) -> u32 {
        self.tank_hunter_residual_tnt_plants
    }

    pub fn ranger_residual_rifle_fires(&self) -> u32 {
        self.ranger_residual_rifle_fires
    }

    pub fn ranger_residual_flashbang_fires(&self) -> u32 {
        self.ranger_residual_flashbang_fires
    }

    pub fn ranger_residual_units_hit(&self) -> u32 {
        self.ranger_residual_units_hit
    }

    pub fn hacker_disable_building_count(&self) -> u32 {
        self.hacker_disable_building_count
    }

    pub fn rebel_residual_fires(&self) -> u32 {
        self.rebel_residual_fires
    }

    pub fn rebel_residual_ap_upgrades(&self) -> u32 {
        self.rebel_residual_ap_upgrades
    }

    pub fn minigunner_residual_ground_fires(&self) -> u32 {
        self.minigunner_residual_ground_fires
    }

    pub fn minigunner_residual_aa_fires(&self) -> u32 {
        self.minigunner_residual_aa_fires
    }

    pub fn minigunner_residual_ramp_fast(&self) -> u32 {
        self.minigunner_residual_ramp_fast
    }

    pub fn burton_residual_sniper_fires(&self) -> u32 {
        self.burton_residual_sniper_fires
    }

    pub fn burton_residual_knife_kills(&self) -> u32 {
        self.burton_residual_knife_kills
    }

    pub fn rpg_trooper_residual_fires(&self) -> u32 {
        self.rpg_trooper_residual_fires
    }

    pub fn rpg_trooper_residual_units_hit(&self) -> u32 {
        self.rpg_trooper_residual_units_hit
    }

    pub fn rpg_trooper_residual_ap_upgrades(&self) -> u32 {
        self.rpg_trooper_residual_ap_upgrades
    }

    pub fn terrorist_residual_detonations(&self) -> u32 {
        self.terrorist_residual_detonations
    }

    pub fn terrorist_residual_units_hit(&self) -> u32 {
        self.terrorist_residual_units_hit
    }

    pub fn terrorist_residual_damage_dealt(&self) -> f32 {
        self.terrorist_residual_damage_dealt
    }

    pub fn missile_defender_residual_fires(&self) -> u32 {
        self.missile_defender_residual_fires
    }

    pub fn missile_defender_residual_units_hit(&self) -> u32 {
        self.missile_defender_residual_units_hit
    }

    pub fn missile_defender_residual_laser_specials(&self) -> u32 {
        self.missile_defender_residual_laser_specials
    }

    pub fn missile_defender_residual_laser_fires(&self) -> u32 {
        self.missile_defender_residual_laser_fires
    }

    pub fn combat_cycle_residual_fires(&self) -> u32 {
        self.combat_cycle_residual_fires
    }

    pub fn combat_cycle_residual_units_hit(&self) -> u32 {
        self.combat_cycle_residual_units_hit
    }

    pub fn combat_cycle_residual_rider_switches(&self) -> u32 {
        self.combat_cycle_residual_rider_switches
    }

    pub fn combat_cycle_residual_loads(&self) -> u32 {
        self.combat_cycle_residual_loads
    }

    pub fn combat_cycle_residual_suicides(&self) -> u32 {
        self.combat_cycle_residual_suicides
    }

    pub fn dragon_tank_residual_fires(&self) -> u32 {
        self.dragon_tank_residual_fires
    }

    pub fn dragon_tank_residual_units_hit(&self) -> u32 {
        self.dragon_tank_residual_units_hit
    }

    pub fn gattling_tank_residual_ground_fires(&self) -> u32 {
        self.gattling_tank_residual_ground_fires
    }

    pub fn gattling_tank_residual_aa_fires(&self) -> u32 {
        self.gattling_tank_residual_aa_fires
    }

    pub fn gattling_tank_residual_ramp_fast(&self) -> u32 {
        self.gattling_tank_residual_ramp_fast
    }

    pub fn gattling_building_residual_ground_fires(&self) -> u32 {
        self.gattling_building_residual_ground_fires
    }

    pub fn gattling_building_residual_aa_fires(&self) -> u32 {
        self.gattling_building_residual_aa_fires
    }

    pub fn gattling_building_residual_ramp_fast(&self) -> u32 {
        self.gattling_building_residual_ramp_fast
    }

    pub fn stinger_site_residual_ground_fires(&self) -> u32 {
        self.stinger_site_residual_ground_fires
    }

    pub fn stinger_site_residual_aa_fires(&self) -> u32 {
        self.stinger_site_residual_aa_fires
    }

    pub fn stinger_site_residual_ap_rockets_upgrades(&self) -> u32 {
        self.stinger_site_residual_ap_rockets_upgrades
    }

    pub fn stinger_hive_residual_slave_hits(&self) -> u32 {
        self.stinger_hive_residual_slave_hits
    }

    pub fn stinger_hive_residual_slave_kills(&self) -> u32 {
        self.stinger_hive_residual_slave_kills
    }

    pub fn stinger_hive_residual_swallows(&self) -> u32 {
        self.stinger_hive_residual_swallows
    }

    pub fn stinger_hive_residual_respawns(&self) -> u32 {
        self.stinger_hive_residual_respawns
    }

    pub fn stinger_hive_residual_closest_slave_hits(&self) -> u32 {
        self.stinger_hive_residual_closest_slave_hits
    }

    pub fn stinger_slave_order_attack_count(&self) -> u32 {
        self.stinger_slave_order_attack_count
    }

    pub fn patriot_residual_ground_fires(&self) -> u32 {
        self.patriot_residual_ground_fires
    }

    pub fn patriot_residual_aa_fires(&self) -> u32 {
        self.patriot_residual_aa_fires
    }

    pub fn supw_patriot_emp_residual_grants(&self) -> u32 {
        self.supw_patriot_emp_residual_grants
    }

    pub fn supw_patriot_emp_spheroids_spawned(&self) -> u32 {
        self.supw_patriot_emp_spheroids_spawned
    }

    pub fn supw_patriot_emp_sparks_spawned(&self) -> u32 {
        self.supw_patriot_emp_sparks_spawned
    }

    pub fn patriot_assist_residual_requests(&self) -> u32 {
        self.patriot_assist_residual_requests
    }

    /// AssistingClipSize residual: real assist shots committed (fire commit,
    /// not command enqueue) plus legacy residual count.
    pub fn patriot_assist_residual_fires(&self) -> u32 {
        self.objects
            .registered_values()
            .map(|o| o.assist_clip_fire_commits)
            .fold(self.patriot_assist_residual_fires, u32::saturating_add)
    }

    pub fn patriot_assist_residual_accepts(&self) -> u32 {
        self.patriot_assist_residual_accepts
    }

    pub fn patriot_assist_laser_from_assisted(&self) -> u32 {
        self.patriot_assist_laser_from_assisted
    }

    pub fn patriot_assist_laser_to_target(&self) -> u32 {
        self.patriot_assist_laser_to_target
    }

    pub fn active_patriot_assist_lasers(
        &self,
    ) -> &[crate::game_logic::host_base_defense::ResidualPatriotAssistLaser] {
        &self.patriot_assist_lasers
    }

    /// Weapon.ini LaserName residual beams still live at the current frame.

    /// C++ ProjectileStreamUpdate presentation residual.
    pub fn projectile_stream_snapshot(
        &self,
    ) -> Vec<(
        crate::game_logic::ObjectId,
        String,
        Vec<glam::Vec3>,
        Option<crate::game_logic::ObjectId>,
    )> {
        self.projectile_streams
            .snapshot()
            .into_iter()
            .map(|(key, s)| (key.shooter, s.stream_name.clone(), s.points.clone(), s.target_id))
            .collect()
    }

    pub fn active_weapon_lasers(
        &self,
    ) -> &[crate::game_logic::host_weapon_laser::ResidualWeaponLaser] {
        &self.weapon_lasers
    }

    /// Presentation / test inject for LaserName residual beams.
    pub fn push_residual_weapon_laser_for_presentation(
        &mut self,
        laser: crate::game_logic::host_weapon_laser::ResidualWeaponLaser,
    ) {
        self.weapon_lasers.push(laser);
    }

    pub fn clear_residual_weapon_lasers_for_presentation(&mut self) {
        self.weapon_lasers.clear();
        self.weapon_laser_beams_spawned = 0;
    }

    /// Presentation / shell residual: inject host assist lasers for snapshot tests.
    ///
    /// Production combat still owns laser spawn via AssistedTargetingUpdate residual.
    /// This is a host-testable entry so PresentationFrame can freeze Line3D segments
    /// without requiring a full Patriot assist combat sequence.
    pub fn push_residual_patriot_assist_lasers_for_presentation(
        &mut self,
        lasers: impl IntoIterator<
            Item = crate::game_logic::host_base_defense::ResidualPatriotAssistLaser,
        >,
    ) {
        for laser in lasers {
            match laser.kind {
                crate::game_logic::host_base_defense::PatriotAssistLaserKind::FromAssisted => {
                    self.patriot_assist_laser_from_assisted =
                        self.patriot_assist_laser_from_assisted.saturating_add(1);
                }
                crate::game_logic::host_base_defense::PatriotAssistLaserKind::ToTarget => {
                    self.patriot_assist_laser_to_target =
                        self.patriot_assist_laser_to_target.saturating_add(1);
                }
            }
            self.patriot_assist_lasers.push(laser);
        }
    }

    /// Clear residual assist lasers (presentation dual-tick freeze test helper).
    pub fn clear_residual_patriot_assist_lasers_for_presentation(&mut self) {
        self.patriot_assist_lasers.clear();
    }

    /// Presentation residual inject: record host floating cash text for dual-tick freeze tests.
    ///
    /// Fail-closed: not full InGameUI GPU draw. Routes AutoDeposit residual into oil derrick
    /// registry (shared HostAutoDepositFloatingText type with black market).
    pub fn push_residual_auto_deposit_floating_text_for_presentation(
        &mut self,
        text: crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText,
    ) {
        self.oil_derricks.record_floating_text(text);
    }

    /// Presentation residual inject: record MoneyPickUp Anim2D + money floating text.
    pub fn push_residual_money_pickup_presentation(
        &mut self,
        anim: crate::game_logic::host_money_crate::HostMoneyPickUpAnim,
        text: crate::game_logic::host_money_crate::HostMoneyFloatingText,
    ) {
        self.admit_money_pickup_animation(anim);
        self.host_money_crates.record_money_floating_text(text);
    }

    /// Clear residual floating text / world-anim host registries for dual-tick freeze tests.
    pub fn clear_residual_floating_text_for_presentation(&mut self) {
        self.oil_derricks.floating_texts.clear();
        self.oil_derricks.floating_texts_total = 0;
        self.black_markets.floating_texts.clear();
        self.black_markets.floating_texts_total = 0;
        self.hacker_income.floating_texts.clear();
        self.hacker_income.floating_texts_total = 0;
        self.cash_bounty.floating_texts.clear();
        self.cash_bounty.floating_texts_total = 0;
        self.host_money_crates.money_floating_texts.clear();
        self.host_money_crates.money_floating_texts_total = 0;
        self.session_view.world_animations.clear();
        self.host_money_crates
            .money_pickup_animation_history
            .clear();
        self.host_money_crates.money_pickup_animation_history_total = 0;
    }

    pub fn stealth_detector_rate_scans(&self) -> u32 {
        self.stealth_detector_rate_scans
    }

    /// DemoTrapUpdate weapon-slot mode residual (Proximity / Manual / Detonate).
    ///
    /// Returns true if mode applied. `DemoTrapMode::Detonate` also triggers
    /// manual detonation residual (PRIMARY detonation slot).
    pub fn set_demo_trap_mode(
        &mut self,
        trap_id: ObjectId,
        mode: crate::game_logic::host_mines::DemoTrapMode,
    ) -> generals_sim::GameLogicResult<bool> {
        self.set_demo_trap_mode_with_effects(
            trap_id,
            mode,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn set_demo_trap_mode_with_effects(
        &mut self,
        trap_id: ObjectId,
        mode: crate::game_logic::host_mines::DemoTrapMode,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_mines::HostMineKind;
        let is_detonate = mode.is_detonate_command();
        {
            let Some(obj) = self.objects.get_mut(&trap_id) else {
                return Ok(false);
            };
            let Some(md) = obj.mine_data.as_mut() else {
                return Ok(false);
            };
            if !matches!(md.kind, HostMineKind::DemoTrap) || md.detonated {
                return Ok(false);
            }
            if !md.set_demo_trap_mode(mode) {
                return Ok(false);
            }
        }
        if is_detonate {
            return self.manual_detonate_mine_with_effects(trap_id, presentation_effects);
        }
        Ok(true)
    }

    /// Apply AP Rockets residual to a Stinger Site (PLAYER_UPGRADE damage residual × 1.25).
    pub fn apply_stinger_ap_rockets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_base_defense::{
            UPGRADE_GLA_AP_ROCKETS, stinger_air_weapon, stinger_ground_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_AP_ROCKETS.to_string());
        // AP Rockets is a C++ WeaponBonusUpgrade, not a new WeaponSet.  Keep
        // each live weapon's barrel cursor intact while refreshing its stats.
        obj.weapon = Some(stinger_ground_weapon(true));
        obj.secondary_weapon = Some(stinger_air_weapon(true));
        self.stinger_site_residual_ap_rockets_upgrades = self
            .stinger_site_residual_ap_rockets_upgrades
            .saturating_add(1);
        true
    }

    pub fn apply_rocket_buggy_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_rocket_buggy_residual_at_with_effects(
            impact,
            source,
            intended_target,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_rocket_buggy_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_rocket_buggy::{
            BUGGY_DAMAGE_TYPE, BUGGY_DEATH_TYPE, BUGGY_FIRE_AUDIO, BUGGY_SECONDARY_RADIUS,
            is_legal_rocket_buggy_splash_target, rocket_buggy_damage_at, rocket_buggy_scatter_aim,
            rocket_buggy_scatter_misses_infantry,
        };

        // C++ BuggyRocketWeapon ScatterRadiusVsInfantry residual on instant apply (**20**).
        let mut impact = impact;
        let intended_is_infantry = intended_target
            .and_then(|id| self.objects.get(&id))
            .map(|o| o.is_kind_of(KindOf::Infantry))
            .unwrap_or(false);
        let mut intended_scatter_miss = false;
        let mut scatter_misses = 0u32;
        if intended_is_infantry {
            let seed = crate::game_logic::weapon_bootstrap::scatter_seed_for_shot(
                source.map(|s| s.0).unwrap_or(0),
                intended_target.map(|id| id.0).unwrap_or(0),
                self.frame,
            );
            let hit_r = intended_target
                .and_then(|id| self.objects.get(&id))
                .map(|o| {
                    if o.selection_radius > 0.0 {
                        o.selection_radius
                    } else {
                        crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS
                    }
                })
                .unwrap_or(crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS);
            let (new_impact, scattered) = rocket_buggy_scatter_aim(impact, true, seed);
            if scattered {
                self.rocket_buggy_scatter_applied =
                    self.rocket_buggy_scatter_applied.saturating_add(1);
                impact = new_impact;
            }
            if rocket_buggy_scatter_misses_infantry(true, seed, hit_r) {
                let intended_pos = intended_target
                    .and_then(|id| self.objects.get(&id))
                    .map(|o| o.get_position());
                if let Some(pos) = intended_pos {
                    let dx = impact.x - pos.x;
                    let dz = impact.z - pos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist > BUGGY_SECONDARY_RADIUS {
                        self.rocket_buggy_residual_scatter_misses =
                            self.rocket_buggy_residual_scatter_misses.saturating_add(1);
                        scatter_misses = 1;
                        intended_scatter_miss = true;
                    }
                }
            }
        }

        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>)> = Vec::new();
        let source_team = source.and_then(|id| self.objects.get(&id).map(|o| o.team));

        let candidates: Vec<(ObjectId, f32, bool)> = self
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
                if !is_legal_rocket_buggy_splash_target(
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
                let is_intended = intended_target == Some(*id);
                // Scatter miss residual: intended infantry outside secondary is not force-hit.
                if is_intended && intended_scatter_miss {
                    return None;
                }
                // Primary radius 0: splash candidates within secondary; intended only if in ring.
                if dist <= BUGGY_SECONDARY_RADIUS {
                    Some((*id, dist, is_intended))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist, is_intended) in candidates {
            let scatter = is_intended && intended_scatter_miss;
            let dmg = rocket_buggy_damage_at(is_intended, dist, scatter);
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
                        BUGGY_DAMAGE_TYPE,
                    ),
                    crate::game_logic::armor::death_type_from_legacy_name(
                        BUGGY_DEATH_TYPE,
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
            self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
        }

        self.rocket_buggy_residual_fires = self.rocket_buggy_residual_fires.saturating_add(1);
        self.rocket_buggy_residual_units_hit =
            self.rocket_buggy_residual_units_hit.saturating_add(hits);
        let _ = scatter_misses; // counted at scatter peel above

        self.queue_audio_event(
            AudioEventRequest::new(BUGGY_FIRE_AUDIO)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact never spawns a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

}
