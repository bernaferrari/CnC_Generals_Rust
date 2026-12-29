use super::*;
use generals_sim::weapon::TurretType;

type SlotBonuses = [(f32, f32, f32, f32, f32); 3];

#[derive(Clone, Copy)]
enum WeaponShotRoute {
    Autonomous {
        drives_on: bool,
        owned_rof: Option<[f32; 3]>,
        owned_bonuses: Option<SlotBonuses>,
    },
    Passive {
        slot: u8,
        origin: Vec3,
        bonuses: Option<ShotBonuses>,
        owned_rof: Option<[f32; 3]>,
        allow_held: bool,
    },
}

/// C++ `Weapon::fireWeapon(source, victim)` vs `fireWeapon(source, pos)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShotVictim {
    Object(ObjectId),
    Position(Vec3),
}

/// A world-owned shot commits ammunition only after its delivery effects.
/// Immediate operations have no borrowed bonus table or world RNG.
pub(crate) enum ShotCommit<'a> {
    Immediate,
    AfterDelivery {
        solo_set: &'a generals_sim::weapon::WeaponBonusSet,
        random: &'a game_engine::common::random_value::SessionRandom,
        projectile_team_id: Option<u32>,
    },
}

pub(crate) struct ShotContext<'a, 'audio, 'fx> {
    pub current_time: f32,
    pub logic_frame: u32,
    pub sound_events: &'a mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
    pub attack_events: &'a mut crate::game_logic::host_attack_log::AttackEvents,
    pub content: Option<&'a crate::game_logic::projectile_definitions::ProjectileDefinitions>,
    pub audio: &'a mut crate::game_logic::ObjectAudio<'audio>,
    pub effects: &'a mut crate::game_logic::ScriptPresentationEffects<'fx>,
    pub commit: ShotCommit<'a>,
}

pub(crate) struct PassiveShot {
    pub slot: u8,
    pub origin: Vec3,
    pub damage_bonus: f32,
    pub pre_attack_bonus: f32,
    pub rates: [f32; 3],
    pub allow_held: bool,
}

impl ShotVictim {
    pub(crate) fn object(self) -> Option<ObjectId> {
        match self {
            Self::Object(id) => Some(id),
            Self::Position(_) => None,
        }
    }

    pub(crate) fn position(self) -> Option<Vec3> {
        match self {
            Self::Object(_) => None,
            Self::Position(pos) => Some(pos),
        }
    }
}

#[derive(Clone, Copy)]
struct ShotBonuses {
    damage: f32,
    windup: f32,
    radius: f32,
}

/// A malformed modifier cannot arm a shot or replace a running reload.
#[derive(Clone, Copy)]
pub(super) struct ShotRate(f32);

impl ShotRate {
    pub(super) fn new(value: f32) -> Option<Self> {
        (value.is_finite() && value > 0.0).then_some(Self(value))
    }

    pub(super) fn delay_frames(
        self,
        rule: &generals_sim::weapon::WeaponDefinition,
        reloading: bool,
        random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> u32 {
        let mut bonus = generals_sim::weapon::WeaponBonus::new();
        bonus.set_field(generals_sim::weapon::WeaponBonusField::RateOfFire, self.0);
        let frames = if reloading {
            rule.get_clip_reload_time(&bonus)
        } else {
            crate::game_logic::weapon_bootstrap::weapon_delay_between_shots(rule, &bonus, random)
        };
        frames as u32
    }
}

struct ShotSelection {
    slot: u8,
    rate: ShotRate,
    owned_rof: Option<[f32; 3]>,
    bonuses: Option<ShotBonuses>,
}

impl WeaponShotRoute {
    fn rates(&self) -> Option<[f32; 3]> {
        match self {
            Self::Passive { owned_rof, .. } | Self::Autonomous { owned_rof, .. } => *owned_rof,
        }
    }

    fn bonuses(&self, slot: u8) -> Option<ShotBonuses> {
        match self {
            Self::Passive { bonuses, .. } => *bonuses,
            Self::Autonomous { owned_bonuses, .. } => {
                let &(damage, _, _, windup, radius) =
                    owned_bonuses.as_ref()?.get(usize::from(slot))?;
                Some(ShotBonuses {
                    damage,
                    windup,
                    radius,
                })
            }
        }
    }
}

impl ShotContext<'_, '_, '_> {
    fn bonus_fields(&self, source: &Object) -> (f32, f32, f32, f32, f32) {
        match self.commit {
            ShotCommit::Immediate => source.weapon_bonus_fields(),
            ShotCommit::AfterDelivery { solo_set, .. } => {
                source.weapon_bonus_fields_with_solo_set(solo_set)
            }
        }
    }
}

/// Inputs specific to this launch. The immutable rule and slot stay with
/// the commit, so no weapon or asset lookup can accidentally switch slots.
struct ProjectileLaunch {
    shooter_id: ObjectId,
    origin: Vec3,
    source: super::combat::ProjectileLaunchContext,
    victim: ShotVictim,
    target_is_infantry: bool,
    bonuses: ShotBonuses,
    scatter: Option<glam::Vec2>,
}

