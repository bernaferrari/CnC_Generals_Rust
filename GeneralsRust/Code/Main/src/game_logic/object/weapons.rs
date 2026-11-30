use super::*;
use game_engine::common::bit_flags::WeaponSetFlags;
use gamelogic::common::TurretType;
use generals_sim::weapon::{
    WeaponBonus, WeaponBonusField, WeaponChoiceCriteria, WeaponSelectionDecision,
    WeaponSelectionHost, WeaponSelectionQuery, WeaponSelectionVictimFacts,
    WeaponSlotSelectionFacts, WeaponSlotType, evaluate_weapon_selection, weapon_damage_is_eligible,
};

struct MainWeaponSelectionHost<'a, F> {
    source: &'a Object,
    target: &'a Object,
    current_time: f32,
    frame: u32,
    bonus_fields: &'a F,
}

impl<F> MainWeaponSelectionHost<'_, F>
where
    F: Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
{
    fn rule(&self, slot: WeaponSlotType) -> Option<&generals_sim::weapon::WeaponDefinition> {
        self.source.borrow_selected_native_weapon_rule(slot as u8)
    }

    fn bonus(&self, rule: &generals_sim::weapon::WeaponDefinition) -> WeaponBonus {
        let fields = (self.bonus_fields)(rule);
        let mut bonus = WeaponBonus::new();
        for (field, value) in [
            (WeaponBonusField::Damage, fields.0),
            (WeaponBonusField::Radius, fields.1),
            (WeaponBonusField::Range, fields.2),
            (WeaponBonusField::RateOfFire, fields.3),
            (WeaponBonusField::PreAttack, fields.4),
        ] {
            bonus.set_field(field, value);
        }
        bonus
    }
}

impl<F> WeaponSelectionHost for MainWeaponSelectionHost<'_, F>
where
    F: Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
{
    fn weapon_status(&mut self, slot: WeaponSlotType) -> WeaponFireStatus {
        let slot = slot as u8;
        let Some(weapon) = self.source.weapon_slot(slot) else {
            return WeaponFireStatus::OutOfAmmo;
        };
        if self.source.active_weapon_slot == slot
            && self.source.pre_attack_ready_at > self.current_time
        {
            WeaponFireStatus::PreAttack
        } else {
            weapon.frame_status_at(self.frame)
        }
    }

    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
        self.rule(slot).is_some_and(|rule| {
            self.source
                .is_native_weapon_within_target_pitch(rule, self.target)
        })
    }

    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
        let Some(rule) = self.rule(slot) else {
            return 0.0;
        };
        Object::estimate_native_weapon_damage(
            rule,
            self.target,
            rule.primary_damage * (self.bonus_fields)(rule).0,
        )
    }

    fn slot_attack_range(&mut self, slot: WeaponSlotType) -> f32 {
        self.rule(slot)
            .map(|rule| rule.get_attack_range(&self.bonus(rule)))
            .unwrap_or(0.0)
    }

    fn weapon_slot_turret_aiming_at_target(&mut self, slot: WeaponSlotType) -> bool {
        self.source
            .is_weapon_slot_on_turret_and_aiming_at_target(slot as u8, self.target)
    }
}

fn main_command_source_type(
    command_source: u32,
) -> game_engine::common::game_common::CommandSourceType {
    use game_engine::common::game_common::CommandSourceType;
    match command_source {
        0 => CommandSourceType::FromPlayer,
        1 => CommandSourceType::FromScript,
        2 => CommandSourceType::FromAi,
        3 => CommandSourceType::FromDozer,
        _ => CommandSourceType::DefaultSwitchWeapon,
    }
}

impl Object {
    /// Loan each same-owner damaged module's live state and immutable rules
    /// together, in the existing authored declaration order. No rule clone or
    /// mutable Thing/pose access escapes this boundary.
    pub(in crate::game_logic) fn damaged_temporary_weapon_instances_mut(
        &mut self,
    ) -> impl Iterator<Item = (
        &mut crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedRuntimeState,
        &crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedMetadata,
    )>{
        self.temporary_weapon_runtime.damaged.iter_mut().zip(
            self.thing
                .template
                .fire_weapon_when_damaged_behaviors
                .iter(),
        )
    }

    /// The onDie plan loans the same installed dead-module state/rules; its
    /// caller executes any weapon callbacks after this iterator is dropped.
    pub(in crate::game_logic) fn dead_temporary_weapon_instances_mut(
        &mut self,
    ) -> impl Iterator<
        Item = (
            &mut crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadRuntimeState,
            &crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadMetadata,
        ),
    > {
        self.temporary_weapon_runtime
            .dead
            .iter_mut()
            .zip(self.thing.template.fire_weapon_when_dead_behaviors.iter())
    }

    /// C++ `WeaponSet::getVictimAntiMask`, expressed against the host's
    /// semantic KindOf set. Ordering is material: small and ballistic
    /// missiles are also projectiles, but C++ chooses their more specific
    /// target mask first.
    pub fn weapon_target_anti_mask(&self) -> u32 {
        generals_sim::weapon::victim_anti_mask(generals_sim::weapon::VictimAntiMaskFacts {
            small_missile: self.is_kind_of(KindOf::SmallMissile),
            ballistic_missile: self.is_kind_of(KindOf::BallisticMissile),
            projectile: self.is_kind_of(KindOf::Projectile),
            mine: self.is_kind_of(KindOf::Mine),
            demo_trap: self.is_kind_of(KindOf::DemoTrap),
            airborne_target: self.status.airborne_target,
            vehicle: self.is_kind_of(KindOf::Vehicle),
            infantry: self.is_kind_of(KindOf::Infantry),
            parachute: self.is_kind_of(KindOf::Parachute),
        })
    }

    /// Whether a concrete host weapon slot can affect a C++ WeaponSet victim
    /// anti-mask. Parsed Weapon.ini data is authoritative; hand-authored host
    /// weapons retain their legacy air/ground booleans only when no exact
    /// store template is available.
    pub(super) fn selected_slot_has_ammo_for_shot(&self, slot: u8, weapon: &Weapon) -> bool {
        let rule = self.selected_native_weapon_rule(slot);
        Self::weapon_has_ammo_selected(weapon, self.weapon_name_for_slot(slot), rule.as_deref())
    }

    pub fn weapon_allows_target_anti_mask(
        &self,
        weapon: &Weapon,
        slot: Option<u8>,
        target_anti_mask: u32,
    ) -> bool {
        self.weapon_allows_target_anti_mask_with_lookup(weapon, slot, target_anti_mask, |name| {
            gamelogic::weapon::with_weapon_store(|store| {
                store
                    .find_weapon_template(name)
                    .map(|template| template.get_anti_mask())
            })
            .ok()
            .flatten()
        })
    }

    /// Same C++ WeaponSet anti-mask check, explicitly borrowing the receiving
    /// world's store for legacy objects that have no admitted native row.
    pub(in crate::game_logic) fn weapon_allows_target_anti_mask_for_services(
        &self,
        services: &gamelogic::system::engine_stores::WorldServices,
        weapon: &Weapon,
        slot: Option<u8>,
        target_anti_mask: u32,
    ) -> bool {
        self.weapon_allows_target_anti_mask_with_lookup(weapon, slot, target_anti_mask, |name| {
            gamelogic::weapon::weapon_anti_mask_for_services(services, name)
        })
    }

    fn weapon_allows_target_anti_mask_with_lookup(
        &self,
        weapon: &Weapon,
        slot: Option<u8>,
        target_anti_mask: u32,
        lookup_named_mask: impl FnOnce(&str) -> Option<u32>,
    ) -> bool {
        use generals_sim::weapon::WeaponAntiMask;

        if target_anti_mask == 0 {
            return false;
        }

        let selected = slot.and_then(|slot| self.borrow_selected_native_weapon_rule(slot));
        // Target-mask lookup must use the exact authored WeaponSet entry.
        // `secondary_weapon_name()` intentionally falls back to PRIMARY for
        // several legacy readiness paths, but that fallback is not a second
        // C++ WeaponSet declaration and must not make a hand-authored
        // secondary inherit PRIMARY's AntiMask.
        let template_mask = selected.map(|rule| rule.get_anti_mask()).or_else(|| {
            slot.and_then(|slot| self.authored_weapon_name_for_slot(slot))
                .and_then(lookup_named_mask)
        });
        if let Some(template_mask) = template_mask {
            if (template_mask & target_anti_mask) != 0 {
                return true;
            }

            // `FIRE_WEAPON` at a map position is permitted by C++ even when
            // the selected detail weapon only has AntiMine.  The eventual
            // victim lookup still requires that exact MINE mask, so this
            // admits the target-position route without letting the mine
            // weapon harm ordinary ground objects.
            if slot == Some(WeaponSlotType::Primary as u8)
                && self.test_weapon_condition(WeaponSetFlags::MINE_CLEARING_DETAIL as u8)
                && self.weapon.is_some()
                && target_anti_mask == WeaponAntiMask::GROUND
                && (template_mask & WeaponAntiMask::MINE) != 0
            {
                return true;
            }

            return false;
        }

        // Compatibility path for deliberately hand-authored/test weapons
        // that have no WeaponStore name. It never upgrades an unknown
        // projectile/missile category into a ground target.
        if (target_anti_mask & WeaponAntiMask::GROUND) != 0 {
            weapon.can_target_ground
        } else if (target_anti_mask
            & (WeaponAntiMask::AIRBORNE_VEHICLE
                | WeaponAntiMask::AIRBORNE_INFANTRY
                | WeaponAntiMask::PARACHUTE))
            != 0
        {
            weapon.can_target_air
        } else {
            false
        }
    }

    /// Resolve a concrete C++ WeaponSet slot to its source Weapon.ini name.
    ///
    /// This deliberately has no fallback for TERTIARY.  A missing third slot
    /// is not a primary weapon, and treating it as one makes a `FIRE_WEAPON
    /// TERTIARY` command silently discharge the wrong weapon.
    pub fn weapon_name_for_slot(&self, slot: u8) -> Option<&str> {
        match slot {
            0 => self.primary_weapon_name(),
            1 => self.secondary_weapon_name(),
            2 => self.tertiary_weapon_name(),
            _ => None,
        }
    }

    /// Exact WeaponSet identity; missing secondary entries do not inherit PRIMARY.
    pub(in crate::game_logic) fn authored_weapon_name_for_slot(&self, slot: u8) -> Option<&str> {
        match slot {
            0 => self.primary_weapon_name(),
            1 => self.thing.template.secondary_weapon_name.as_deref(),
            2 => self.thing.template.tertiary_weapon_name.as_deref(),
            _ => None,
        }
    }

    /// Whether the authored PRIMARY is a Quad Cannon gun at any barrel tier
    /// (hq-2qedt.286: WeaponSet identity, not the chassis template name).
    pub(in crate::game_logic) fn authors_quad_cannon_gun(&self) -> bool {
        use crate::game_logic::host_quad_cannon::{
            QuadCannonBarrelTier, quad_weapon_names_for_tier,
        };
        self.authored_weapon_name_for_slot(0).is_some_and(|name| {
            [
                QuadCannonBarrelTier::Base,
                QuadCannonBarrelTier::One,
                QuadCannonBarrelTier::Two,
            ]
            .into_iter()
            .any(|tier| name.eq_ignore_ascii_case(quad_weapon_names_for_tier(tier).0))
        })
    }

    /// Whether any authored WeaponSet slot is the Stealth Fighter missile
    /// (`StealthJetMissileWeapon`, whose projectile carries BunkerBusterBehavior),
    /// replacing the template-name carrier sniff (hq-2qedt.290).
    pub(in crate::game_logic) fn authors_stealth_jet_missile_weapon(&self) -> bool {
        (0u8..3).any(|slot| {
            self.authored_weapon_name_for_slot(slot)
                .is_some_and(|name| {
                    name.eq_ignore_ascii_case(
                        crate::game_logic::host_bunker_buster::STEALTH_JET_MISSILE_WEAPON,
                    )
                })
        })
    }