impl ProjectileLaunch {
    fn into_pending(
        self,
        shot: &super::PendingWeaponFireCommit,
        weapon: &Weapon,
        content: Option<&crate::game_logic::projectile_definitions::ProjectileDefinitions>,
    ) -> super::combat::PendingProjectile {
        use super::combat::{
            DamageType, PendingProjectile, ProjectileSpeedUnit, ProjectileStreamBinding,
        };
        use generals_sim::weapon::{WeaponAffectsMask, WeaponCollideMask};
        let rule = shot.rule.as_deref();
        let rank = self.source.source_veterancy;
        let (damage_type, death_type) = rule.map_or(
            (
                DamageType::Explosive,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            ),
            |r| r.combat_damage_types(),
        );
        let projectile_object_name = rule.map(|r| r.projectile_name.clone()).unwrap_or_default();
        let projectile_lifecycle = content
            .and_then(|definitions| definitions.get(&projectile_object_name))
            .map(|profile| profile.lifecycle);
        // ScatterTarget clears the infantry victim bonus, but the authored
        // ScatterRadius still applies (Weapon.cpp:954-995, 2584-2609).
        let scatter_radius = rule.map_or(0.0, |r| {
            r.scatter_radius
                + if self.scatter.is_none() && self.target_is_infantry {
                    r.infantry_inaccuracy_dist
                } else {
                    0.0
                }
        });
        PendingProjectile {
            shooter_id: self.shooter_id,
            shooter_pos: self.origin,
            source_context: Some(self.source),
            // The intended target controls travel time even for self damage.
            target_id: self.victim.object(),
            target_pos: self.victim.position(),
            self_damage_position: rule
                .filter(|r| r.damage_dealt_at_self_position)
                .map(|_| self.origin),
            selected_weapon_is_laser: rule.is_some_and(|r| r.is_laser()),
            stream_binding: rule.map(|r| ProjectileStreamBinding {
                slot: shot.slot,
                name: r.projectile_stream_name.clone(),
            }),
            damage: rule.map_or(weapon.damage, |r| r.primary_damage) * self.bonuses.damage,
            speed: rule.map_or(weapon.projectile_speed, |r| r.weapon_speed),
            speed_unit: ProjectileSpeedUnit::DistancePerLogicFrame,
            splash_radius: weapon.splash_radius * self.bonuses.radius,
            is_homing: weapon.can_target_air && !weapon.can_target_ground,
            damage_type,
            death_type,
            projectile_object_name,
            projectile_lifecycle,
            fire_fx_name: rule
                .and_then(|r| r.get_fire_fx(rank))
                .map_or("", |fx| fx.name())
                .to_owned(),
            fire_ocl_name: rule
                .and_then(|r| r.get_fire_ocl_name(rank))
                .unwrap_or_default()
                .to_owned(),
            detonation_fx_name: rule
                .and_then(|r| r.get_projectile_detonate_fx(rank))
                .map_or("", |fx| fx.name())
                .to_owned(),
            detonation_ocl_name: rule
                .and_then(|r| r.get_projectile_detonation_ocl_name(rank))
                .unwrap_or_default()
                .to_owned(),
            exhaust_name: rule
                .and_then(|r| r.get_projectile_exhaust_name(rank))
                .unwrap_or_default()
                .to_owned(),
            secondary_damage: rule.map_or(0.0, |r| r.secondary_damage) * self.bonuses.damage,
            secondary_damage_radius: self.bonuses.radius
                * rule.map_or(0.0, |r| r.secondary_damage_radius),
            shock_wave_amount: rule.map_or(0.0, |r| r.shock_wave_amount),
            shock_wave_radius: rule.map_or(0.0, |r| r.shock_wave_radius),
            shock_wave_taper_off: rule.map_or(0.0, |r| r.shock_wave_taper_off),
            radius_damage_angle: rule.map_or(std::f32::consts::PI, |r| r.radius_damage_angle),
            radius_damage_affects: rule
                .map_or(WeaponAffectsMask::DEFAULT, |r| r.affects_mask.bits()),
            projectile_collides: rule
                .map_or(WeaponCollideMask::STRUCTURES, |r| r.collide_mask.bits()),
            scatter_radius,
            scatter_table_offset: self.scatter,
            min_weapon_speed: rule.map_or(0.0, |r| r.min_weapon_speed),
            scale_weapon_speed: rule.is_some_and(|r| r.is_scale_weapon_speed),
            // ScaleWeaponSpeed reads raw template distances, never bonused slot range.
            attack_range: rule.map_or(0.0, |r| r.attack_range),
            min_attack_range: rule.map_or(0.0, |r| r.minimum_attack_range),
            historic_weapon_key: shot.fire_weapon_name.clone().unwrap_or_default(),
            damage_status_type: rule.map(|r| r.damage_status_type.into()),
            historic_bonus_time_frames: rule.map_or(0, |r| r.historic_bonus_time),
            historic_bonus_count: rule.map_or(0, |r| r.historic_bonus_count),
            historic_bonus_radius: rule.map_or(0.0, |r| r.historic_bonus_radius.max(0.0)),
            historic_bonus_weapon: rule
                .map(|r| r.historic_bonus_weapon_name.clone())
                .unwrap_or_default(),
            die_on_detonate: rule.is_some_and(|r| r.die_on_detonate),
        }
    }
}

impl Object {
    /// Capture the shooter at acceptance, before a queued shot can outlive it.
    pub(in crate::game_logic) fn projectile_launch_context(
        &self,
        projectile_team_id: Option<u32>,
        launch_transform: Option<glam::Mat4>,
    ) -> super::combat::ProjectileLaunchContext {
        super::combat::ProjectileLaunchContext {
            source_team: self.team,
            projectile_team_id,
            source_owner_player_id: self.owner_player_id,
            source_veterancy: self.veterancy.experience.level,
            source_orientation: self.get_orientation(),
            source_velocity: self.physical_velocity(),
            launch_transform,
            launcher_bonus_mask: self.projectile_launch_bonus_mask(),
        }
    }

    /// Immutable AssistedTargetingUpdate data follows the receiving template
    /// through both birth and restore, including map overrides.
    pub(crate) fn assisted_targeting(&self) -> Option<generals_sim::weapon::AssistedTargeting> {
        #[cfg(test)]
        if let Some(fixture) = self.armament.firing.fixture_assisted_targeting {
            return Some(fixture);
        }
        self.get_template()
            .authored_module_data::<generals_sim::weapon::AssistedTargetingUpdateModuleData>(
                "AssistedTargetingUpdate",
            )
            .map(|data| data.targeting)
    }