    /// Whether any authored WeaponSet slot is the Red Guard machine gun
    /// (hq-2qedt.262 nationalism gate replacing the template-name sniff).
    pub fn authors_red_guard_machine_gun(&self) -> bool {
        (0u8..3).any(|slot| {
            self.authored_weapon_name_for_slot(slot)
                .is_some_and(crate::game_logic::host_red_guard::is_red_guard_machine_gun_weapon)
        })
    }

    /// Whether any authored WeaponSet slot is the Tank Hunter missile launcher
    /// (hq-2qedt.262 nationalism gate replacing the template-name sniff).
    pub fn authors_tank_hunter_missile(&self) -> bool {
        (0u8..3).any(|slot| {
            self.authored_weapon_name_for_slot(slot)
                .is_some_and(crate::game_logic::host_tank_hunter::is_tank_hunter_missile_weapon)
        })
    }

    /// Whether the authored PRIMARY is a Battlemaster tank gun
    /// (`BattleMasterTankGun` / general variants), not a chassis-name sniff.
    pub fn authors_battlemaster_tank_gun(&self) -> bool {
        use crate::game_logic::host_battlemaster::{
            BATTLE_MASTER_TANK_GUN, NUKE_BATTLE_MASTER_TANK_GUN, TANK_BATTLE_MASTER_TANK_GUN,
        };
        self.authored_weapon_name_for_slot(0).is_some_and(|name| {
            [
                BATTLE_MASTER_TANK_GUN,
                TANK_BATTLE_MASTER_TANK_GUN,
                NUKE_BATTLE_MASTER_TANK_GUN,
            ]
            .iter()
            .any(|gun| name.eq_ignore_ascii_case(gun))
        })
    }

    /// The Overlord gun residual belongs to the authored PRIMARY weapon,
    /// regardless of the template carrying it.
    pub(in crate::game_logic) fn authors_overlord_tank_gun(&self) -> bool {
        use crate::game_logic::host_overlord_gun::{OVERLORD_TANK_GUN, TANK_OVERLORD_TANK_GUN};
        self.authored_weapon_name_for_slot(0).is_some_and(|name| {
            [OVERLORD_TANK_GUN, TANK_OVERLORD_TANK_GUN]
                .iter()
                .any(|gun| name.eq_ignore_ascii_case(gun))
        })
    }

    /// Whether the authored PRIMARY is the MiniGunner gattling gun.
    pub fn authors_minigunner_gun(&self) -> bool {
        self.authored_weapon_name_for_slot(0).is_some_and(|name| {
            name.eq_ignore_ascii_case(crate::game_logic::host_minigunner::MINIGUNNER_GUN)
        })
    }

    /// `HordeUpdateInterface::isAllowedNationalism` of the authored module;
    /// C++ module-data default is TRUE.
    pub fn horde_allowed_nationalism(&self) -> bool {
        self.thing
            .template
            .horde_update
            .as_ref()
            .is_none_or(|rules| rules.allowed_nationalism)
    }

    /// Restore the C++ client-only `Weapon::m_suspendFXFrame` parallel
    /// snapshot tail without exposing slot storage to save/load code.
    pub(crate) fn restore_weapon_suspend_fx_frame_for_slot(
        &mut self,
        slot: u8,
        frame: u32,
    ) -> bool {
        let weapon = match slot {
            0 => self.weapon.as_mut(),
            1 => self.secondary_weapon.as_mut(),
            2 => self.tertiary_weapon.as_mut(),
            _ => None,
        };
        let Some(weapon) = weapon else {
            return false;
        };
        weapon.set_suspend_fx_frame(frame);
        true
    }

    /// First concrete WeaponSet slot currently bound on this object.
    pub fn first_available_weapon_slot(&self) -> Option<u8> {
        [0u8, 1u8, 2u8]
            .into_iter()
            .find(|slot| self.weapon_slot(*slot).is_some())
    }

    /// The concrete slot currently selected for an attack.
    ///
    /// A weapon lock is authoritative over the displayed active slot.  This
    /// returns `None` instead of falling back when a restored or otherwise
    /// invalid slot is requested, so an explicit TERTIARY command can never
    /// silently discharge PRIMARY.
    pub fn selected_weapon_slot(&self) -> Option<u8> {
        let slot = if self.weapon_lock_type != WeaponLockType::NotLocked {
            self.weapon_lock_slot
        } else {
            self.active_weapon_slot
        };
        self.weapon_slot(slot).map(|_| slot)
    }

    /// C++ WeaponSet model-condition residual for PREATTACK/FIRING/BETWEEN/RELOADING A/B/C.
    ///
    /// Maps `weapon_fire_status` + active slot onto ModelConditionFlags bits
    /// (ALLOW_SURRENDER-off layout: PREATTACK_A=35 .. RELOADING_C=46).

    /// C++ Object::getAmmoPipShowingInfo residual.
    ///
    /// Returns `(clip_size, remaining_ammo)` for the first ShowsAmmoPips weapon.

    /// C++ Weapon::getPercentReadyToFire residual for one slot (0.0..1.0).
    fn weapon_slot_percent_ready_to_fire(
        &self,
        slot: u8,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        let Some(weapon) = self.weapon_slot(slot) else {
            return 0.0;
        };
        if weapon.frame_clock_active {
            let frame = (current_time * 30.0).round() as u32;
            if self.pre_attack_ready_at > current_time
                || weapon.frame_status_at(frame) == WeaponFireStatus::OutOfAmmo
            {
                return 0.0;
            }
            if frame >= weapon.next_fire_frame {
                return 1.0;
            }
            let total = weapon
                .next_fire_frame
                .wrapping_sub(weapon.reload_started_frame);
            if total == 0 {
                return 1.0;
            }
            return frame.wrapping_sub(weapon.reload_started_frame) as f32 / total as f32;
        }
        let reload_interval =
            || (weapon.reload_time / self.weapon_bonus_fields_with_solo_set(solo_set).2).max(0.0);
        // Prefer live WeaponFireStatus when this is the active slot.
        let status = if slot == self.active_weapon_slot {
            self.weapon_fire_status
        } else {
            // Approximate status from ammo/reload without mutating.
            // C++ getStatus is per-weapon; ShareWeaponReloadTime copies
            // RELOADING_CLIP onto siblings even while their clip is full.
            if weapon.reloading_clip {
                WeaponFireStatus::ReloadingClip
            } else if !self.selected_slot_has_ammo_for_shot(slot, weapon) {
                WeaponFireStatus::OutOfAmmo
            } else {
                let reload = reload_interval();
                if current_time - weapon.last_fire_time < reload - 1e-6 {
                    WeaponFireStatus::BetweenFiringShots
                } else {
                    WeaponFireStatus::ReadyToFire
                }
            }
        };
        match status {
            WeaponFireStatus::OutOfAmmo | WeaponFireStatus::PreAttack => 0.0,
            WeaponFireStatus::ReadyToFire => 1.0,
            WeaponFireStatus::BetweenFiringShots | WeaponFireStatus::ReloadingClip => {
                let reload = if status == WeaponFireStatus::ReloadingClip {
                    // C++ reloadWithBonus uses ClipReloadTime verbatim; 0 is ready now.
                    weapon.clip_reload_time
                } else {
                    reload_interval()
                };
                if reload <= 1e-6 {
                    return 1.0;
                }
                let elapsed = (current_time - weapon.last_fire_time).max(0.0);
                if elapsed >= reload {
                    1.0
                } else {
                    (elapsed / reload).clamp(0.0, 1.0)
                }
            }
        }
    }

    /// C++ Object::getMostPercentReadyToFireAnyWeapon residual (0..100).
    pub(crate) fn get_most_percent_ready_to_fire_any_weapon(
        &self,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> u32 {
        let mut most = 0u32;
        for slot in [0u8, 1u8, 2u8] {
            if self.weapon_slot(slot).is_none() {
                continue;
            }
            let pct = (self.weapon_slot_percent_ready_to_fire(slot, current_time, solo_set) * 100.0)
                as u32;
            if pct > most {
                most = pct;
            }
            if most >= 100 {
                return 100;
            }
        }
        most.min(100)
    }

    /// C++ Drawable::updateDrawableClipStatus visits each concrete WeaponSet slot.
    pub(crate) fn drawable_projectile_clip_statuses(&self) -> [Option<(u32, u32)>; 3] {
        [0, 1, 2].map(|slot| {
            let weapon = self.weapon_slot(slot)?;
            let shots_remaining = if weapon.reloading_clip
                || (slot == self.active_weapon_slot
                    && self.weapon_fire_status == WeaponFireStatus::ReloadingClip)
            {
                0
            } else {
                weapon.ammo?
            };
            let max_shots = weapon.clip_size;
            (max_shots > 0 && shots_remaining <= max_shots).then_some((shots_remaining, max_shots))
        })
    }

    pub fn get_ammo_pip_showing_info(&self) -> Option<(u32, u32)> {
        use crate::game_logic::weapon_bootstrap::host_shows_ammo_pips_for_weapon_name;
        for slot in [0u8, 1u8, 2u8] {
            let Some(w) = self.weapon_slot(slot) else {
                continue;
            };
            let name = self.weapon_name_for_slot(slot);
            if !self
                .selected_native_weapon_rule(slot)
                .map(|rule| rule.is_shows_ammo_pips)
                .unwrap_or_else(|| {
                    name.map(host_shows_ammo_pips_for_weapon_name)
                        .unwrap_or(false)
                })
            {
                continue;
            }
            let total = if w.clip_size > 0 {
                w.clip_size
            } else {
                w.ammo.unwrap_or(0)
            };
            if total == 0 {
                continue;
            }
            let remaining_zero = w.reloading_clip
                || (slot == self.active_weapon_slot
                    && self.weapon_fire_status == WeaponFireStatus::ReloadingClip)
                || (w.clip_size > 0 && w.ammo == Some(0));
            let full = if remaining_zero {
                0
            } else {
                w.ammo.unwrap_or(total).min(total)
            };
            return Some((total, full));
        }
        None
    }

    /// C++ `WeaponSet::findWaypointFollowingCapableWeapon` slot index.
    ///
    /// Scans TERTIARY, SECONDARY then PRIMARY (C++ WEAPONSLOT_COUNT-1 .. PRIMARY)
    /// on leftover store `CapableOfFollowingWaypoints`. Name seeds are never consulted.
    pub fn find_waypoint_following_capable_weapon_slot(&self) -> Option<u8> {
        use crate::game_logic::weapon_bootstrap::host_capable_of_following_waypoint_for_weapon_name;
        for slot in [2u8, 1u8, 0u8] {
            let Some(_w) = self.weapon_slot(slot) else {
                continue;
            };
            let name = self.weapon_name_for_slot(slot);
            if self
                .selected_native_weapon_rule(slot)
                .map(|rule| rule.capable_of_following_waypoint)
                .unwrap_or_else(|| {
                    name.map(host_capable_of_following_waypoint_for_weapon_name)
                        .unwrap_or(false)
                })
            {
                return Some(slot);
            }
        }
        None
    }

    pub fn sync_weapon_model_conditions_from_status(&mut self) {
        if self.unit_ai_runtime.current_leaf_state() == crate::game_logic::AIState::Dead {
            self.refresh_model_condition_bits();
            return;
        }
        use crate::game_logic::host_enum_table_residual::{
            MC_BIT_BETWEEN_FIRING_SHOTS_A, MC_BIT_BETWEEN_FIRING_SHOTS_B,
            MC_BIT_BETWEEN_FIRING_SHOTS_C, MC_BIT_FIRING_A, MC_BIT_FIRING_B, MC_BIT_FIRING_C,
            MC_BIT_PREATTACK_A, MC_BIT_PREATTACK_B, MC_BIT_PREATTACK_C, MC_BIT_RELOADING_A,
            MC_BIT_RELOADING_B, MC_BIT_RELOADING_C,
        };
        const WEAPON_MC_BITS: [u32; 12] = [
            MC_BIT_PREATTACK_A,
            MC_BIT_FIRING_A,
            MC_BIT_BETWEEN_FIRING_SHOTS_A,
            MC_BIT_RELOADING_A,
            MC_BIT_PREATTACK_B,
            MC_BIT_FIRING_B,
            MC_BIT_BETWEEN_FIRING_SHOTS_B,
            MC_BIT_RELOADING_B,
            MC_BIT_PREATTACK_C,
            MC_BIT_FIRING_C,
            MC_BIT_BETWEEN_FIRING_SHOTS_C,
            MC_BIT_RELOADING_C,
        ];
        for b in WEAPON_MC_BITS {
            self.model_condition_bits &= !(1u128 << b);
        }
        let base = match self.active_weapon_slot {
            1 => 4usize,
            2 => 8usize,
            _ => 0usize,
        };
        let idx = match self.weapon_fire_status {
            WeaponFireStatus::PreAttack => Some(base),
            WeaponFireStatus::BetweenFiringShots => Some(base + 2),
            WeaponFireStatus::ReloadingClip => Some(base + 3),
            WeaponFireStatus::ReadyToFire | WeaponFireStatus::OutOfAmmo => {
                if self.status.is_firing_weapon {
                    Some(base + 1)
                } else {
                    None
                }
            }
        };
        if let Some(i) = idx {
            self.model_condition_bits |= 1u128 << WEAPON_MC_BITS[i];
        } else if self.status.is_firing_weapon {
            self.model_condition_bits |= 1u128 << WEAPON_MC_BITS[base + 1];
        }
    }

    /// C++ `Weapon::reloadWithBonus` (Weapon.cpp:1884-1912) refills the clip
    /// at reload start. Live host defers that refill until `ClipReloadTime`
    /// elapses so `ammo == 0` can still mark `RELOADING_CLIP`. Completing here
    /// matches leftover `Weapon::update` late refill + C++ `getStatus` READY.
    fn complete_elapsed_auto_reload_clips(&mut self, current_time: f32) -> bool {
        self.complete_elapsed_auto_reload_clips_with_optional_solo_set(current_time, None, None)
    }

    fn complete_elapsed_auto_reload_clips_with_optional_solo_set(
        &mut self,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) -> bool {
        use crate::game_logic::weapon_bootstrap::{
            HostReloadType, host_reload_type_for_weapon_name,
        };
        let rates = owned_rof.copied().unwrap_or_else(|| {
            [solo_set.map_or_else(
                || self.weapon_bonus_fields().2,
                |set| self.weapon_bonus_fields_with_solo_set(set).2,
            ); 3]
        });
        let mut completed = false;
        for slot in [0u8, 1, 2] {
            let rof = rates[slot as usize];
            let name = self.weapon_name_for_slot(slot).map(str::to_owned);
            let reload_type = self
                .selected_native_weapon_rule(slot)
                .map(|rule| match rule.reload_type {
                    generals_sim::weapon::WeaponReloadType::AutoReload => HostReloadType::Auto,
                    generals_sim::weapon::WeaponReloadType::ReturnToBaseToReload => {
                        HostReloadType::ReturnToBase
                    }
                    _ => HostReloadType::Manual,
                })
                .unwrap_or_else(|| {
                    name.as_deref()
                        .map(host_reload_type_for_weapon_name)
                        .unwrap_or(HostReloadType::Auto)
                });
            if reload_type != HostReloadType::Auto {
                continue;
            }
            let Some(weapon) = self.weapon_slot(slot) else {
                continue;
            };
            if weapon.frame_clock_active {
                let ready = (current_time * 30.0).round() as u32 >= weapon.next_fire_frame;
                if ready && weapon.reloading_clip {
                    self.weapon_slot_mut(slot).unwrap().reloading_clip = false;
                    completed = true;
                }
                continue;
            }
            if weapon.clip_size == 0 {
                continue;
            }
            let waiting = weapon.reloading_clip || weapon.ammo == Some(0);
            if !waiting {
                continue;
            }
            let reload = self.live_reload_interval(weapon, name.as_deref(), rof);
            if current_time - weapon.last_fire_time + 1e-6 < reload {
                continue;
            }
            // C++ getStatus keeps m_whenWeCanFireAgain unchanged when the
            // clip becomes READY. This host stamp is the wait proxy used by
            // every ready query, so retain that deadline as its interval
            // changes from ClipReloadTime to DelayBetweenShots.
            let next_ready = crate::game_logic::weapon_bootstrap::shared_next_ready_time(
                weapon.last_fire_time,
                reload,
            );
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.ammo = Some(weapon.clip_size);
                weapon.reloading_clip = false;
            }
            let shot_interval = self
                .weapon_slot(slot)
                .map(|weapon| self.live_reload_interval(weapon, name.as_deref(), rof))
                .unwrap_or(0.0);
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.last_fire_time =
                    crate::game_logic::weapon_bootstrap::last_fire_time_matching_shared_ready(
                        next_ready,
                        shot_interval,
                    );
            }
            completed = true;
        }
        completed
    }

    /// C++ Weapon::getStatus residual refresh for the active/primary slot.
    pub fn refresh_weapon_fire_status(&mut self, current_time: f32) {
        self.refresh_weapon_fire_status_with_optional_solo_set(current_time, None, None);
    }

    pub(crate) fn refresh_weapon_fire_status_with_solo_set(
        &mut self,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) {
        self.refresh_weapon_fire_status_with_optional_solo_set(current_time, Some(solo_set), None);
    }

    pub(crate) fn refresh_weapon_fire_status_with_owned_rof(
        &mut self,
        current_time: f32,
        rates: &[f32; 3],
    ) {
        self.refresh_weapon_fire_status_with_optional_solo_set(current_time, None, Some(rates));
    }

    fn refresh_weapon_fire_status_with_optional_solo_set(
        &mut self,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) {
        if self
            .weapon_slot(self.active_weapon_slot)
            .is_some_and(|weapon| weapon.frame_clock_active)
        {
            let rates = owned_rof.copied().unwrap_or([1.0; 3]);
            self.refresh_weapon_fire_status_at_frame((current_time * 30.0).round() as u32, &rates);
            return;
        }
        if let Some(rates) = owned_rof {
            self.apply_weapon_bonus_rof_restart_with_rates(current_time, rates);
        } else {
            self.apply_weapon_bonus_rof_restart_with_optional_solo_set(current_time, solo_set);
        }
        self.complete_elapsed_auto_reload_clips_with_optional_solo_set(
            current_time,
            solo_set,
            owned_rof,
        );
        // Pre-attack wind-up wins while armed.
        if self.pre_attack_ready_at > current_time + 1e-6 {
            self.weapon_fire_status = WeaponFireStatus::PreAttack;
            self.sync_weapon_model_conditions_from_status();
            return;
        }
        let slot = self.active_weapon_slot;
        let Some(weapon) = self.weapon_slot(slot) else {
            self.weapon_fire_status = WeaponFireStatus::OutOfAmmo;
            self.sync_weapon_model_conditions_from_status();
            return;
        };
        let name = self.weapon_name_for_slot(slot);
        let reload = self.live_reload_interval(
            weapon,
            name,
            owned_rof
                .map(|rates| rates[slot as usize])
                .unwrap_or_else(|| {
                    solo_set.map_or_else(
                        || self.weapon_bonus_fields().2,
                        |set| self.weapon_bonus_fields_with_solo_set(set).2,
                    )
                }),
        );
        if !self.selected_slot_has_ammo_for_shot(slot, weapon) {
            self.weapon_fire_status = WeaponFireStatus::OutOfAmmo;
            self.sync_weapon_model_conditions_from_status();
            return;
        }
        if current_time - weapon.last_fire_time < reload - 1e-6 {
            if weapon.reloading_clip || (weapon.clip_size > 0 && weapon.ammo == Some(0)) {
                self.weapon_fire_status = WeaponFireStatus::ReloadingClip;
            } else {
                self.weapon_fire_status = WeaponFireStatus::BetweenFiringShots;
            }
            self.sync_weapon_model_conditions_from_status();
            return;
        }
        self.weapon_fire_status = WeaponFireStatus::ReadyToFire;
        self.sync_weapon_model_conditions_from_status();
    }

    /// Authored getStatus observes the owned deadline, never a derived interval.
    pub(crate) fn refresh_weapon_fire_status_at_frame(&mut self, frame: u32, rates: &[f32; 3]) {
        if self
            .weapon_slot(self.active_weapon_slot)
            .is_some_and(|weapon| !weapon.frame_clock_active)
            && self
                .selected_native_weapon_rule(self.active_weapon_slot)
                .is_none()
        {
            self.refresh_weapon_fire_status_with_owned_rof(frame as f32 / 30.0, rates);
            return;
        }
        for slot in 0..3 {
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                if weapon.frame_clock_active {
                    weapon.frame_clock_status = weapon.frame_status_at(frame);
                    weapon.reloading_clip =
                        weapon.frame_clock_status == WeaponFireStatus::ReloadingClip;
                }
            }
        }
        self.weapon_fire_status = if self.pre_attack_ready_at > frame as f32 / 30.0 + 1e-6 {
            WeaponFireStatus::PreAttack
        } else if let Some(weapon) = self.weapon_slot(self.active_weapon_slot) {
            weapon.frame_status_at(frame)
        } else {
            WeaponFireStatus::OutOfAmmo
        };
        self.sync_weapon_model_conditions_from_status();
    }

    pub fn can_fire(&self, current_time: f32) -> bool {
        self.can_fire_with_optional_solo_set(current_time, None)
    }

    pub(crate) fn can_fire_with_solo_set(
        &self,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> bool {
        self.can_fire_with_optional_solo_set(current_time, Some(solo_set))
    }

    fn can_fire_with_optional_solo_set(
        &self,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        // C++ Object::canFireWeapon: DISABLED_SUBDUED / weapons_jammed residual.
        // Shock stun residual blocks weapon fire while flailing/stunned.
        // C++ Object::isAbleToAttack: UNDER_CONSTRUCTION / SOLD cannot fire.
        if self.status.weapons_jammed
            || self.is_disabled()
            || self.is_shock_stunned()
            || self.status.under_construction
            || self.status.sold
        {
            return false;
        }
        let primary_name = self.primary_weapon_name().map(str::to_owned);
        let secondary_name = self.thing.template.secondary_weapon_name.clone();
        let tertiary_name = self.thing.template.tertiary_weapon_name.clone();
        let rof = solo_set.map_or_else(
            || self.weapon_bonus_fields().2,
            |set| self.weapon_bonus_fields_with_solo_set(set).2,
        );
        if let Some(weapon) = self.weapon_slot(0) {
            let reload = self.live_reload_interval(weapon, primary_name.as_deref(), rof);
            if Self::weapon_ready_named(weapon, current_time, primary_name.as_deref(), reload) {
                return true;
            }
        }
        if let Some(weapon) = &self.secondary_weapon {
            let name = secondary_name.as_deref().or(primary_name.as_deref());
            let reload = self.live_reload_interval(weapon, name, rof);
            if Self::weapon_ready_named(weapon, current_time, name, reload) {
                return true;
            }
        }
        if let Some(weapon) = &self.tertiary_weapon {
            let reload = self.live_reload_interval(weapon, tertiary_name.as_deref(), rof);
            if Self::weapon_ready_named(weapon, current_time, tertiary_name.as_deref(), reload) {
                return true;
            }
        }
        false
    }

    /// Ground attack fires one slot. Another slot being ready must not
    /// discharge this one while it is still reloading.
    pub fn can_fire_slot(&self, slot: u8, current_time: f32) -> bool {
        self.can_fire_slot_with_optional_solo_set(slot, current_time, None)
    }

    pub(crate) fn can_fire_slot_with_solo_set(
        &self,
        slot: u8,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> bool {
        self.can_fire_slot_with_optional_solo_set(slot, current_time, Some(solo_set))
    }

    fn can_fire_slot_with_optional_solo_set(
        &self,
        slot: u8,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        self.can_fire_slot_with_rate(slot, current_time, || {
            solo_set.map_or_else(
                || self.weapon_bonus_fields().2,
                |set| self.weapon_bonus_fields_for_slot_with_solo_set(slot, set).2,
            )
        })
    }

    pub(crate) fn can_fire_slot_with_owned_rof(
        &self,
        slot: u8,
        current_time: f32,
        rof: f32,
    ) -> bool {
        self.can_fire_slot_with_rate(slot, current_time, || rof)
    }

    pub(crate) fn can_fire_slot_at_frame_with_owned_rof(
        &self,
        slot: u8,
        frame: u32,
        rof: f32,
    ) -> bool {
        if self.status.weapons_jammed
            || self.is_disabled()
            || self.is_shock_stunned()
            || self.status.under_construction
            || self.status.sold
        {
            return false;
        }
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        let rule = self.selected_native_weapon_rule(slot);
        if rule.is_some() || weapon.frame_clock_active {
            Self::weapon_ready_at_frame(weapon, frame)
        } else {
            self.can_fire_slot_with_owned_rof(slot, frame as f32 / 30.0, rof)
        }
    }

    fn can_fire_slot_with_rate(
        &self,
        slot: u8,
        current_time: f32,
        rate: impl FnOnce() -> f32,
    ) -> bool {
        if self.status.weapons_jammed
            || self.is_disabled()
            || self.is_shock_stunned()
            || self.status.under_construction
            || self.status.sold
        {
            return false;
        }
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        let name = self.weapon_name_for_slot(slot).map(str::to_owned);
        let reload = self.live_reload_interval(weapon, name.as_deref(), rate());
        Self::weapon_ready_named(weapon, current_time, name.as_deref(), reload)
    }

    /// The slot `fire_at_ex` will discharge, and only if that slot is in range.
    /// A ready primary that is out of range must not fire just because the
    /// secondary can reach.
    pub fn chosen_fire_slot_in_range(&self, target: &Object, current_time: f32) -> bool {
        let hit = |slot: u8| {
            self.weapon_slot(slot)
                .is_some_and(|w| self.can_target_with_slot(target, w, Some(slot)))
        };
        let ready = |slot: u8| self.can_fire_slot(slot, current_time);
        if self.weapon_lock_type != WeaponLockType::NotLocked {
            return ready(self.weapon_lock_slot) && hit(self.weapon_lock_slot);
        }
        if self.active_weapon_slot == 2 {
            return ready(2) && hit(2);
        }
        if self.active_weapon_slot == 1 && ready(1) {
            return hit(1);
        }
        if ready(0) {
            return hit(0);
        }
        ready(1) && self.thing.template.slot_allows_auto_choose(1) && hit(1)
    }

    /// Combat weapon choice.
    ///
    /// Slot: `0` = primary, `1` = secondary, `2` = tertiary.
    /// Leftover `choose_best_weapon_for_target` gates: lock early-return,
    /// OUT_OF_AMMO+!AutoReloadsClip skip, pitch elimination, turret-aim
    /// ready suppression, zero-damage (DAMAGE_UNRESISTABLE exception),
    /// and unready-but-valid backup.
    pub fn select_combat_weapon_slot(&self, target: &Object, current_time: f32) -> Option<u8> {
        // The standalone adapter has no GameData owner or container to borrow.
        // The authored slot still carries its own bonus rows.
        self.select_combat_weapon_slot_for_source(
            target,
            current_time,
            None,
            self.last_command_source,
            |rule| {
                self.weapon_bonus_fields_with_owned_extra(
                    None,
                    &generals_sim::weapon::WeaponBonusSet::new(),
                    rule.extra_bonus.as_ref(),
                )
            },
        )
    }

    pub(in crate::game_logic) fn select_combat_weapon_slot_for_source(
        &self,
        target: &Object,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        command_source: u32,
        bonus_fields: impl Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
    ) -> Option<u8> {
        // C++ WeaponSet.cpp:782-783 / leftover weapon_set.rs:683-685 —
        // locked current slot stays until someone unlocks. A reloading
        // FireWeapon/flashbang/snipe waits; it does not auto-choose PRIMARY.
        if self.weapon_lock_type != WeaponLockType::NotLocked {
            return Some(self.weapon_lock_slot);
        }
        if let Some(row) = self.selected_authored_weapon_row() {
            return self.select_authored_combat_weapon_slot(
                row,
                target,
                current_time,
                command_source,
                bonus_fields,
            );
        }
        self.select_legacy_combat_weapon_slot(target, current_time, solo_set)
    }

    /// Hand-built and mapless actors keep their original compatibility rules.
    pub(in crate::game_logic) fn select_legacy_combat_weapon_slot(
        &self,
        target: &Object,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> Option<u8> {
        let target_faerie = target.is_faerie_fire();
        let primary_valid = self.leftover_choose_best_slot_valid(0, target);
        let secondary_valid = self.leftover_choose_best_slot_valid(1, target);
        let primary_ok = self.leftover_choose_best_slot_ready_with_optional_solo_set(
            0,
            target,
            current_time,
            target_faerie,
            solo_set,
        );
        let secondary_ok = self.leftover_choose_best_slot_ready_with_optional_solo_set(
            1,
            target,
            current_time,
            target_faerie,
            solo_set,
        );

        // Manual weapon-slot toggle (command residual).
        if self.active_weapon_slot == 2 {
            // TERTIARY is intentionally not an auto-choice candidate.  This
            // handles an explicit selected/locked manual weapon only.
            let tertiary_ok = self.tertiary_weapon.as_ref().is_some_and(|w| {
                solo_set.map_or_else(
                    || self.weapon_ready_vs_target_bonused(w, current_time, target_faerie),
                    |set| {
                        self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                            2,
                            w,
                            current_time,
                            target_faerie,
                            set,
                        )
                    },
                ) && self.can_target_with_slot_and_solo_set(target, w, Some(2), solo_set)
                    && self.is_slot_within_target_pitch(2, target)
                    && !self.leftover_choose_best_eliminates_zero_damage(2, target)
            });
            if tertiary_ok {
                return Some(2);
            }
            return None;
        }

        if !primary_ok && !secondary_ok {
            if primary_valid || secondary_valid {
                return self.leftover_choose_best_backup_slot(
                    target,
                    primary_valid,
                    secondary_valid,
                );
            }
            return None;
        }

        // C++ WeaponSet.cpp:869-877 PreferredAgainst override: a matching weapon
        // is always chosen (merely reloading still counts as ready) regardless of
        // which slot fired last; the current slot never biases chooseBest.
        // Primary wins ties because C++ walks slots backwards and `damage >= best`.
        if self.ini_preferred_slot_usable(0, target) {
            return Some(0);
        }
        if self.ini_preferred_slot_usable(1, target) {
            return Some(1);
        }

        if self.active_weapon_slot == 1 {
            // Explicit secondary (flashbang / TOW) even if AutoChoose is NONE.
            let secondary_explicit = self.secondary_weapon.as_ref().is_some_and(|w| {
                solo_set.map_or_else(
                    || self.weapon_ready_vs_target_bonused(w, current_time, target_faerie),
                    |set| {
                        self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                            1,
                            w,
                            current_time,
                            target_faerie,
                            set,
                        )
                    },
                ) && self.can_target_with_slot_and_solo_set(target, w, Some(1), solo_set)
                    && self.is_slot_within_target_pitch(1, target)
                    && !self.leftover_choose_best_eliminates_zero_damage(1, target)
            });
            if secondary_explicit {
                return Some(1);
            }
            if primary_ok {
                return Some(0);
            }
            return None;
        }

        let target_is_structure =
            target.object_type == ObjectType::Building || target.is_kind_of(KindOf::Structure);
        let target_is_infantry = target.is_kind_of(KindOf::Infantry);
        let target_is_vehicle =
            target.is_kind_of(KindOf::Vehicle) && !target.is_kind_of(KindOf::Aircraft);
        let target_is_air = target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target;

        // C++ chooseBestWeaponForTarget compares estimateWeaponDamage
        // (armor-adjusted), not raw PrimaryDamage.
        let primary_damage = self.estimated_slot_damage_vs(0, target);
        let secondary_damage = self.estimated_slot_damage_vs(1, target);

        // SCUD residual: PreferredAgainst SECONDARY INFANTRY (toxin warhead)
        // even though secondary primary-damage is lower than explosive.
        let scud_prefer_toxin =
            crate::game_logic::host_scud_launcher::scud_prefer_secondary_vs_infantry(
                crate::game_logic::host_scud_launcher::is_scud_launcher_template(
                    &self.template_name,
                ),
                target_is_infantry,
            );

        // Quad Cannon residual: airborne targets prefer AA secondary slot.
        let quad_prefer_aa = self.authors_quad_cannon_gun() && target_is_air;

        // Avenger residual: airborne targets prefer the authored air-laser
        // SECONDARY (WeaponSet SECONDARY AvengerAirLaserDummy), keyed on the
        // WeaponTemplate like C++ chooseBestWeaponForTarget, not template name.
        let avenger_prefer_aa = crate::game_logic::host_avenger::avenger_prefer_air_laser(
            self.authored_weapon_name_for_slot(1)
                == Some(crate::game_logic::host_avenger::AVENGER_AIR_LASER_DUMMY),
            target_is_air,
        );

        // Humvee residual: airborne targets prefer TOW when authored HumveeMissileWeapon(/Air).
        let humvee_prefer_aa = {
            use crate::game_logic::host_humvee::{
                HUMVEE_MISSILE_WEAPON, HUMVEE_MISSILE_WEAPON_AIR,
            };
            target_is_air
                && (self.weapon_name_for_slot(1).is_some_and(|w| {
                    w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON)
                        || w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON_AIR)
                }) || self
                    .weapon_name_for_slot(2)
                    .is_some_and(|w| w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON_AIR)))
        };

        if secondary_ok {
            if scud_prefer_toxin || quad_prefer_aa || avenger_prefer_aa || humvee_prefer_aa {
                return Some(1);
            }
            // PreferredAgainst residual by target kind + relative damage.
            if target_is_structure && (secondary_damage >= primary_damage || !primary_ok) {
                return Some(1);
            }
            if target_is_infantry && (secondary_damage > primary_damage || !primary_ok) {
                // FlashBang residual (35 > 5). Neutron secondary damage is 1.0 so
                // only wins here when primary cannot fire unless slot-locked.
                return Some(1);
            }
            if target_is_vehicle && (secondary_damage > primary_damage || !primary_ok) {
                // TOW residual (30 > 10 Humvee gun).
                return Some(1);
            }
        }

        // Default / alternate: primary first, then secondary if only it is ready.
        // TERTIARY intentionally is never chosen here: retail Comanche rocket
        // pods declare `AutoChooseSources = TERTIARY NONE`.
        if primary_ok {
            Some(0)
        } else if secondary_ok {
            Some(1)
        } else {
            None
        }
    }

    /// WeaponSet.cpp:793-943. PreferMostDamage considers every legal slot,
    /// keeps a backup for approach/reload, and gives PRIMARY the damage tie.
    pub(in crate::game_logic) fn select_authored_combat_weapon_slot(
        &self,
        row: &super::selected_weapon_set::WeaponRow,
        target: &Object,
        current_time: f32,
        command_source: u32,
        bonus_fields: impl Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
    ) -> Option<u8> {
        let policy = row.choice()?;
        let frame = (current_time * 30.0).round() as u32;
        let slots = std::array::from_fn(|index| {
            let slot = index as u8;
            let rule = row.native_rule(slot)?;
            self.weapon_slot(slot)?;
            Some(WeaponSlotSelectionFacts {
                command_source_mask: policy.command_source_mask(slot).unwrap_or(u32::MAX),
                anti_mask: rule.get_anti_mask(),
                damage_type: rule.damage_type,
                auto_reloads_clip: rule.get_auto_reloads_clip(),
                preferred_against_mask: policy.preferred_against_mask(slot).unwrap_or(0),
            })
        });
        let query = WeaponSelectionQuery {
            criteria: WeaponChoiceCriteria::PreferMostDamage,
            command_source: main_command_source_type(command_source),
            current_weapon_locked: self.weapon_lock_type != WeaponLockType::NotLocked,
            victim: Some(WeaponSelectionVictimFacts {
                anti_mask: target.weapon_target_anti_mask(),
                kind_of_mask: target.kind_of_cpp_mask(),
            }),
            slots,
        };
        let mut host = MainWeaponSelectionHost {
            source: self,
            target,
            current_time,
            frame,
            bonus_fields: &bonus_fields,
        };
        match evaluate_weapon_selection(query, &mut host) {
            WeaponSelectionDecision::Victim {
                slot_to_commit,
                found: true,
            } => Some(slot_to_commit as u8),
            WeaponSelectionDecision::Victim { found: false, .. } => None,
            WeaponSelectionDecision::LockedCurrentWeapon => Some(self.weapon_lock_slot),
            WeaponSelectionDecision::ResetPrimaryForGround => Some(0),
        }
    }

    /// Leftover chooseBest fitness: AutoChoose + OUT_OF_AMMO+!autoReload
    /// + anti-mask + pitch + zero-damage.
    fn leftover_choose_best_slot_valid(&self, slot: u8, target: &Object) -> bool {
        if !self.thing.template.slot_allows_auto_choose(slot) {
            return false;
        }
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        // C++ WeaponSet.cpp:834-836 / leftover weapon_set.rs:732-737 —
        // empty clip that does not AutoReloadsClip is skipped entirely
        // (not even backup). Live maps that to weapon_has_ammo_for_shot
        // (HostReloadType::Manual | ReturnToBase + ammo == 0).
        if !self.selected_slot_has_ammo_for_shot(slot, weapon) {
            return false;
        }
        // C++ WeaponSet.cpp:826-833: chooseBest elimination is anti-mask only.
        // The isWithinAttackRange check is deliberately commented out in C++
        // ("Being out of range does not mean this weapon can not affect the
        // target!") — the attack machine approaches out-of-range victims.
        if !self.weapon_allows_target_anti_mask(
            weapon,
            Some(slot),
            target.weapon_target_anti_mask(),
        ) {
            return false;
        }
        if !self.is_slot_within_target_pitch(slot, target) {
            return false;
        }
        !self.leftover_choose_best_eliminates_zero_damage(slot, target)
    }

    /// Leftover chooseBest ready: valid + READY_TO_FIRE, turret-aim demotes.
    fn leftover_choose_best_slot_ready(
        &self,
        slot: u8,
        target: &Object,
        current_time: f32,
        target_faerie: bool,
    ) -> bool {
        self.leftover_choose_best_slot_ready_with_optional_solo_set(
            slot,
            target,
            current_time,
            target_faerie,
            None,
        )
    }

    fn leftover_choose_best_slot_ready_with_optional_solo_set(
        &self,
        slot: u8,
        target: &Object,
        current_time: f32,
        target_faerie: bool,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        if !self.leftover_choose_best_slot_valid(slot, target) {
            return false;
        }
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        let status_ready = solo_set.map_or_else(
            || self.weapon_ready_vs_target_bonused(weapon, current_time, target_faerie),
            |set| {
                self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                    slot,
                    weapon,
                    current_time,
                    target_faerie,
                    set,
                )
            },
        );
        let turret_aiming = self.is_weapon_slot_on_turret_and_aiming_at_target(slot, target);
        status_ready && !turret_aiming
    }

    fn leftover_choose_best_eliminates_zero_damage(&self, slot: u8, target: &Object) -> bool {
        let damage = self.estimated_slot_damage_vs(slot, target);
        let damage_type = self
            .leftover_slot_damage_type(slot)
            .unwrap_or(generals_sim::damage::DamageType::Explosion);
        !weapon_damage_is_eligible(damage, damage_type)
    }

    fn leftover_slot_damage_type(&self, slot: u8) -> Option<generals_sim::damage::DamageType> {
        if let Some(rule) = self.selected_native_weapon_rule(slot) {
            return Some(rule.damage_type);
        }
        let name = self.weapon_name_for_slot(slot)?;
        if name.is_empty() {
            return None;
        }
        gamelogic::weapon::with_weapon_store(|store| {
            store
                .find_weapon_template(name)
                .map(|wt| wt.get_damage_type())
        })
        .ok()
        .flatten()
    }

    /// Leftover PreferMostDamage backup: preferred first, then highest estimate.
    /// Primary wins ties (`damage >= best` while walking slots backwards).
    fn leftover_choose_best_backup_slot(
        &self,
        target: &Object,
        primary_valid: bool,
        secondary_valid: bool,
    ) -> Option<u8> {
        if self.ini_preferred_slot_usable(0, target) {
            return Some(0);
        }
        if self.ini_preferred_slot_usable(1, target) {
            return Some(1);
        }
        match (primary_valid, secondary_valid) {
            (true, true) => {
                let primary = self.estimated_slot_damage_vs(0, target);
                let secondary = self.estimated_slot_damage_vs(1, target);
                if secondary > primary {
                    Some(1)
                } else {
                    Some(0)
                }
            }
            (true, false) => Some(0),
            (false, true) => Some(1),
            (false, false) => None,
        }
    }

    /// Leftover chooseBest no-victim: lock keeps slot, else PRIMARY.
    pub fn leftover_choose_best_ground_slot(&self) -> u8 {
        if self.weapon_lock_type != WeaponLockType::NotLocked {
            self.weapon_lock_slot
        } else {
            WeaponSlotType::Primary as u8
        }
    }

    /// Leftover chooseBest no-victim: unlocked units reset PRIMARY.
    pub fn leftover_choose_best_reset_primary_for_ground(&mut self) {
        if self.weapon_lock_type == WeaponLockType::NotLocked {
            self.set_active_weapon_slot(WeaponSlotType::Primary as u8);
        }
    }

    /// C++ `WeaponTemplate::isContactWeapon` (Weapon.cpp:531): authored
    /// attack range only, from the selected rule or the live WeaponStore
    /// template for this slot. No name heuristic (hq-2qedt.45/.50).
    pub(in crate::game_logic) fn is_slot_contact_weapon(&self, slot: u8) -> bool {
        if let Some(rule) = self.selected_native_weapon_rule(slot) {
            return rule.is_contact_weapon();
        }
        let Some(name) = self.authored_weapon_name_for_slot(slot) else {
            return false;
        };
        crate::game_logic::weapon_bootstrap::with_host_weapon_store(|store| {
            store
                .find_weapon_template(name)
                .map(|wt| wt.is_contact_weapon())
        })
        .ok()
        .flatten()
        .unwrap_or(false)
    }

    /// Leftover `Weapon::isWithinTargetPitch` via leftover-backed loft limits.
    fn is_slot_within_target_pitch(&self, slot: u8, victim: &Object) -> bool {
        if let Some(rule) = self.selected_native_weapon_rule(slot) {
            return self.is_native_weapon_within_target_pitch(&rule, victim);
        }
        if self.is_slot_contact_weapon(slot) {
            return true;
        }
        // Pitch belongs to this concrete WeaponSet entry. The legacy
        // secondary-name fallback is not an authored SECONDARY declaration.
        let name = self.authored_weapon_name_for_slot(slot).unwrap_or("");
        let limits =
            crate::game_logic::weapon_bootstrap::host_target_pitch_limits_for_weapon_name(name);
        self.is_within_target_pitch_limits(victim, limits)
    }

    pub(super) fn is_native_weapon_within_target_pitch(
        &self,
        rule: &generals_sim::weapon::WeaponDefinition,
        victim: &Object,
    ) -> bool {
        use crate::game_logic::weapon_bootstrap::{HostTargetPitchLimits, normalize_pitch_radians};

        // Weapon.cpp:2757: contact weapons do not apply pitch limits.
        rule.is_contact_weapon()
            || self.is_within_target_pitch_limits(
                victim,
                HostTargetPitchLimits {
                    min_pitch: normalize_pitch_radians(rule.min_target_pitch),
                    max_pitch: normalize_pitch_radians(rule.max_target_pitch),
                },
            )
    }

    fn is_within_target_pitch_limits(
        &self,
        victim: &Object,
        limits: crate::game_logic::weapon_bootstrap::HostTargetPitchLimits,
    ) -> bool {
        let src = self.get_position();
        let tgt = victim.get_position();
        let src_half = (*self.geometry_info()).height.max(0.0) * 0.5;
        let tgt_above = (*victim.geometry_info()).max_height_above_position();
        let tgt_below = (*victim.geometry_info()).height.max(0.0) * 0.5;
        crate::game_logic::weapon_bootstrap::is_pitch_within_limits_geom(
            src, tgt, &limits, src_half, tgt_above, tgt_below,
        )
    }

    /// C++ AIUpdateInterface checks the first turret controlling this weapon.
    pub fn is_weapon_slot_on_turret_and_aiming_at_target(&self, slot: u8, victim: &Object) -> bool {
        let turret = match self.which_turret_for_weapon_slot(slot) {
            TurretType::Primary => Some(&self.turret_ai),
            TurretType::Secondary => self.alt_turret_ai.as_ref(),
            TurretType::Invalid => None,
        };
        turret.is_some_and(|turret| {
            turret.turret_substate == TurretSubState::Aim
                && turret.turret_target_id == Some(victim.id)
        })
    }

    /// C++ `AIUpdateInterface::isWeaponSlotOnTurret*` loops every TurretAI
    /// (AIUpdate.cpp:711-720); true when any turret controls `slot`.
    pub fn is_weapon_slot_on_turret(&self, slot: u8) -> bool {
        self.which_turret_for_weapon_slot(slot) != TurretType::Invalid
    }

    /// C++ `AIUpdateInterface::getWhichTurretForWeaponSlot` (AIUpdate.cpp:756-770):
    /// First authored turret whose controlled weapon slots include this slot.
    pub fn which_turret_for_weapon_slot(&self, slot: u8) -> TurretType {
        fn controls(mask: u32, slot: u8) -> bool {
            slot < 3 && (mask & (1u32 << slot)) != 0
        }
        if (self.turret_runtime.has_authored_turret || self.turret_ai.turret_enabled)
            && controls(self.turret_runtime.controlled_weapon_slots, slot)
        {
            return TurretType::Primary;
        }
        self.alt_turret_runtime
            .as_ref()
            .filter(|alt| alt.has_authored_turret && controls(alt.controlled_weapon_slots, slot))
            .map_or(TurretType::Invalid, |_| TurretType::Secondary)
    }

    /// C++ WeaponSet.cpp:869-877 — PreferredAgainst KindOf match, ready unless
    /// the clip is empty (`OUT_OF_AMMO`). AutoChoose NONE slots stay button-only.
    fn ini_preferred_slot_usable(&self, slot: u8, target: &Object) -> bool {
        if !self.thing.template.slot_allows_auto_choose(slot) {
            return false;
        }
        if !self
            .thing
            .template
            .slot_preferred_against(slot, |kind| target.is_kind_of(kind))
        {
            return false;
        }
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        // C++ PreferredAgainst leg (WeaponSet.cpp:869-877) magnifies damage and
        // range; it never applies an in-range veto either.
        if !self.weapon_allows_target_anti_mask(
            weapon,
            Some(slot),
            target.weapon_target_anti_mask(),
        ) {
            return false;
        }
        if !self.is_slot_within_target_pitch(slot, target) {
            return false;
        }
        if self.leftover_choose_best_eliminates_zero_damage(slot, target) {
            return false;
        }
        !(weapon.clip_size > 0 && weapon.ammo == Some(0) && !weapon.reloading_clip)
    }

    /// C++ `Weapon::estimateWeaponDamage` for one live slot vs a victim.
    fn estimated_slot_damage_vs(&self, slot: u8, target: &Object) -> f32 {
        if self.weapon_slot(slot).is_none() {
            return 0.0;
        }
        if let Some(rule) = self.borrow_selected_native_weapon_rule(slot) {
            return Self::estimate_native_weapon_damage(rule, target, rule.primary_damage);
        }
        let name = self.weapon_name_for_slot(slot).unwrap_or("");
        let Some((damage_type, est)) =
            crate::game_logic::weapon_bootstrap::host_estimate_named_weapon(name)
        else {
            // Programmatic compatibility weapons already carry instantiated
            // stats. With no WeaponTemplate row their C++ default damage type is
            // EXPLOSION, so they remain eligible rather than estimating as zero.
            let Some(weapon) = self.weapon_slot(slot) else {
                return 0.0;
            };
            let est = generals_sim::weapon::WeaponDamageEstimate {
                primary_damage: weapon.damage,
                ..Default::default()
            };
            let victim = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
                target,
                target.garrison_count() as u32,
                crate::game_logic::armor::adjust_damage(
                    target,
                    crate::game_logic::armor::map_store_damage_type(
                        generals_sim::damage::DamageType::Explosion,
                    ),
                    1.0,
                ),
            );
            return generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim));
        };
        let dt = crate::game_logic::armor::map_store_damage_type(damage_type);
        let victim = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            target,
            target.garrison_count() as u32,
            crate::game_logic::armor::adjust_damage(target, dt, 1.0),
        );
        generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim))
    }

    fn estimate_native_weapon_damage(
        rule: &generals_sim::weapon::WeaponDefinition,
        target: &Object,
        primary_damage: f32,
    ) -> f32 {
        let est =
            crate::game_logic::weapon_bootstrap::damage_estimate_from_rule(rule, primary_damage);
        let victim = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            target,
            target.garrison_count() as u32,
            crate::game_logic::armor::adjust_damage(
                target,
                crate::game_logic::armor::map_store_damage_type(rule.damage_type),
                1.0,
            ),
        );
        generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim))
    }

    /// Residual seconds-only adapter for ShareWeaponReloadTime. Authored
    /// commits copy their explicit source slot's integer deadline directly.
    pub fn sync_shared_weapon_reload(&mut self) {
        self.sync_shared_weapon_reload_with_optional_solo_set(None, None);
    }

    pub(crate) fn sync_shared_weapon_reload_with_solo_set(
        &mut self,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) {
        self.sync_shared_weapon_reload_with_optional_solo_set(Some(solo_set), None);
    }

    fn sync_shared_weapon_reload_with_optional_solo_set(
        &mut self,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) {
        if !self.thing.template.share_weapon_reload_time {
            return;
        }
        // Authored commits copy from their explicit firing slot before tracker
        // bookkeeping. Never infer the source from timestamps or recopy here.
        if (0..3).any(|slot| {
            self.weapon_slot(slot)
                .is_some_and(|weapon| weapon.frame_clock_active)
        }) {
            return;
        }
        let rates = owned_rof.copied().unwrap_or_else(|| {
            [solo_set.map_or_else(
                || self.weapon_bonus_fields().2,
                |set| self.weapon_bonus_fields_with_solo_set(set).2,
            ); 3]
        });
        let mut latest = f32::NEG_INFINITY;
        let mut firing_slot = 0u8;
        for slot in [0u8, 1, 2] {
            if let Some(weapon) = self.weapon_slot(slot) {
                if weapon.last_fire_time >= latest {
                    latest = weapon.last_fire_time;
                    firing_slot = slot;
                }
            }
        }
        if !latest.is_finite() {
            return;
        }
        let firing_interval = {
            let weapon = match self.weapon_slot(firing_slot) {
                Some(weapon) => weapon,
                None => return,
            };
            let name = self.weapon_name_for_slot(firing_slot);
            self.live_reload_interval(weapon, name, rates[firing_slot as usize])
        };
        let next_ready =
            crate::game_logic::weapon_bootstrap::shared_next_ready_time(latest, firing_interval);
        // C++ `weapon->setStatus(RELOADING_CLIP)` / `BETWEEN_FIRING_SHOTS`
        // on every slot *before* ready checks re-read status.
        let firing_reloading = self.weapon_slot(firing_slot).is_some_and(|weapon| {
            weapon.reloading_clip || (weapon.clip_size > 0 && weapon.ammo == Some(0))
        });
        for slot in [0u8, 1, 2] {
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.reloading_clip = firing_reloading;
            }
        }
        let mut stamp = [None; 3];
        for slot in [0u8, 1, 2] {
            if let Some(weapon) = self.weapon_slot(slot) {
                let name = self.weapon_name_for_slot(slot);
                let interval = self.live_reload_interval(weapon, name, rates[slot as usize]);
                stamp[slot as usize] = Some(
                    crate::game_logic::weapon_bootstrap::last_fire_time_matching_shared_ready(
                        next_ready, interval,
                    ),
                );
            }
        }
        for slot in [0u8, 1, 2] {
            if let (Some(last_fire), Some(weapon)) =
                (stamp[slot as usize], self.weapon_slot_mut(slot))
            {
                weapon.last_fire_time = last_fire;
            }
        }
    }

    pub(super) fn copy_authored_weapon_deadline(&mut self, source_slot: u8, reloading: bool) {
        if !self.thing.template.share_weapon_reload_time {
            return;
        }
        let Some(source) = self.weapon_slot(source_slot) else {
            return;
        };
        let deadline = source.next_fire_frame;
        for slot in 0..3 {
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.next_fire_frame = deadline;
                weapon.frame_clock_active = true;
                weapon.reloading_clip = reloading;
                weapon.frame_clock_status = if reloading {
                    WeaponFireStatus::ReloadingClip
                } else {
                    WeaponFireStatus::BetweenFiringShots
                };
            }
        }
    }

    /// Run the WeaponSet callback immediately after one condition bit changes.
    pub(crate) fn on_owned_weapon_bonus_change(
        &mut self,
        frame: u32,
        rates: &[f32; 3],
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        let current_time = frame as f32 / 30.0;
        for slot in [0u8, 1, 2] {
            if let Some(rule) = self.selected_native_weapon_rule(slot) {
                let Some(weapon) = self.weapon_slot(slot) else {
                    continue;
                };
                let status = weapon.frame_status_at(frame);
                let waiting = matches!(
                    status,
                    WeaponFireStatus::BetweenFiringShots | WeaponFireStatus::ReloadingClip
                );
                if waiting {
                    let delay = Self::authored_weapon_delay_frames(
                        &rule,
                        status == WeaponFireStatus::ReloadingClip,
                        rates[slot as usize],
                        Some(random),
                    );
                    self.weapon_slot_mut(slot).unwrap().next_fire_frame = frame.wrapping_add(delay);
                    self.weapon_slot_mut(slot).unwrap().reload_started_frame = frame;
                    // C++ bonus callback propagates RELOADING_CLIP even if the
                    // initiating slot was BETWEEN_FIRING_SHOTS. Later slots
                    // observe that mutation in WeaponSet's source order.
                    self.copy_authored_weapon_deadline(slot, true);
                }
                let weapon = self.weapon_slot_mut(slot).unwrap();
                weapon.frame_clock_active = true;
                weapon.last_bonus_rof = rates[slot as usize];
                continue;
            }
            let Some(weapon) = self.weapon_slot(slot) else {
                continue;
            };
            let previous = if weapon.last_bonus_rof > 0.0 {
                weapon.last_bonus_rof
            } else {
                1.0
            };
            let waiting = self.slot_waiting_on_bonus_delay(
                weapon,
                self.weapon_name_for_slot(slot),
                current_time,
                previous,
            );
            if waiting {
                let interval = self.live_reload_interval(
                    weapon,
                    self.weapon_name_for_slot(slot),
                    rates[slot as usize],
                );
                if self.thing.template.share_weapon_reload_time {
                    let next_ready = current_time + interval;
                    let stamps: [Option<f32>; 3] = std::array::from_fn(|index| {
                        let sibling = self.weapon_slot(index as u8)?;
                        let sibling_interval = self.live_reload_interval(
                            sibling,
                            self.weapon_name_for_slot(index as u8),
                            rates[index],
                        );
                        Some(crate::game_logic::weapon_bootstrap::last_fire_time_matching_shared_ready(
                            next_ready, sibling_interval,
                        ))
                    });
                    for index in 0..3 {
                        if let (Some(stamp), Some(sibling)) =
                            (stamps[index], self.weapon_slot_mut(index as u8))
                        {
                            sibling.last_fire_time = stamp;
                            sibling.reloading_clip = true;
                        }
                    }
                } else if let Some(weapon) = self.weapon_slot_mut(slot) {
                    weapon.last_fire_time = current_time;
                }
            }
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.last_bonus_rof = rates[slot as usize];
            }
        }
    }

    /// C++ `Weapon::onWeaponBonusChange` (Weapon.cpp:1935-1974).
    ///
    /// When RATE_OF_FIRE changes while a slot is still RELOADING_CLIP or
    /// BETWEEN_FIRING_SHOTS, C++ restarts that wait from *now* with the new
    /// bonus delay. ShareWeaponReloadTime then copies the new next-shot stamp
    /// and RELOADING_CLIP onto every sibling (1961-1972).
    pub(in crate::game_logic::object) fn apply_weapon_bonus_rof_restart(
        &mut self,
        current_time: f32,
    ) {
        self.apply_weapon_bonus_rof_restart_with_optional_solo_set(current_time, None);
    }

    pub(crate) fn apply_weapon_bonus_rof_restart_with_solo_set(
        &mut self,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) {
        self.apply_weapon_bonus_rof_restart_with_optional_solo_set(current_time, Some(solo_set));
    }

    pub(crate) fn apply_weapon_bonus_rof_restart_with_optional_solo_set(
        &mut self,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) {
        let rof = solo_set.map_or_else(
            || self.weapon_bonus_fields().2,
            |set| self.weapon_bonus_fields_with_solo_set(set).2,
        );
        self.apply_weapon_bonus_rof_restart_with_rates(current_time, &[rof; 3]);
    }

    pub(super) fn apply_weapon_bonus_rof_restart_with_rates(
        &mut self,
        current_time: f32,
        rates: &[f32; 3],
    ) {
        let mut restart_slots = [false; 3];
        let mut any_restart = false;
        // Authored condition callbacks own restarts and session RNG. Observing
        // readiness/status must not synthesize a second, lazy callback.
        for slot in [0u8, 1, 2] {
            let Some(weapon) = self.weapon_slot(slot) else {
                continue;
            };
            if weapon.frame_clock_active || self.selected_native_weapon_rule(slot).is_some() {
                continue;
            }
            let prev = if weapon.last_bonus_rof <= 0.0 {
                1.0
            } else {
                weapon.last_bonus_rof
            };
            if (prev - rates[slot as usize]).abs() <= 1e-4 {
                continue;
            }
            let name = self.weapon_name_for_slot(slot);
            if self.slot_waiting_on_bonus_delay(weapon, name, current_time, prev) {
                restart_slots[slot as usize] = true;
                any_restart = true;
            }
        }
        if any_restart {
            let share = self.thing.template.share_weapon_reload_time;
            for slot in [0u8, 1, 2] {
                if let Some(weapon) = self.weapon_slot_mut(slot) {
                    if share || restart_slots[slot as usize] {
                        weapon.last_fire_time = current_time;
                        if share {
                            weapon.reloading_clip = true;
                        }
                    }
                }
            }
        }
        for slot in [0u8, 1, 2] {
            if self
                .weapon_slot(slot)
                .is_some_and(|weapon| weapon.frame_clock_active)
            {
                continue;
            }
            if let Some(weapon) = self.weapon_slot_mut(slot) {
                weapon.last_bonus_rof = rates[slot as usize];
            }
        }
    }

    /// True when this slot is still inside a C++ RELOADING_CLIP / BETWEEN wait
    /// measured with `prev_rof`. Never-fired `last_fire_time == 0` is READY,
    /// not BETWEEN (C++ starts OUT_OF_AMMO then reloads to READY).
    fn slot_waiting_on_bonus_delay(
        &self,
        weapon: &Weapon,
        name: Option<&str>,
        current_time: f32,
        prev_rof: f32,
    ) -> bool {
        let clip_wait = weapon.reloading_clip || (weapon.clip_size > 0 && weapon.ammo == Some(0));
        if !clip_wait && weapon.last_fire_time <= 0.0 && self.last_fire_frame == 0 {
            return false;
        }
        let interval = self.live_reload_interval(weapon, name, prev_rof);
        current_time - weapon.last_fire_time < interval - 1e-6
    }

    pub fn weapon_slot(&self, slot: u8) -> Option<&Weapon> {
        match slot {
            0 => self.weapon.as_ref(),
            1 => self.secondary_weapon.as_ref(),
            2 => self.tertiary_weapon.as_ref(),
            _ => None,
        }
    }

    pub fn weapon_slot_mut(&mut self, slot: u8) -> Option<&mut Weapon> {
        match slot {
            0 => self.weapon.as_mut(),
            1 => self.secondary_weapon.as_mut(),
            2 => self.tertiary_weapon.as_mut(),
            _ => None,
        }
    }

    /// C++ PartitionManager::getRelativeAngle2D residual to a world position.

    /// Normalize angle to (-PI, PI].
    pub fn normalize_angle_rad(a: f32) -> f32 {
        let mut x = a % (std::f32::consts::TAU);
        if x > std::f32::consts::PI {
            x -= std::f32::consts::TAU;
        } else if x <= -std::f32::consts::PI {
            x += std::f32::consts::TAU;
        }
        x
    }

    /// C++ TurretAI::friend_turnTowardsAngle residual.
    ///
    /// `desired_rel_rad` is desired world-relative aim angle of the body-to-target
    /// relative heading; host stores turret yaw in degrees absolute-ish residual
    /// matching Strategy Center path (body-relative when body ori is applied).
    /// Returns true when |angle - desired| <= rel_thresh.
    pub fn turn_turret_towards_angle_rad(
        &mut self,
        desired_rel_rad: f32,
        rate_modifier: f32,
        rel_thresh: f32,
    ) -> bool {
        let desired = Self::normalize_angle_rad(desired_rel_rad);
        let orig = self.turret_ai.turret_angle_deg.to_radians();
        let mut actual = Self::normalize_angle_rad(orig);
        let turn_rate = (self.turret_ai.turret_turn_rate_rad * rate_modifier.max(0.0)).max(0.0);
        let angle_diff = Self::normalize_angle_rad(desired - actual);
        if angle_diff.abs() < turn_rate {
            actual = desired;
            self.turret_ai.turret_rotating = false;
        } else {
            if angle_diff > 0.0 {
                actual += turn_rate;
            } else {
                actual -= turn_rate;
            }
            actual = Self::normalize_angle_rad(actual);
            self.turret_ai.turret_rotating = true;
        }
        self.turret_ai.turret_angle_deg = actual.to_degrees();
        let aligned = Self::normalize_angle_rad(actual - desired).abs() <= rel_thresh.max(0.0);
        aligned
    }

    /// C++ TurretAI::setTurretTargetObject residual (object-local).

    /// C++ TurretAI::friend_turnTowardsPitch residual.
    pub fn turn_turret_towards_pitch_rad(
        &mut self,
        desired_pitch_rad: f32,
        rate_modifier: f32,
    ) -> bool {
        let desired = Self::normalize_angle_rad(desired_pitch_rad);
        let mut actual = Self::normalize_angle_rad(self.turret_ai.turret_pitch_deg.to_radians());
        let pitch_rate = (self.turret_ai.turret_turn_rate_rad * rate_modifier.max(0.0)).max(0.0);
        let diff = Self::normalize_angle_rad(desired - actual);
        if diff.abs() < pitch_rate {
            actual = desired;
        } else if diff > 0.0 {
            actual = Self::normalize_angle_rad(actual + pitch_rate);
        } else {
            actual = Self::normalize_angle_rad(actual - pitch_rate);
        }
        self.turret_ai.turret_pitch_deg = actual.to_degrees();
        let aligned = Self::normalize_angle_rad(actual - desired).abs() <= 1e-4;
        aligned
    }

    pub fn set_turret_target_object(&mut self, victim: Option<ObjectId>, force_attacking: bool) {
        if !self.turret_ai.turret_enabled {
            return;
        }
        self.turret_runtime.target_pos = None;
        self.turret_runtime.victim_team = None;
        match victim {
            None => {
                self.turret_ai.turret_target_id = None;
                self.turret_ai.turret_force_attacking = false;
                if matches!(
                    self.turret_ai.turret_substate,
                    TurretSubState::Aim | TurretSubState::Fire
                ) {
                    self.turret_ai.turret_substate = TurretSubState::Hold;
                }
            }
            Some(id) => {
                self.turret_ai.turret_target_id = Some(id);
                self.turret_ai.turret_force_attacking = force_attacking;
                if !matches!(
                    self.turret_ai.turret_substate,
                    TurretSubState::Aim | TurretSubState::Fire
                ) {
                    self.turret_ai.turret_substate = TurretSubState::Aim;
                }
            }
        }
    }

    /// C++ TurretAI::isTryingToAimAtTarget residual.
    pub fn is_trying_to_aim_at_target(&self, victim: ObjectId) -> bool {
        self.turret_ai.turret_substate == TurretSubState::Aim
            && self.turret_ai.turret_target_id == Some(victim)
    }

    pub fn relative_angle_2d_to(&self, target_pos: Vec3) -> f32 {
        crate::game_logic::weapon_bootstrap::relative_angle_2d(
            self.get_position(),
            self.get_orientation(),
            target_pos,
        )
    }

    /// Resolve AcceptableAimDelta for the active/named weapon slot (radians).
    pub fn aim_delta_for_slot(&self, slot: u8) -> f32 {
        if let Some(rule) = self.selected_native_weapon_rule(slot) {
            return rule.aim_delta;
        }
        let name = self.weapon_name_for_slot(slot);
        name.map(crate::game_logic::weapon_bootstrap::host_aim_delta_for_weapon_name)
            .unwrap_or(crate::game_logic::weapon_bootstrap::AIM_DELTA_REL_THRESH_RAD)
    }

    /// C++ AIStates aim gate: facing within AcceptableAimDelta of target.
    pub fn is_aimed_at_position(&self, target_pos: Vec3, slot: u8) -> bool {
        let aim = self.aim_delta_for_slot(slot);
        // Omni-fire residual (~180°): always aimed.
        if aim >= std::f32::consts::PI - 1e-3 {
            return true;
        }
        let rel = self.relative_angle_2d_to(target_pos);
        crate::game_logic::weapon_bootstrap::is_within_aim_delta(rel, aim)
    }

    /// C++ setLocomotorGoalOrientation residual: rotate toward target (in-place turn).
    ///
    /// `max_step_rad` caps per-call turn (default generous for host residual).
    /// Returns true when already within aim delta after the step.
    pub fn turn_toward_position(&mut self, target_pos: Vec3, slot: u8, max_step_rad: f32) -> bool {
        self.turn_toward_position_with_operation(
            target_pos,
            slot,
            max_step_rad,
            0,
            &mut Default::default(),
        )
    }

    pub fn turn_toward_position_with_operation(
        &mut self,
        target_pos: Vec3,
        slot: u8,
        max_step_rad: f32,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let aim = self.aim_delta_for_slot(slot);
        if aim >= std::f32::consts::PI - 1e-3 {
            return true;
        }
        let rel = self.relative_angle_2d_to(target_pos);
        if crate::game_logic::weapon_bootstrap::is_within_aim_delta(rel, aim) {
            return true;
        }
        let step = max_step_rad.max(0.0);
        let turn = rel.clamp(-step, step);
        let new_ori = self.get_orientation() + turn;
        self.set_orientation_with_effects(new_ori, operation_effects);
        let rel2 = self.relative_angle_2d_to(target_pos);
        crate::game_logic::weapon_bootstrap::is_within_aim_delta(rel2, aim)
    }

    /// C++ Weapon::getPreAttackDelay residual: whether PreAttackDelay applies this shot.
    pub fn pre_attack_delay_applies(
        &self,
        slot: u8,
        target_id: ObjectId,
        prefire: crate::game_logic::weapon_bootstrap::HostPrefireType,
        pre_delay: f32,
    ) -> bool {
        use crate::game_logic::weapon_bootstrap::HostPrefireType;
        if pre_delay <= 0.0 {
            return false;
        }
        let prefire_type = match prefire {
            HostPrefireType::PerShot => generals_sim::weapon::WeaponPrefireType::PrefirePerShot,
            HostPrefireType::PerAttack => generals_sim::weapon::WeaponPrefireType::PrefirePerAttack,
            HostPrefireType::PerClip => generals_sim::weapon::WeaponPrefireType::PrefirePerClip,
        };
        let weapon = self.weapon_slot(slot);
        generals_sim::weapon::WeaponPreFireFacts {
            prefire_type,
            // The caller already converted the authored/bonused positive delay
            // into seconds. Use one frame only as the nonzero marker; sim owns
            // whether the prefire class suppresses it.
            pre_attack_delay: 1,
            pre_attack_multiplier: 1.0,
            clip_size: weapon.map_or(0, |weapon| weapon.clip_size as i32),
            ammo_in_clip: weapon.map_or(i32::MAX, |weapon| {
                weapon.ammo.unwrap_or(weapon.clip_size).min(i32::MAX as u32) as i32
            }),
            consecutive_shots_at_target: if self.consecutive_shot_target == Some(target_id) {
                self.consecutive_shots_at_target.min(i32::MAX as u32) as i32
            } else {
                0
            },
            leech_range_weapon: false,
        }
        .evaluate_delay()
            > 0
    }

    /// Authored weapons expose their committed deadline. Only bare residual
    /// weapons project a nominal interval from the caller's frame.
    pub(crate) fn possible_next_shot_frame_for_slot(
        &self,
        slot: u8,
        frame: u32,
        target_has_faerie_fire: bool,
    ) -> u32 {
        self.possible_next_shot_frame_for_slot_with_optional_solo_set(
            slot,
            frame,
            target_has_faerie_fire,
            None,
            None,
        )
    }

    pub(crate) fn possible_next_shot_frame_for_slot_with_solo_set(
        &self,
        slot: u8,
        frame: u32,
        target_has_faerie_fire: bool,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> u32 {
        self.possible_next_shot_frame_for_slot_with_optional_solo_set(
            slot,
            frame,
            target_has_faerie_fire,
            Some(solo_set),
            None,
        )
    }

    pub(crate) fn possible_next_shot_frame_for_slot_with_owned_rof(
        &self,
        slot: u8,
        frame: u32,
        target_has_faerie_fire: bool,
        rates: &[f32; 3],
    ) -> u32 {
        self.possible_next_shot_frame_for_slot_with_optional_solo_set(
            slot,
            frame,
            target_has_faerie_fire,
            None,
            Some(rates),
        )
    }

    pub(super) fn possible_next_shot_frame_for_slot_with_optional_solo_set(
        &self,
        slot: u8,
        frame: u32,
        target_has_faerie_fire: bool,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) -> u32 {
        if let Some(weapon) = self
            .weapon_slot(slot)
            .filter(|weapon| weapon.frame_clock_active)
        {
            return weapon.next_fire_frame;
        }
        let delay = self.weapon_slot(slot).map_or(0.0, |weapon| {
            crate::game_logic::host_avenger::effective_reload_vs_target(
                self.live_reload_interval(
                    weapon,
                    self.weapon_name_for_slot(slot),
                    owned_rof
                        .map(|rates| rates[slot as usize])
                        .unwrap_or_else(|| {
                            solo_set.map_or_else(
                                || self.weapon_bonus_fields().2,
                                |set| self.weapon_bonus_fields_with_solo_set(set).2,
                            )
                        }),
                ),
                target_has_faerie_fire,
            )
        });
        frame.wrapping_add((delay * 30.0).ceil() as u32)
    }

    /// Record a successful discharge for PreAttackType PER_ATTACK bookkeeping
    /// plus the generic FiringTracker MEAN/FAST continuous-fire derivation.
    ///
    /// C++ has ONE FiringTracker::shotFired per shot (FiringTracker.cpp:60-160).
    /// Attackers owned by a specialized continuous-fire lane (gattling tank,
    /// minigunner, structure gattling) already had the shot's level/coast
    /// derived by the lane; they must call
    /// [`Object::finish_shot_after_specialized_tracker`] instead so
    /// the generic derivation cannot clobber the lane's deadline or level.
    pub fn record_shot_at_target(
        &mut self,
        target_id: Option<ObjectId>,
        logic_frame: u32,
        possible_next_shot_frame: u32,
    ) {
        self.record_shot_at_target_with_optional_solo_set(
            target_id,
            logic_frame,
            possible_next_shot_frame,
            None,
            None,
            None,
        );
    }

    pub(crate) fn record_shot_at_target_with_optional_solo_set(
        &mut self,
        target_id: Option<ObjectId>,
        logic_frame: u32,
        possible_next_shot_frame: u32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
        rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) {
        self.record_shot_engagement_bookkeeping(
            target_id,
            logic_frame,
            self.continuous_fire_coast_until_frame,
            solo_set,
            owned_rof,
        );
        if let Some(rule) = rule {
            self.continuous_fire_coast_until_frame = if rule.continuous_fire_coast_frames == 0 {
                0
            } else {
                possible_next_shot_frame.wrapping_add(rule.continuous_fire_coast_frames)
            };
            self.update_continuous_fire_with_thresholds(
                i64::from(rule.continuous_fire_one_shots_needed),
                i64::from(rule.continuous_fire_two_shots_needed),
            );
        } else {
            self.stamp_continuous_fire_coast(possible_next_shot_frame);
            self.update_continuous_fire_after_shot();
        }
    }

    /// Specialized lanes already completed the one canonical tracker update.
    /// Apply only PER_SHOT re-arm and shared reload synchronization.
    pub(crate) fn finish_shot_after_specialized_tracker(&mut self) {
        self.finish_shot_engagement();
    }

    pub(crate) fn finish_shot_after_specialized_tracker_with_solo_set(
        &mut self,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) {
        self.finish_shot_engagement_with_optional_solo_set(Some(solo_set), None);
    }

    pub(crate) fn finish_shot_after_specialized_tracker_with_owned_rof(
        &mut self,
        rates: &[f32; 3],
    ) {
        self.finish_shot_engagement_with_optional_solo_set(None, Some(rates));
    }

    fn finish_shot_engagement(&mut self) {
        self.finish_shot_engagement_with_optional_solo_set(None, None);
    }

    fn finish_shot_engagement_with_optional_solo_set(
        &mut self,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) {
        self.pre_attack_ready_at = 0.0;
        self.sync_shared_weapon_reload_with_optional_solo_set(solo_set, owned_rof);
    }

    fn record_shot_engagement_bookkeeping(
        &mut self,
        target_id: Option<ObjectId>,
        now: u32,
        pre_shot_coast_until_frame: u32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        owned_rof: Option<&[f32; 3]>,
    ) {
        // C++ FiringTracker.cpp:83-99: same victim, or a target switch inside
        // the coast window (pre-shot deadline, strict), keeps the count.
        let within_coast = now < pre_shot_coast_until_frame;
        if self.consecutive_shot_target == target_id || within_coast {
            self.consecutive_shots_at_target = self.consecutive_shots_at_target.saturating_add(1);
            self.consecutive_shot_target = target_id;
        } else {
            self.consecutive_shot_target = target_id;
            self.consecutive_shots_at_target = 1;
        }
        self.finish_shot_engagement_with_optional_solo_set(solo_set, owned_rof);
    }

    /// C++ FiringTracker continuous-fire MEAN/FAST residual (non-gattling path).
    /// Gattling buildings/tanks/minigunners overwrite level via specialized
    /// advance helpers and must not run this generic derivation.
    ///
    /// Demotion is C++ coolDown (FiringTracker.cpp:111-131, 286-322): straight
    /// to base AND restart — consecutive = 0, victim cleared.
    pub fn update_continuous_fire_after_shot(&mut self) {
        let one = self.continuous_fire_one_shots;
        let two = self.continuous_fire_two_shots;
        if one == 0 || one == u32::MAX || (two == u32::MAX && self.continuous_fire_level == 2) {
            return;
        }
        self.update_continuous_fire_with_thresholds(i64::from(one), i64::from(two));
    }

    fn update_continuous_fire_with_thresholds(&mut self, one: i64, two: i64) {
        let c = i64::from(self.consecutive_shots_at_target);

        let level = self.continuous_fire_level;
        let new_level = if level == 1 {
            if c < one {
                0
            } else if c > two {
                2
            } else {
                1
            }
        } else if level == 2 {
            if c < two { 0 } else { 2 }
        } else if c > one {
            1
        } else {
            0
        };
        self.continuous_fire_level = new_level;
        if new_level < level {
            // C++ coolDown (FiringTracker.cpp:319-321): "Start everything
            // over" — the demoting shot leaves no count and no victim.
            self.consecutive_shots_at_target = 0;
            self.consecutive_shot_target = None;
        }
    }

    /// Stamp ContinuousFireCoast deadline after a shot (C++ m_frameToStartCoolDown).
    pub fn stamp_continuous_fire_coast(&mut self, frame: u32) {
        self.continuous_fire_coast_until_frame = if self.continuous_fire_coast_frames == 0 {
            0
        } else {
            frame.wrapping_add(self.continuous_fire_coast_frames)
        };
    }

    /// C++ FiringTracker::update cool-down after ContinuousFireCoast idle.
    pub fn tick_continuous_fire_coast(
        &mut self,
        frame: u32,
        events: &mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
        health_events: &mut crate::game_logic::HostHealthEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.tick_fire_sound_loop(frame, events);
        let _ = frame;
        self.tick_subdual_damage(health_events, audio);
        // Authored cooldown condition edges require the receiving world's
        // GameData, inherited bonuses and RNG; its owner performs them next.
        if (0..3).any(|slot| self.selected_native_weapon_rule(slot).is_some()) {
            return;
        }
        let until = self.continuous_fire_coast_until_frame;
        // C++ FiringTracker.cpp:189: strict `now > m_frameToStartCooldown` —
        // the deadline frame itself is still cool-free; cool one frame later.
        if until == 0 || frame <= until {
            return;
        }
        // CPP update arms another 30 frames before coolDown. A spun-up
        // tracker retains that deadline; a second Base cooldown clears it.
        let was_spun_up = self.continuous_fire_level != 0;
        self.continuous_fire_level = 0;

        self.consecutive_shots_at_target = 0;
        self.consecutive_shot_target = None;

        self.continuous_fire_coast_until_frame = if was_spun_up {
            frame.wrapping_add(30)
        } else {
            0
        };
    }

    /// Stamp AutoReloadWhenIdle deadline after a shot (C++ m_frameToForceReload).
    /// C++ FiringTracker::shotFired reads the FIRED weapon's template each shot
    /// (`weaponFired->getAutoReloadWhenIdleFrames()`). A zero delay on that
    /// weapon does not fall back to the PRIMARY construct-time bind.
    pub fn stamp_auto_reload_when_idle(&mut self, frame: u32) {
        self.stamp_auto_reload_when_idle_from_slot(self.last_fire_slot, frame);
    }

    /// Bind the force-reload delay from the weapon that just fired.
    pub fn stamp_auto_reload_when_idle_from_slot(&mut self, slot: u8, frame: u32) {
        let delay = if let Some(rule) = self.selected_native_weapon_rule(slot) {
            rule.auto_reload_when_idle_frames
        } else {
            match self.weapon_name_for_slot(slot) {
                Some(name) => {
                    crate::game_logic::thing::ThingTemplate::weapon_tracker_from_store(name)
                        .auto_reload_when_idle_frames
                }
                None if slot == 0 => self.auto_reload_when_idle_frames,
                None => 0,
            }
        };
        if delay == 0 {
            return;
        }
        // FiringTracker arms the owner's deadline even when every clip is full.
        self.frame_to_force_reload = frame.saturating_add(delay);
    }

    pub(crate) fn reload_all_ammo_at_frame(&mut self, frame: u32) {
        let shared = self.thing.template.share_weapon_reload_time;
        for slot in [0u8, 1u8, 2u8] {
            if let Some(rule) = self.selected_native_weapon_rule(slot) {
                let Some(weapon) = self.weapon_slot_mut(slot) else {
                    continue;
                };
                if weapon.clip_size > 0 && weapon.ammo == Some(weapon.clip_size) && !shared {
                    continue;
                }
                weapon.ammo = (weapon.clip_size > 0).then_some(weapon.clip_size);
                weapon.next_fire_frame = frame;
                weapon.reload_started_frame = frame;
                weapon.frame_clock_active = true;
                weapon.reloading_clip = true;
                weapon.frame_clock_status = WeaponFireStatus::ReloadingClip;
                self.copy_authored_weapon_deadline(slot, true);
                self.rebuild_scatter_targets_unused(slot, Some(&rule.name));
                continue;
            }
            if let Some(w) = self.weapon_slot_mut(slot) {
                if w.clip_size > 0 {
                    w.ammo = Some(w.clip_size);
                    w.reloading_clip = false;
                }
            }
        }
        self.frame_to_force_reload = 0;
    }

    /// C++ FiringTracker::update force-reload-when-idle residual.
    pub fn tick_force_reload_when_idle(&mut self, frame: u32) {
        let until = self.frame_to_force_reload;
        if until == 0 || frame < until {
            return;
        }
        if (0..3).any(|slot| self.selected_native_weapon_rule(slot).is_some()) {
            self.reload_all_ammo_at_frame(frame);
            return;
        }
        let needs =
            self.weapon_slot(0).is_some_and(|w| {
                w.clip_size > 0 && w.ammo.map(|a| a < w.clip_size).unwrap_or(true)
            }) || self.secondary_weapon.as_ref().is_some_and(|w| {
                w.clip_size > 0 && w.ammo.map(|a| a < w.clip_size).unwrap_or(true)
            }) || self.tertiary_weapon.as_ref().is_some_and(|w| {
                w.clip_size > 0 && w.ammo.map(|a| a < w.clip_size).unwrap_or(true)
            });
        if needs {
            self.reload_all_ammo_at_frame(frame);
        } else {
            self.frame_to_force_reload = 0;
        }
    }
}

/// TurretAIData::parseTWS — `ControlledWeaponSlots = PRIMARY SECONDARY`.
pub(super) fn parse_turret_weapon_slots(raw: &str) -> Option<u32> {
    let mut mask = 0u32;
    for token in raw.split_whitespace() {
        let bit = match token.to_ascii_uppercase().as_str() {
            "PRIMARY" => 1u32 << 0,
            "SECONDARY" => 1u32 << 1,
            "TERTIARY" => 1u32 << 2,
            _ => continue,
        };
        mask |= bit;
    }
    (mask != 0).then_some(mask)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "selected_weapon_rule_tests.rs"]
mod selected_weapon_rule_tests;