    /// Freeze Weapon::calcProjectileLaunchPosition while the selected barrel,
    /// logical Draw state and turret pose still belong to this shot.
    pub(in crate::game_logic) fn projectile_launch_transform(
        &self,
        slot: u8,
        barrel: u8,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> Option<glam::Mat4> {
        if self.transit.contained_by.is_some() && self.status.masked {
            return Some(self.get_transform_matrix());
        }
        let turret = self.which_turret_for_weapon_slot(slot);
        let identity_attachment = || {
            let local = match turret {
                TurretType::Primary => {
                    let ai = &self.turrets.turret_ai;
                    glam::Mat4::from_rotation_z(ai.turret_angle_deg.to_radians())
                        * glam::Mat4::from_rotation_y(-ai.turret_pitch_deg.to_radians())
                }
                TurretType::Secondary => {
                    let ai = self.turrets.alt_turret_ai.as_ref()?;
                    glam::Mat4::from_rotation_z(ai.turret_angle_deg.to_radians())
                        * glam::Mat4::from_rotation_y(-ai.turret_pitch_deg.to_radians())
                }
                TurretType::Invalid => glam::Mat4::IDENTITY,
            };
            Some(
                self.get_transform_matrix()
                    * crate::game_logic::host_fx_list_dispatch::host_to_native_mat4(local),
            )
        };
        let Some(drawings) = self.get_template().receiving_draw_models_ref() else {
            // Weapon.cpp uses an identity attachment when there is no Drawable.
            return identity_attachment();
        };
        let draws = drawings.object_draws(self.model_condition_bits).ok()?;
        if draws.is_empty() {
            return identity_attachment();
        }
        // Without a drawable, Weapon.cpp still applies the turret rotation.
        // Returning None here would fall back to the unpitched chassis pose.
        let Some(assets) = assets else {
            return identity_attachment();
        };
        for draw in draws.iter() {
            if !draw.weapon_bone_bindings.source_fields_valid {
                return None;
            }
            let binding = draw.weapon_bone_bindings.slot(slot)?;
            let bases = [
                binding.fire_fx_bone_base.as_deref(),
                binding.recoil_bone_base.as_deref(),
                binding.muzzle_flash_bone_base.as_deref(),
                binding.launch_bone_base.as_deref(),
            ];
            let bone = |name: &str, index: i32| {
                assets
                    .pristine_bones_for_selected_draw(
                        draw,
                        self.display.appearance.drawable_instance_scale,
                        name,
                        index,
                        1,
                    )
                    .ok()
                    .map(|bones| bones.into_iter().next())
            };
            let barrel_attachment = |index| {
                let mut found = false;
                let mut launch = None;
                for (kind, base) in bases.iter().enumerate() {
                    if let Some(base) = base {
                        let value = bone(base, index)?;
                        found |= value.is_some();
                        if kind == 3 {
                            launch = value;
                        }
                    }
                }
                // A barrel with no launch bone still has an identity attachment.
                Some(found.then_some(launch))
            };
            let mut first = None;
            let mut selected = None;
            for index in 1..=i32::from(barrel) + 1 {
                let Some(attachment) = barrel_attachment(index)? else {
                    break;
                };
                first.get_or_insert(attachment);
                if index == i32::from(barrel) + 1 {
                    selected = Some(attachment);
                }
            }
            if first.is_none() {
                first = barrel_attachment(0)?;
            }
            let Some(launch) = selected.or(first) else {
                continue;
            };
            let mut local = launch.unwrap_or(glam::Mat4::IDENTITY);
            if turret != TurretType::Invalid {
                let info = &draw.primary_turret;
                let (yaw_name, pitch_name, art_yaw, art_pitch, ai) = match turret {
                    TurretType::Primary if info.primary_fields_valid => (
                        info.yaw_bone.as_deref(),
                        info.pitch_bone.as_deref(),
                        info.yaw_art_angle_radians(),
                        info.pitch_art_angle_radians(),
                        &self.turrets.turret_ai,
                    ),
                    TurretType::Secondary if info.alternate_fields_valid => (
                        info.alternate_yaw_bone.as_deref(),
                        info.alternate_pitch_bone.as_deref(),
                        info.alternate_yaw_art_angle_radians(),
                        info.alternate_pitch_art_angle_radians(),
                        self.turrets.alt_turret_ai.as_deref()?,
                    ),
                    _ => return None,
                };
                let pivot = |name: Option<&str>| -> Option<Vec3> {
                    match name {
                        Some(name) => {
                            Some(bone(name, 0)?.map_or(Vec3::ZERO, |m| m.w_axis.truncate()))
                        }
                        None => Some(Vec3::ZERO),
                    }
                };
                let attachment = match draw.attach_to_drawable_bone.as_deref() {
                    Some(name) => {
                        let source = crate::assets::pristine_bones::PristineBoneSource {
                            drawings,
                            condition_bits: self.model_condition_bits,
                            mesh_scale: self.display.appearance.drawable_instance_scale,
                        };
                        assets
                            .pristine_bones_for_draws(&source, name, 0, 1)
                            .ok()?
                            .first()
                            .map_or(Vec3::ZERO, |m| m.w_axis.truncate())
                    }
                    None => Vec3::ZERO,
                };
                let yaw = pivot(yaw_name)? + attachment;
                let pitch = pivot(pitch_name)? + attachment;
                local = glam::Mat4::from_rotation_y(-art_pitch)
                    * glam::Mat4::from_rotation_z(art_yaw)
                    * local;
                local = glam::Mat4::from_translation(yaw)
                    * glam::Mat4::from_rotation_z(ai.turret_angle_deg.to_radians())
                    * glam::Mat4::from_translation(-yaw)
                    * glam::Mat4::from_translation(pitch)
                    * glam::Mat4::from_rotation_y(-ai.turret_pitch_deg.to_radians())
                    * glam::Mat4::from_translation(-pitch)
                    * local;
            }
            // Bone matrices are C++ Z-up; the host pose is Y-up.
            let local = crate::game_logic::host_fx_list_dispatch::host_to_native_mat4(local);
            return Some(self.get_transform_matrix() * local);
        }
        // Weapon.cpp resets both pivots to zero but still applies turret pose.
        identity_attachment()
    }

    /// Standalone shots use base scatter. The world supplies target kind and
    /// the exact barrel event through `prepare_autonomous_shot`.
    pub fn fire_at(
        &mut self,
        target_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
        combat: &mut super::combat::CombatSystem,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        let Some((slot, pending)) = self.prepare_weapon_shot_with_operation(
            WeaponShotRoute::Autonomous {
                drives_on: false,
                owned_rof: None,
                owned_bonuses: None,
            },
            ShotVictim::Object(target_id),
            false,
            logic_frame,
            ShotContext {
                current_time,
                logic_frame,
                sound_events: &mut combat.fire_sound_loop_events,
                attack_events,
                content: None,
                audio,
                effects: &mut Default::default(),
                commit: ShotCommit::Immediate,
            },
        ) else {
            return false;
        };
        // C++ Weapon.cpp:2509-2554: DAMAGE_DISARM skips barrel advance.
        let is_disarm = matches!(pending.damage_type, super::combat::DamageType::Disarm);
        super::combat::queue_projectile(combat, pending);
        self.blow_defector_cover();
        if !is_disarm {
            self.advance_weapon_barrel_after_shot(slot);
        }
        true
    }

    /// One ordinary current-weapon discharge without changing the passenger's
    /// or turret's AI state. The receiving world emits this exact owned shot
    /// and commits its barrel once; earlier accepted shots are not drained.
    #[cfg(test)]
    pub(crate) fn prepare_passive_weapon_shot(
        &mut self,
        slot: u8,
        target_id: ObjectId,
        current_time: f32,
        target_is_infantry: bool,
        logic_frame: u32,
        muzzle_origin: Vec3,
        sound_events: &mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        content: Option<&crate::game_logic::projectile_definitions::ProjectileDefinitions>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> Option<(u8, super::combat::PendingProjectile)> {
        self.prepare_weapon_shot_with_operation(
            WeaponShotRoute::Passive {
                slot,
                origin: muzzle_origin,
                bonuses: None,
                owned_rof: None,
                allow_held: false,
            },
            ShotVictim::Object(target_id),
            target_is_infantry,
            0,
            ShotContext {
                current_time,
                logic_frame,
                sound_events,
                attack_events,
                content,
                audio,
                effects: &mut Default::default(),
                commit: ShotCommit::Immediate,
            },
        )
    }

    /// Fire an occupied weapon slot at an object or a ground position.
    pub(crate) fn prepare_passive_shot(
        &mut self,
        shot: PassiveShot,
        victim: ShotVictim,
        target_is_infantry: bool,
        context: ShotContext<'_, '_, '_>,
    ) -> Option<(u8, super::combat::PendingProjectile)> {
        self.prepare_weapon_shot_with_operation(
            WeaponShotRoute::Passive {
                slot: shot.slot,
                origin: shot.origin,
                bonuses: Some(ShotBonuses {
                    damage: shot.damage_bonus,
                    windup: shot.pre_attack_bonus,
                    radius: 1.0,
                }),
                owned_rof: Some(shot.rates),
                allow_held: shot.allow_held,
            },
            victim,
            target_is_infantry,
            context.logic_frame,
            context,
        )
    }

    pub(crate) fn prepare_autonomous_shot(
        &mut self,
        target: ObjectId,
        infantry: bool,
        rates: [f32; 3],
        bonuses: SlotBonuses,
        drives_on: bool,
        context: ShotContext<'_, '_, '_>,
    ) -> Option<(u8, super::combat::PendingProjectile)> {
        self.prepare_weapon_shot_with_operation(
            WeaponShotRoute::Autonomous {
                drives_on,
                owned_rof: Some(rates),
                owned_bonuses: Some(bonuses),
            },
            ShotVictim::Object(target),
            infantry,
            context.logic_frame,
            context,
        )
    }

    fn prepare_weapon_shot_with_operation(
        &mut self,
        route: WeaponShotRoute,
        victim: ShotVictim,
        target_is_infantry: bool,
        operation_frame: u32,
        mut context: ShotContext<'_, '_, '_>,
    ) -> Option<(u8, super::combat::PendingProjectile)> {
        let selection = self.select_ready_shot(&route, &context)?;
        if let Some(target) = victim.object()
            && !self.begin_or_resume_attack(
                &selection,
                &route,
                target,
                operation_frame,
                &mut context,
            )
        {
            return None;
        }
        // Ground-position AI has already performed its null-victim wind-up.
        let slot = selection.slot;
        let (shot, bonuses) = self.freeze_weapon_commit(selection, victim, &context)?;
        let pending =
            self.prepare_projectile(&shot, bonuses, victim, target_is_infantry, &route, &context)?;

        // World-owned shots defer the C++ Weapon.cpp:2617-2669 mutations
        // until after FireFX, FireOCL and delivery. Standalone shots commit now.
        match context.commit {
            ShotCommit::AfterDelivery { .. } => {
                self.activate_leech_range_for_slot(slot);
                self.armament.firing.pending_weapon_fire_commit = Some(Box::new(shot));
            }
            ShotCommit::Immediate => {
                let reloaded =
                    self.commit_weapon_ammo_and_clock(&shot, shot.owned_rof.as_ref(), None)?;
                self.activate_leech_range_for_slot(slot);
                self.apply_weapon_fire_post_effects_commit(
                    &shot,
                    None,
                    reloaded,
                    Some(context.sound_events),
                );
            }
        }
        Some((slot, pending))
    }

    /// C++ Object::isAbleToAttack. Held spawn-point soldiers can fire in
    /// place. A contained passenger needs permission from its own carrier.
    fn can_begin_shot(&self, route: &WeaponShotRoute) -> bool {
        let allow_held = match route {
            WeaponShotRoute::Autonomous { .. } => self.transit.contained_by.is_none(),
            WeaponShotRoute::Passive { allow_held, .. } => *allow_held,
        };
        self.has_max_shots_remaining()
            && !self.status.weapon.jammed
            && !self.status.sold
            && !self.status.under_construction
            && !self.has_disabled_type_except_held()
            && (allow_held || !self.status.disabled.held)
    }

    fn select_ready_shot(
        &mut self,
        route: &WeaponShotRoute,
        context: &ShotContext<'_, '_, '_>,
    ) -> Option<ShotSelection> {
        if !self.can_begin_shot(route) {
            return None;
        }
        let owned_rof = route.rates();
        let rates = owned_rof.unwrap_or_else(|| [context.bonus_fields(self).2; 3]);
        // Reject malformed passive identities before any clock or AI mutation.
        if let WeaponShotRoute::Passive { slot, .. } = route {
            ShotRate::new(*rates.get(usize::from(*slot))?)?;
        }
        // A change in RATE_OF_FIRE can restart an in-progress wait. Apply
        // this before testing readiness, including on a rejected attempt.
        self.apply_weapon_bonus_rof_restart_with_rates(context.current_time, &rates);
        let ready = |slot| {
            let rate = ShotRate::new(*rates.get(usize::from(slot))?)?;
            self.selected_weapon_ready_at_frame(
                slot,
                context.current_time,
                context.logic_frame,
                rate.0,
            )
            .then_some((slot, rate))
        };
        let firing = &self.armament.firing;
        let (slot, rate) = if let WeaponShotRoute::Passive { slot, .. } = route {
            ready(*slot)?
        } else if self.selected_authored_weapon_row().is_some()
            || firing.weapon_lock_type != WeaponLockType::NotLocked
        {
            // Authored choices and explicit locks must wait for their exact slot.
            ready(self.armament.selected_slot()?)?
        } else {
            // A displayed SECONDARY or TERTIARY is an explicit toggle. Never
            // choose TERTIARY automatically (e.g. Comanche rocket pods).
            let active = firing.active_weapon_slot;
            if let Some(selected) = ready(active) {
                selected
            } else if active != 0
                && let Some(primary) = ready(0)
            {
                primary
            } else if active != 1 && self.thing.template.slot_allows_auto_choose(1) {
                ready(1)?
            } else {
                return None;
            }
        };
        Some(ShotSelection {
            slot,
            rate,
            owned_rof,
            bonuses: route.bonuses(slot),
        })
    }

    /// Both the waiting and firing frames observe the target once. A hull
    /// firing in passing retains its movement orders, as do passive turrets.
    fn begin_or_resume_attack(
        &mut self,
        selection: &ShotSelection,
        route: &WeaponShotRoute,
        target: ObjectId,
        operation_frame: u32,
        context: &mut ShotContext<'_, '_, '_>,
    ) -> bool {
        let slot = selection.slot;
        let delay = self.shot_windup(selection, target, context);
        let firing = &mut self.armament.firing;
        let changed_target = firing.pre_attack_target != Some(target);
        firing.pre_attack_target = Some(target);
        if delay > 0.0 && (changed_target || firing.pre_attack_ready_at <= 0.0) {
            firing.pre_attack_ready_at = context.current_time + delay;
            firing.weapon_fire_status = WeaponFireStatus::PreAttack;
            self.sync_weapon_model_conditions_from_status();
            self.activate_leech_range_for_slot(slot);
            if matches!(route, WeaponShotRoute::Autonomous { .. }) {
                self.blow_defector_cover();
            }
        }
        let waiting =
            delay > 0.0 && context.current_time + 1e-6 < self.armament.firing.pre_attack_ready_at;
        self.note_attack_target_with_operation(
            target,
            context.attack_events,
            context.audio,
            operation_frame,
            context.effects,
        );
        if matches!(
            route,
            WeaponShotRoute::Autonomous {
                drives_on: false,
                ..
            }
        ) && !matches!(
            self.ai_state(),
            AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
        ) {
            self.set_ai_state(AIState::Attacking, context.logic_frame, context.audio);
        }
        !waiting
    }

    fn shot_windup(
        &self,
        selection: &ShotSelection,
        target: ObjectId,
        context: &ShotContext<'_, '_, '_>,
    ) -> f32 {
        let slot = selection.slot;
        let rule = self.borrow_selected_native_weapon_rule(slot);
        let base = self
            .armament
            .slot(slot)
            .map_or(0.0, |weapon| weapon.pre_attack_delay.max(0.0));
        let delay = match (selection.bonuses, rule) {
            (Some(bonus), Some(rule)) => {
                ((rule.pre_attack_delay.max(0) as f32 * bonus.windup) as u32) as f32 / 30.0
            }
            (Some(bonus), None) => base * bonus.windup,
            (None, _) => base * context.bonus_fields(self).3,
        };
        if delay > 0.0 && self.pre_attack_delay_applies(slot, target, rule) {
            delay
        } else {
            0.0
        }
    }

    fn freeze_weapon_commit(
        &self,
        selection: ShotSelection,
        victim: ShotVictim,
        context: &ShotContext<'_, '_, '_>,
    ) -> Option<(super::PendingWeaponFireCommit, ShotBonuses)> {
        let slot = selection.slot;
        // A standalone unit can change bonuses when accepting the target
        // (for example, by taking off). World-owned bonuses are already frozen.
        let (rate, bonuses) = if let Some(bonuses) = selection.bonuses {
            (selection.rate, bonuses)
        } else {
            let (damage, _, rate, windup, _) = context.bonus_fields(self);
            (
                ShotRate::new(rate)?,
                ShotBonuses {
                    damage,
                    windup,
                    radius: 1.0,
                },
            )
        };
        let rule = self.selected_native_weapon_rule(slot);
        let disarm_early_return = rule.as_ref().is_some_and(|rule| {
            matches!(
                rule.combat_damage_types().0,
                super::combat::DamageType::Disarm
            )
        });
        let commit = super::PendingWeaponFireCommit {
            slot,
            weapon_revision: self.weapon_instance_revision(slot)?,
            rule,
            current_time: context.current_time,
            logic_frame: context.logic_frame,
            target_id: victim.object(),
            shot_rof: rate.0,
            fire_weapon_name: self.weapon_name_for_slot(slot).map(str::to_owned),
            owned_rof: selection.owned_rof,
            disarm_early_return,
        };
        Some((commit, bonuses))
    }

    fn prepare_projectile(
        &mut self,
        shot: &super::PendingWeaponFireCommit,
        bonuses: ShotBonuses,
        victim: ShotVictim,
        target_is_infantry: bool,
        route: &WeaponShotRoute,
        context: &ShotContext<'_, '_, '_>,
    ) -> Option<super::combat::PendingProjectile> {
        let slot = shot.slot;
        let rule = shot.rule.as_deref();
        let (random, team) = match context.commit {
            ShotCommit::Immediate => (None, None),
            ShotCommit::AfterDelivery {
                random,
                projectile_team_id,
                ..
            } => (Some(random), projectile_team_id),
        };
        // Resolve the concrete barrel before consuming any randomness. A
        // disarm spends ammo but never advances scatter or the barrel.
        self.capture_pending_weapon_visual_dispatch(
            slot,
            shot.logic_frame,
            shot.target_id,
            victim.position(),
        );
        let scatter = rule
            .filter(|_| !shot.disarm_early_return)
            .and_then(|rule| self.consume_scatter_offset(slot, rule, random));
        let launch = if rule.is_some_and(|r| !r.projectile_name.is_empty()) {
            let barrel = self
                .display
                .visuals
                .pending_weapon_visual_capture
                .as_ref()
                .map_or(0, |capture| capture.fired_barrel);
            self.projectile_launch_transform(slot, barrel, context.effects.pristine_bones)
        } else {
            None
        };
        let origin = match route {
            WeaponShotRoute::Autonomous { .. } => self.get_position(),
            WeaponShotRoute::Passive { origin, .. } => *origin,
        };
        let source = self.projectile_launch_context(team, launch);
        let projectile = ProjectileLaunch {
            shooter_id: self.id,
            origin,
            source,
            victim,
            target_is_infantry,
            bonuses,
            scatter,
        };
        Some(projectile.into_pending(shot, self.armament.slot(slot)?, context.content))
    }

    /// Apply C++ Weapon.cpp2617–2669 ammo/timer/tracker commit after FireFX/FireOCL.
    #[cfg(test)]
    pub(crate) fn commit_deferred_weapon_fire_after_effects(
        &mut self,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        random: Option<&game_engine::common::random_value::SessionRandom>,
        reload_rates: Option<&[f32; 3]>,
    ) -> Option<(u8, Option<ObjectId>, Option<String>)> {
        let commit = self.armament.firing.pending_weapon_fire_commit.take()?;
        self.commit_prepared_weapon_fire_after_effects(*commit, solo_set, random, reload_rates)
    }

    pub(in crate::game_logic) fn commit_prepared_weapon_fire_after_effects(
        &mut self,
        commit: super::PendingWeaponFireCommit,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        random: Option<&game_engine::common::random_value::SessionRandom>,
        reload_rates: Option<&[f32; 3]>,
    ) -> Option<(u8, Option<ObjectId>, Option<String>)> {
        if self.weapon_instance_revision(commit.slot) != Some(commit.weapon_revision) {
            return None;
        }
        let auto_reloaded_clip =
            self.commit_weapon_ammo_and_clock(&commit, reload_rates, random)?;
        self.apply_weapon_fire_post_effects_commit(&commit, solo_set, auto_reloaded_clip, None);
        Some((commit.slot, commit.target_id, commit.fire_weapon_name))
    }

    /// C++ privateFireWeapon commits the one sampled deadline after delivery.
    fn commit_weapon_ammo_and_clock(
        &mut self,
        shot: &super::PendingWeaponFireCommit,
        reload_rates: Option<&[f32; 3]>,
        random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> Option<bool> {
        let slot = shot.slot;
        let frame = shot.logic_frame;
        let current_time = shot.current_time;
        let rate = ShotRate::new(shot.shot_rof)?;
        let rof = rate.0;
        // A callback can change bonuses after delivery. A malformed change
        // cannot cancel a delivered shot: retain its accepted rate instead.
        let reload_rate = reload_rates
            .and_then(|rates| rates.get(usize::from(slot)))
            .and_then(|&value| ShotRate::new(value))
            .unwrap_or(rate);
        let name = shot.fire_weapon_name.as_deref();
        let rule = shot.rule.as_deref();
        let weapon = self.armament.slot_mut(slot)?;
        Self::consume_ammo_on_fire_selected(weapon, current_time, name, rule);
        weapon.last_fire_frame = frame;
        let empty = weapon.ammo == Some(0) && (rule.is_none() || weapon.clip_size > 0);
        let auto_reload = Self::auto_reloaded_clip_after_firing_selected(weapon, name, rule);
        weapon.reloading_clip = empty;
        if shot.disarm_early_return && !empty && !auto_reload {
            // C++ Weapon.cpp:2542-2553: DAMAGE_DISARM decrements shot count and
            // ammo, and only starts a reload if clip reached 0 with auto-reload;
            // it returns before stamping any between-shots deadline.
            return Some(false);
        }
        if let Some(rule) = rule {
            let deadline = if empty && !auto_reload {
                0x7fff_ffff
            } else {
                let rate = if auto_reload { reload_rate } else { rate };
                frame.wrapping_add(rate.delay_frames(rule, auto_reload, random))
            };
            weapon.frame_clock_active = true;
            weapon.next_fire_frame = deadline;
            weapon.frame_clock_status = if auto_reload {
                WeaponFireStatus::ReloadingClip
            } else if empty {
                WeaponFireStatus::OutOfAmmo
            } else {
                WeaponFireStatus::BetweenFiringShots
            };
            if !empty || auto_reload {
                weapon.reload_started_frame = frame;
            }
            weapon.reloading_clip = auto_reload;
            weapon.last_bonus_rof = rof;
            if auto_reload {
                // reloadWithBonus refills now; getStatus exposes the wait.
                weapon.ammo = Some(weapon.clip_size);
            }
            if !empty || auto_reload {
                self.copy_authored_weapon_deadline(slot, auto_reload);
            }
            if auto_reload {
                self.armament.firing.weapon_instances[slot as usize].rebuild_scatter_targets(rule);
            }
        } else if !empty && let Some(name) = name {
            let rolled = match random {
                Some(random) => crate::game_logic::weapon_bootstrap::host_delay_between_shots_secs_with_rof_and_random(name, rof, random),
                None => crate::game_logic::weapon_bootstrap::host_delay_between_shots_secs_with_rof(name, rof),
            };
            if let Some(rolled) = rolled {
                let nominal = self
                    .armament.slot(slot)
                    .map(|weapon| self.live_reload_interval(weapon, Some(name), rof))
                    .unwrap_or(rolled);
                self.armament.slot_mut(slot)?.last_fire_time = current_time + rolled - nominal;
            }
        }
        Some(auto_reload)
    }

    fn apply_weapon_fire_post_effects_commit(
        &mut self,
        shot: &super::PendingWeaponFireCommit,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        auto_reloaded_clip: bool,
        immediate_sounds: Option<
            &mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
        >,
    ) {
        let slot = shot.slot;
        let current_time = shot.current_time;
        let logic_frame = shot.logic_frame;
        let target_id = shot.target_id;
        let owned_rof = shot.owned_rof.as_ref();
        let native_rule = shot.rule.as_deref();
        if immediate_sounds.is_some() {
            let possible_next_shot_frame = self
                .possible_next_shot_frame_for_slot_with_optional_solo_set(
                    slot,
                    logic_frame,
                    solo_set,
                    owned_rof,
            );
            self.record_shot_at_target_with_optional_solo_set(
                target_id,
                logic_frame,
                possible_next_shot_frame,
                solo_set,
                owned_rof,
                native_rule,
            );
        }
        // AssistingClipSize residual: count one assist fire per real shot
        // committed while TEMP-locked on the AssistingWeaponSlot.
        if self.armament.firing.weapon_lock_type == WeaponLockType::LockedTemporarily
            && self
                .assisted_targeting()
                .is_some_and(|assist| assist.weapon_slot == slot)
        {
            self.armament.firing.assist_clip_fire_commits = self.armament.firing.assist_clip_fire_commits.saturating_add(1);
        }
        // C++ --m_maxShotCount.
        self.consume_max_shot_count();
        if native_rule.is_some() {
            self.refresh_weapon_fire_status_at_frame(logic_frame, owned_rof.unwrap_or(&[1.0; 3]));
        } else if let Some(rates) = owned_rof {
            self.refresh_weapon_fire_status_with_optional_solo_set(current_time, None, Some(rates));
        } else if let Some(set) = solo_set {
            self.refresh_weapon_fire_status_with_optional_solo_set(current_time, Some(set), None);
        } else {
            self.refresh_weapon_fire_status(current_time);
        }
        // C++ Object::fireCurrentWeapon releases a temporary lock only when
        // the *locked* weapon completed an auto-reloading clip.
        if auto_reloaded_clip
            && self.armament.firing.weapon_lock_type == WeaponLockType::LockedTemporarily
            && self.armament.firing.weapon_lock_slot == slot
        {
            self.release_weapon_lock(WeaponLockType::LockedTemporarily);
        }
        if let Some(weapon) = self.armament.slot_mut(slot) {
            weapon.last_fire_frame = logic_frame;
        }
        if let Some(sound_events) = immediate_sounds {
            let frame = logic_frame;
            self.stamp_fire_sound_loop_after_shot(
                frame,
                shot.fire_weapon_name.as_deref(),
                sound_events,
            );
            self.stamp_auto_reload_when_idle_from_slot(slot, frame);
        }
        self.armament.firing.last_fire_slot = slot;
        self.armament.firing.last_fire_damage = self.armament.slot(slot).map_or(0.0, |weapon| weapon.damage);
        self.armament.firing.last_fire_sim_time = current_time;
        self.armament.firing.last_fire_frame = logic_frame;
        self.armament.firing.fire_intent_count = self.armament.firing.fire_intent_count.saturating_add(1);
    }

    pub(crate) fn move_to(
        &mut self,
        position: Vec3,
        frame: u32,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.move_to_inner(position, frame, movement_events, audio);
    }

    pub(crate) fn move_to_at_frame(
        &mut self,
        position: Vec3,
        frame: u32,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.move_to_inner(position, frame, movement_events, audio);
    }

    fn move_to_inner(
        &mut self,
        position: Vec3,
        frame: u32,
        movement_events: &mut crate::game_logic::movement_events::MovementEventWriter<'_>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if self.is_mobile() && self.is_alive() {
            self.motion.navigation.movement_goal_object = None;
            self.movement.target_position = Some(position);
            self.set_ai_state(AIState::Moving, frame, audio);
            self.set_status_moving(true);
            movement_events.record(self.id, Some([position.x, position.y, position.z]));
        }
    }
    /// Drop a `setTemporaryState` move without `onExit` of the underlying state.
    pub fn end_temporary_move_overlay(&mut self, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        let Some(previous_temporary) = self.unit_ai_runtime.take_temporary_move() else {
            return;
        };
        audio.stop_loop(self);
        self.set_physical_velocity(glam::Vec3::ZERO);
        self.movement.clear_path();
        self.movement.target_position = None;
        self.set_status_moving(false);
        self.motion.navigation.queue_for_path_frame = 0;
        self.motion.navigation.waiting_for_path = false;
        self.motion.navigation.pending_quick_path_goal = false;
        // None is meaningful: do not leave the temporary goal installed when
        // the underlying machine never had a physical destination.
        self.motion.navigation.requested_destination = previous_temporary.saved_destination;
        self.motion.navigation.path_goal_position = previous_temporary.saved_path_goal;
    }

    pub(crate) fn movement_goal_object(&self) -> Option<ObjectId> {
        self.motion.navigation.movement_goal_object
    }

    pub(crate) fn set_movement_goal_object(&mut self, goal: Option<ObjectId>) {
        self.motion.navigation.movement_goal_object = goal;
    }

    pub fn stop_moving(&mut self, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.stop_moving_with_idle_transition(audio);
    }

    /// Stop locomotion and report whether a normal move leaf reached its
    /// terminal point. The World owns any resulting AI transition.
    pub(crate) fn stop_moving_for_owned_idle_entry(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        self.stop_moving_with_idle_transition(audio)
    }

    fn stop_moving_with_idle_transition(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        let overlay = self.has_temporary_ai_move();
        self.end_temporary_move_overlay(audio);
        if overlay {
            return false;
        }
        self.motion.navigation.movement_goal_object = None;
        audio.stop_loop(self);
        self.movement.target_position = None;
        self.set_physical_velocity(Vec3::ZERO);
        self.set_status_moving(false);
        self.motion.navigation.queue_for_path_frame = 0;
        self.movement.clear_path();
        self.set_status_moving(false);
        self.motion.navigation.requested_destination = None;
        self.motion.navigation.waiting_for_path = false;
        self.motion.navigation.pending_quick_path_goal = false;
        self.motion.navigation.is_attack_path = false;
        self.motion.navigation.is_approach_path = false;
        self.motion.navigation.is_safe_path = false;
        self.motion.navigation.path_extra_distance = 0.0;
        if self.is_kind_of(crate::game_logic::KindOf::Projectile) {
            self.set_precise_z_pos(false);
        }

        self.motion.blocking.is_blocked = false;
        self.motion.blocking.is_blocked_and_stuck = false;
        // Physical movement can stop without completing the current AI state:
        // the C++ AI state machine, not Object locomotion, owns that transition.
        !matches!(
            self.retained_ai_root_state(),
            AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
        ) && matches!(self.ai_state(), AIState::Moving | AIState::AttackMoving)
    }

    pub fn attack_target(
        &mut self,
        target_id: ObjectId,
        frame: u32,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.attack_target_with_operation(
            target_id,
            attack_events,
            audio,
            frame,
            &mut Default::default(),
        )
    }

    pub fn attack_target_with_operation(
        &mut self,
        target_id: ObjectId,
        attack_events: &mut crate::game_logic::host_attack_log::AttackEvents,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.is_alive() {
            return;
        }
        // Shock stun: ignore new attack orders while stunned.
        if self.is_shock_stunned() {
            return;
        }
        // Jet takeoff: leave hangar before engaging.
        let _ = self.takeoff_from_airfield_parking_with_operation(
            audio,
            operation_frame,
            operation_effects,
        );
        if self.can_attack() {
            if self.armament.firing.pre_attack_target != Some(target_id) {
                // New target — fire_at will start PRE_ATTACK clock.
                self.armament.firing.pre_attack_target = None;

                self.armament.firing.pre_attack_ready_at = 0.0;
            }
            self.targeting.target = Some(target_id);
            self.targeting.target_location = None;
            self.set_status_force_attack(false);
            self.set_ai_state(AIState::Attacking, operation_frame, audio);
            self.status.attacking = true;
            attack_events.record(self.id, target_id);
        }
    }

    fn native_weapon_rule_named(
        &self,
        name: &str,
    ) -> Option<&generals_sim::weapon::WeaponDefinition> {
        (0..3)
            .filter_map(|slot| self.borrow_selected_native_weapon_rule(slot))
            .find(|rule| rule.name.eq_ignore_ascii_case(name))
    }

    /// C++ FiringTracker::shotFired FireSoundLoopTime.
    /// Extends the looping fire-audio deadline; records start when newly armed.
    pub fn stamp_fire_sound_loop_after_shot(
        &mut self,
        frame: u32,
        weapon_name: Option<&str>,
        events: &mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
    ) {
        let native = weapon_name.and_then(|name| self.native_weapon_rule_named(name));
        let loop_frames = native.map(|rule| rule.fire_sound_loop_time).unwrap_or_else(|| {
            weapon_name.map(crate::game_logic::weapon_bootstrap::host_fire_sound_loop_frames_for_weapon_name).unwrap_or(0)
        });
        if loop_frames == 0 {
            return;
        }
        let sound = native
            .map(|rule| rule.fire_sound.name().to_owned())
            .unwrap_or_else(|| {
                weapon_name
                    .map(crate::game_logic::weapon_bootstrap::host_fire_sound_for_weapon_name)
                    .unwrap_or_default()
            });
        if sound.is_empty() {
            return;
        }
        let was_active = self.display.sounds.fire_sound_loop_until_frame > frame;
        self.display.sounds.fire_sound_loop_until_frame = frame.wrapping_add(loop_frames);
        self.display.sounds.fire_sound_loop_name = sound.clone();
        if !was_active {
            events.record(self.id, sound, true);
        }
    }

    /// C++ FiringTracker::update stop-loop residual when deadline elapses.
    pub fn tick_fire_sound_loop(
        &mut self,
        frame: u32,
        events: &mut crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
    ) {
        if self.display.sounds.fire_sound_loop_until_frame == 0 {
            return;
        }
        if frame >= self.display.sounds.fire_sound_loop_until_frame {
            let sound = std::mem::take(&mut self.display.sounds.fire_sound_loop_name);
            self.display.sounds.fire_sound_loop_until_frame = 0;
            if !sound.is_empty() {
                events.record(self.id, sound, false);
            }
        }
    }

    pub fn activate_leech_range_for_slot(&mut self, slot: u8) {
        if !self.borrow_selected_native_weapon_rule(slot).is_some_and(|rule| rule.leech_range_weapon) {
            return;
        }
        match slot {
            0 => {
                self.armament.firing.leech_range_active_primary = true;
            }
            1 => {
                self.armament.firing.leech_range_active_secondary = true;
            }
            2 => {
                self.armament.firing.leech_range_active_tertiary = true;
            }
            _ => {}
        }
    }

    /// C++ Object::clearLeechRangeModeForAllWeapons.
    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        self.armament.firing.leech_range_active_primary = false;
        self.armament.firing.leech_range_active_secondary = false;
        self.armament.firing.leech_range_active_tertiary = false;
    }

    fn clear_attack_scalar_state(&mut self) {
        // C++ WeaponSet::releaseWeaponLock: any non-special player order and
        // an exited attack state release a temporary special-weapon lock.
        // Permanent user locks remain intact.
        self.release_weapon_lock(WeaponLockType::LockedTemporarily);
        self.targeting.target = None;
        self.targeting.target_location = None;
        self.set_status_force_attack(false);
        self.armament.firing.pre_attack_target = None;
        self.armament.firing.pre_attack_ready_at = 0.0;
        // C++ attack exit clears the AI victim and weapon status, not the
        // independent FiringTracker (AIStates.cpp:5668-5691). FiringTracker
        // victim/count restart only in coolDown (FiringTracker.cpp:319-321),
        // whether reached by demotion or coast timeout.
        self.clear_leech_range_mode_for_all_weapons();
        self.status.attacking = false;
        self.set_status_aiming_weapon(false);
        self.set_status_firing_weapon(false);
        self.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
        self.sync_weapon_model_conditions_from_status();
    }

    /// Clear combat engagement data without changing the retained AI machine.
    /// The owning World applies any state-machine result at its observation point.
    pub fn stop_attack(&mut self, _audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.clear_attack_scalar_state();
    }

    /// DelayBetweenShots or ClipReloadTime, both scaled by RATE_OF_FIRE.
    ///
    /// Template delay is preferred so baked PRIMARY reload scalars are not
    /// stacked with `weapon_bonus_fields` veterancy. Ready-checks use leftover
    /// `get_delay_between_shots` on the Min yardstick (no GameLogicRandomValue);
    /// per-shot leftover roll + ROF floor is applied at fire (C++
    /// `privateFireWeapon` / leftover `get_delay_between_shots`).
    pub(super) fn live_reload_interval(
        &self,
        weapon: &Weapon,
        weapon_name: Option<&str>,
        rof: f32,
    ) -> f32 {
        // A supplied immutable row is authoritative even when its delay is zero.
        // Readiness uses the minimum yardstick; only accepted fire draws the range.
        let native = weapon_name.and_then(|name| self.native_weapon_rule_named(name));
        if let Some(rule) = native {
            let waiting_clip = weapon.reloading_clip
                || (rule.get_auto_reloads_clip() && weapon.clip_size > 0 && weapon.ammo == Some(0));
            if waiting_clip {
                // WeaponTemplate::getClipReloadTime floors the bonused delay
                // in logic frames before it becomes a deadline.
                return (rule.clip_reload_time as f32 / rof).floor() / 30.0;
            }
            return (rule.min_delay_between_shots as f32 / rof).floor() / 30.0;
        }
        let auto_clip = weapon_name
            .map(crate::game_logic::weapon_bootstrap::host_reload_type_for_weapon_name)
            .unwrap_or(crate::game_logic::weapon_bootstrap::HostReloadType::Auto)
            == crate::game_logic::weapon_bootstrap::HostReloadType::Auto;
        let waiting_clip =
            weapon.reloading_clip || (auto_clip && weapon.clip_size > 0 && weapon.ammo == Some(0));
        if waiting_clip {
            return (weapon.clip_reload_time / rof.max(0.01)).max(0.0);
        }
        if let Some(name) = weapon_name
            && let Some(secs) =
                crate::game_logic::weapon_bootstrap::host_delay_between_shots_secs_nominal_with_rof(
                    name, rof,
                )
        {
            return secs;
        }
        // Fallback: leftover ROF floor on the baked yardstick (seconds → frames).
        let frames = (weapon.reload_time * 30.0).round();
        ((frames / rof.max(0.01)).floor() / 30.0).max(0.0)
    }

    /// Remaining authored targets for an initialized WeaponSet slot.
    pub fn weapon_scatter_targets_remaining(&self, slot: u8) -> Option<&[i32]> {
        self.armament.firing.weapon_instances.get(usize::from(slot))?
            .scatter_targets().map(generals_sim::weapon::ScatterTargets::remaining)
    }

    /// C++ Weapon.cpp:2584–2609 consumes one unused ScatterTarget per shot.
    #[cfg(test)]
    pub(crate) fn take_scatter_table_offset(
        &mut self,
        slot: u8,
        random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> Option<glam::Vec2> {
        let rule = self.selected_native_weapon_rule(slot)?;
        self.consume_scatter_offset(slot, &rule, random)
    }

    fn consume_scatter_offset(
        &mut self,
        slot: u8,
        rule: &generals_sim::weapon::WeaponDefinition,
        random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> Option<glam::Vec2> {
        if rule.scatter_targets.is_empty()
            || usize::from(slot) >= super::barrels::WEAPON_BARREL_SLOT_COUNT
        {
            return None;
        }
        self.armament.firing.weapon_instances[usize::from(slot)].take_scatter_offset(rule, |last| {
            random.map_or_else(
                || game_engine::common::random_value::get_game_logic_random_value(0, last),
                |random| random.next_int(0, last),
            ) as usize
        })
    }
}

#[cfg(test)]
#[path = "projectileless_fire_tests.rs"]
mod projectileless_fire_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_tertiary_fire_uses_the_real_third_slot() {
        let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

        let mut shot_combat = crate::game_logic::combat::CombatSystem::new();
        let mut attacker = Object::new(
            ThingTemplate::new("ThreeSlotAttacker"),
            ObjectId(1),
            Team::USA,
        );
        crate::fixture_content::arm_slot_with_stats(
            &mut attacker,
            0,
            Weapon {
                damage: 5.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            &mut attacker,
            2,
            Weapon {
                damage: 37.0,
                range: 250.0,
                last_fire_time: -10.0,
                ..Weapon::default()
            },
        );
        assert!(attacker.set_weapon_lock(2, WeaponLockType::LockedPermanently));

        // Simulate a stale displayed active slot.  The stored weapon lock is
        // authoritative and must retain tertiary identity while firing.
        attacker.set_active_weapon_slot(0);

        assert!(attacker.fire_at(
            ObjectId(2),
            1.0,
            0,
            &mut shot_combat,
            &mut _attack_output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ));
        assert_eq!(attacker.armament.firing.last_fire_slot, 2);
        assert!((attacker.armament.firing.last_fire_damage - 37.0).abs() < f32::EPSILON);
        assert_eq!(
            attacker
                .armament.tertiary_weapon
                .as_ref()
                .map(|weapon| weapon.last_fire_time),
            Some(1.0)
        );
        assert_eq!(
            attacker.armament.weapon.as_ref().map(|weapon| weapon.last_fire_time),
            Some(0.0),
            "primary must not be consumed by an explicit tertiary fire"
        );
    }

    #[test]
    fn fire_at_rejects_sold_and_under_construction() {
        let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

        let mut shot_combat = crate::game_logic::combat::CombatSystem::new();
        let mut unit = Object::new(ThingTemplate::new("PatriotBattery"), ObjectId(1), Team::USA);
        crate::fixture_content::arm_slot_with_stats(
            &mut unit,
            0,
            Weapon {
                damage: 20.0,
                range: 150.0,
                last_fire_time: -10.0,
                ..Weapon::default()
            },
        );
        unit.status.under_construction = true;
        assert!(!unit.fire_at(
            ObjectId(2),
            1.0,
            0,
            &mut shot_combat,
            &mut _attack_output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ));
        unit.status.under_construction = false;
        unit.status.sold = true;
        assert!(!unit.fire_at(
            ObjectId(2),
            1.0,
            0,
            &mut shot_combat,
            &mut _attack_output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ));
        unit.status.sold = false;
        assert!(unit.fire_at(
            ObjectId(2),
            1.0,
            0,
            &mut shot_combat,
            &mut _attack_output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ));
    }

    #[test]
    fn held_autonomous_weapon_fires_but_other_disabled_types_still_block() {
        fn fire(held: bool, emp: bool, contained: bool) -> (bool, bool) {
            let mut object = Object::new(ThingTemplate::new("HeldShooter"), ObjectId(1), Team::USA);
            crate::fixture_content::arm_slot_with_stats(
                &mut object,
                0,
                Weapon {
                    damage: 20.0,
                    range: 150.0,
                    last_fire_time: -10.0,
                    ..Weapon::default()
                },
            );
            object.status.disabled.held = held;
            object.status.disabled.emp = emp;
            object.transit.contained_by = contained.then_some(ObjectId(3));
            let capable = object.can_attack();
            let fired = object.fire_at(
                ObjectId(2),
                1.0,
                0,
                &mut crate::game_logic::combat::CombatSystem::new(),
                &mut crate::game_logic::host_attack_log::AttackEvents::default(),
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            (capable, fired)
        }
        assert_eq!(fire(false, false, false), (true, true));
        assert_eq!(fire(true, false, false), (true, true));
        assert_eq!(fire(true, true, false), (false, false));
        assert_eq!(fire(true, false, true), (true, false));
    }

    #[test]
    fn unarmed_victims_use_their_own_targetability_not_can_attack() {
        let id = ObjectId(17);
        let mut worker = Object::new(ThingTemplate::new("Worker"), id, Team::GLA);
        let mut peer = Object::new(ThingTemplate::new("Worker"), id, Team::GLA);
        assert!(!worker.is_kind_of(KindOf::Attackable));
        assert!(worker.is_targetable_by_enemy_of(Team::USA));
        assert!(peer.is_targetable_by_enemy_of(Team::USA));

        worker.status.masked = true;
        assert!(!worker.is_targetable_by_enemy_of(Team::USA));
        assert!(peer.is_targetable_by_enemy_of(Team::USA));
        worker.status.masked = false;
        worker.status.destroyed = true;
        assert!(!worker.is_targetable_by_enemy_of(Team::USA));
        assert!(peer.is_targetable_by_enemy_of(Team::USA));

        let mut protected_template = ThingTemplate::new("Protected");
        protected_template.add_kind_of(KindOf::Unattackable);
        peer = Object::new(protected_template, id, Team::GLA);
        assert!(!peer.is_targetable_by_enemy_of(Team::USA));
    }
}

#[cfg(test)]
#[path = "passive_shot_tests.rs"]
mod passive_shot_tests;
