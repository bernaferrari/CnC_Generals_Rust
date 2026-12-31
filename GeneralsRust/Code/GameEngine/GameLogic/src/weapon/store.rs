//! Per-world weapon definitions and scheduled impacts.

use std::collections::HashMap;
use std::sync::Arc;

use crate::damage::{DamageType, DeathType};
use crate::{GameLogicError, GameLogicResult};

use super::masks_enums::*;
use super::template::WeaponTemplate;
use super::weapon_instance::Weapon;
use super::weapon_instance_combat::LiveProjectile;
use crate::system::engine_stores::WorldServices;
use game_engine::common::name_key_generator::NameKeyGenerator;

/// Host-only admission memo. It follows this exact catalog through replacement;
/// it is not gameplay state and has no C++ Snapshot/Xfer field.
#[derive(Debug, Default, PartialEq, Eq)]
enum HostBootstrapAdmission {
    #[default]
    Pending,
    Complete,
}

/// Weapon store managing all weapon templates
#[derive(Debug)]
pub struct WeaponStore {
    histories: super::weapon_history::WeaponHistories,
    pub(super) projectiles: Vec<LiveProjectile>,
    pub(super) defenses: super::point_defense::Defenses,
    pub(super) streams: super::streams::Streams,
    pub(crate) weapon_templates: HashMap<String, Arc<WeaponTemplate>>,
    pub(crate) weapon_templates_by_key: HashMap<u32, Arc<WeaponTemplate>>,
    pub(crate) delayed_damage_info: Vec<WeaponDelayedDamageInfo>,
    last_imported_common_count: usize,
    host_bootstrap_admission: HostBootstrapAdmission,
}

pub use super::weapon_instance_combat::WeaponDelayedDamageInfo;

impl WeaponStore {
    pub fn new() -> Self {
        Self {
            histories: Default::default(),
            projectiles: Vec::new(),
            defenses: Default::default(),
            streams: Default::default(),
            weapon_templates: HashMap::new(),
            weapon_templates_by_key: HashMap::new(),
            delayed_damage_info: Vec::new(),
            last_imported_common_count: 0,
            host_bootstrap_admission: HostBootstrapAdmission::Pending,
        }
    }

    /// Initialize the weapon store
    pub fn init(&mut self) -> GameLogicResult<()> {
        self.import_common_weapon_templates();
        Ok(())
    }

    fn import_common_weapon_templates(&mut self) {
        game_engine::common::ini::ini_weapon::initialize_weapon_store();
        // Admission resolves authored references through the same parser store.
        // Own the immutable rows in authored order and release its guard before
        // calling admission; otherwise reference lookup reenters that write lock.
        let sources = {
            let Some(common) = game_engine::common::ini::ini_weapon::get_weapon_store() else {
                return;
            };
            let common_count = common.iter_templates().count();
            if common_count == self.last_imported_common_count {
                return;
            }
            self.last_imported_common_count = common_count;
            common.iter_templates().cloned().collect::<Vec<_>>()
        };
        for source in &sources {
            let name = source.name.as_str();
            if name.is_empty() || self.weapon_templates.contains_key(name) {
                continue;
            }
            let mut template = WeaponTemplate::new(name.to_string());
            template.primary_damage = source.primary_damage;
            template.primary_damage_radius = source.damage_radius;
            template.secondary_damage = source.secondary_damage;
            template.secondary_damage_radius = source.secondary_damage_radius;
            template.attack_range = source.range;
            template.minimum_attack_range = source.min_range;
            template.weapon_speed = source.projectile_speed;
            template.min_weapon_speed = source.min_weapon_speed;
            template.is_scale_weapon_speed = source.scale_weapon_speed;
            template.aim_delta = source.acceptable_aim_delta;
            template.weapon_recoil = source.weapon_recoil;
            template.min_target_pitch = source.min_target_pitch;
            template.max_target_pitch = source.max_target_pitch;
            template.radius_damage_angle = source.radius_damage_angle;
            template.min_delay_between_shots = source.min_delay_between_shots;
            template.max_delay_between_shots = source.max_delay_between_shots;
            template.clip_size = source.clip_size;
            template.clip_reload_time = source.clip_reload_time as i32;
            template.pre_attack_delay = source.pre_attack_delay as i32;
            template.auto_reload_when_idle_frames = source.auto_reload_when_idle;
            template.suspend_fx_delay = source.suspend_fx_delay;
            template.fire_sound_loop_time = source.fire_sound_loop_time;
            template.continuous_fire_coast_frames = source.continuous_fire_coast;
            template.continuous_fire_one_shots_needed = source.continuous_fire_one;
            template.continuous_fire_two_shots_needed = source.continuous_fire_two;
            template.shots_per_barrel = source.shots_per_barrel;
            template.historic_bonus_time = source.historic_bonus_time;
            template.historic_bonus_radius = source.historic_bonus_radius;
            template.historic_bonus_count = source.historic_bonus_count;
            template.scatter_radius = source.scatter_radius;
            template.scatter_target_scalar = source.scatter_target_scalar;
            template.infantry_inaccuracy_dist = source.infantry_inaccuracy_dist;
            template.scatter_targets = source
                .scatter_targets
                .iter()
                .copied()
                .map(|(x, y)| Coord2D::new(x, y))
                .collect();
            template.anti_mask = WeaponAntiMask::new(source.anti_mask);
            template.projectile_name = source.projectile_template.as_str().to_string();
            template.projectile_stream_name = source.projectile_stream_name.clone();
            template.laser_name = source.laser_name.clone();
            template.laser_bone_name = source.laser_bone_name.clone();
            template.shock_wave_amount = source.shockwave_amount;
            template.shock_wave_radius = source.shockwave_radius;
            template.shock_wave_taper_off = source.shockwave_taper_off;
            template.request_assist_range = source.request_assist_range;
            template.continue_attack_range = source.continue_attack_range;
            template.damage_dealt_at_self_position = source.damage_dealt_at_self_position;
            template.leech_range_weapon = source.leech_range_weapon;
            template.capable_of_following_waypoint = source.capable_of_following_waypoints;
            template.is_shows_ammo_pips = source.shows_ammo_pips;
            template.allow_attack_garrisoned_bldgs = source.allow_attack_garrisoned_bldgs;
            template.play_fx_when_stealthed = source.play_fx_when_stealthed;
            template.die_on_detonate = source.die_on_detonate;
            template.affects_mask = WeaponAffectsMask::new(source.affects_mask);
            template.collide_mask = WeaponCollideMask::new(source.collide_mask);
            template.damage_type = DamageType::from_u32(source.damage_type_index as u32);
            template.death_type = DeathType::from_u32(source.death_type_index as u32);
            template.damage_status_type =
                ObjectStatusTypes::new(source.damage_status_type.max(0) as u32);
            let sound = source.effects.sound_effect.as_str().trim();
            if !sound.is_empty() {
                template.fire_sound = generals_sim::weapon::WeaponSound::new(sound.to_string());
            }
            template.reload_type = match source.reload_type {
                1 => WeaponReloadType::NoReload,
                2 => WeaponReloadType::ReturnToBaseToReload,
                _ => WeaponReloadType::AutoReload,
            };
            template.prefire_type = match source.prefire_type {
                1 => WeaponPrefireType::PrefirePerAttack,
                2 => WeaponPrefireType::PrefirePerClip,
                _ => WeaponPrefireType::PrefirePerShot,
            };
            if let Some(name) = source.historic_bonus_weapon.as_deref() {
                template.set_historic_bonus_weapon_name(name);
            }
            template.fire_fx = source
                .fire_fx
                .clone()
                .map(|name| name.map(|name| generals_sim::weapon::WeaponFxName::new(&name)));
            template.projectile_detonate_fx = source
                .projectile_detonate_fx
                .clone()
                .map(|name| name.map(|name| generals_sim::weapon::WeaponFxName::new(&name)));
            template.fire_ocl_names = source.fire_ocl.clone();
            template.projectile_detonation_ocl_names = source.projectile_detonate_ocl.clone();
            template.projectile_exhaust_names = source.projectile_exhaust.clone();
            for (condition, row) in source.weapon_bonus.iter().enumerate() {
                let Some(condition) = bonus_condition_from_index(condition) else {
                    continue;
                };
                let mut bonus = WeaponBonus::new();
                let mut used = false;
                for (field, value) in row.iter().copied().enumerate() {
                    if (value - 1.0).abs() > f32::EPSILON
                        && let Some(field) = bonus_field_from_index(field)
                    {
                        bonus.set_field(field, value);
                        used = true;
                    }
                }
                if used {
                    template
                        .extra_bonus
                        .get_or_insert_with(WeaponBonusSet::new)
                        .set_bonus(condition, bonus);
                }
            }
            self.add_weapon_template(template);
        }
        let pending: Vec<(String, String)> = self
            .weapon_templates
            .iter()
            .filter_map(|(name, template)| {
                if template.historic_bonus_weapon.is_none()
                    && !template.historic_bonus_weapon_name.is_empty()
                {
                    Some((name.clone(), template.historic_bonus_weapon_name.clone()))
                } else {
                    None
                }
            })
            .collect();
        for (owner, bonus_name) in pending {
            let Some(bonus) = self.find_weapon_template_ci(&bonus_name).cloned() else {
                continue;
            };
            let Some(existing) = self.weapon_templates.get(&owner).cloned() else {
                continue;
            };
            let mut updated = (*existing).clone();
            updated.historic_bonus_weapon = Some(Arc::downgrade(&bonus));
            let key = updated.name_key;
            let arc = Arc::new(updated);
            self.weapon_templates.insert(owner, Arc::clone(&arc));
            if key != 0 {
                self.weapon_templates_by_key.insert(key, arc);
            }
        }
    }

    pub(super) fn clear_pending_fire(&mut self) {
        self.delayed_damage_info.clear();
        self.projectiles.clear();
        self.defenses.clear();
        self.streams.clear();
    }

    /// Reset the weapon store.
    pub fn reset(&mut self) -> GameLogicResult<()> {
        self.histories = Default::default();
        self.weapon_templates.clear();
        self.weapon_templates_by_key.clear();
        self.clear_pending_fire();
        self.last_imported_common_count = 0;
        self.host_bootstrap_admission = HostBootstrapAdmission::Pending;
        Ok(())
    }

    /// Whether Main completed fallback admission into this exact store.
    /// Query together with the requested definition under the existing borrow.
    pub fn host_bootstrap_is_complete(&self) -> bool {
        self.host_bootstrap_admission == HostBootstrapAdmission::Complete
    }

    /// Record completion only after Main releases all parser/seed callbacks.
    /// Constructing or resetting a store leaves admission pending.
    pub fn mark_host_bootstrap_complete(&mut self) {
        self.host_bootstrap_admission = HostBootstrapAdmission::Complete;
    }

    /// Preserve insertion order and release the definition lock before damage
    /// can dispatch callbacks or schedule a second impact.
    pub fn resolve_due(world: &Arc<WorldServices>, frame: u32) -> GameLogicResult<()> {
        // PointDefenseLaserUpdate fires a temporary weapon before the
        // projectile callback, so lethal intercepts suppress this tick's hit.
        let mut result = super::point_defense::update(world, frame);
        let (mut due, mut flying, has_streams) = {
            let cell = world.weapon_store();
            let mut guard = cell.write();
            let Some(store) = guard.as_mut() else {
                return Ok(());
            };
            let due = store
                .delayed_damage_info
                .extract_if(.., |hit| hit.frame <= frame)
                .collect::<Vec<_>>();
            (
                due,
                std::mem::take(&mut store.projectiles),
                !store.streams.is_empty(),
            )
        };
        if !flying.is_empty() || has_streams {
            // A target lookup or a damage callback must not re-enter the store.
            let contacts = super::interception::ContactScene::capture(world, &flying);
            flying.retain_mut(
                |shot| match shot.advance(world, frame, &contacts, &mut due) {
                    Ok(alive) => alive,
                    Err(crate::object::ObjectError::WeaponImpactBusy) => true,
                    Err(err) => {
                        result = Err(GameLogicError::ModuleError(err.to_string()));
                        false
                    }
                },
            );
            let presentation = {
                let cell = world.weapon_store();
                let mut guard = cell.write();
                let store = guard.as_mut().ok_or_else(|| {
                    GameLogicError::ModuleError("weapon store removed in flight".into())
                })?;
                flying.append(&mut store.projectiles);
                store.projectiles = flying;
                (!store.streams.is_empty()).then(|| {
                    let live = store
                        .projectiles
                        .iter()
                        .map(LiveProjectile::sample)
                        .collect();
                    store.streams.refresh(&live, frame)
                })
            };
            if let Some(presentation) = presentation {
                presentation.publish(world);
            }
            due.sort_by_key(|impact| impact.frame);
        }
        // A contended target can retry after its guard drops. Never replay
        // completed impacts or let one failed hit discard the rest of a volley.
        let mut deferred = Vec::new();
        for impact in due {
            match impact.resolve(world) {
                Ok(()) => (),
                Err(crate::object::ObjectError::WeaponImpactBusy) => deferred.push(impact),
                Err(error) if result.is_ok() => {
                    result = Err(GameLogicError::ModuleError(error.to_string()))
                }
                Err(error) => log::warn!("additional weapon impact failed: {error}"),
            }
        }
        if !deferred.is_empty() {
            let cell = world.weapon_store();
            let mut guard = cell.write();
            let store = guard.as_mut().ok_or_else(|| {
                GameLogicError::ModuleError("weapon store removed during delivery".into())
            })?;
            deferred.append(&mut store.delayed_damage_info);
            store.delayed_damage_info = deferred;
        }
        result
    }

    /// Find weapon template by name.
    ///
    /// C++ `WeaponStore::findWeaponTemplate` uses `nameToKey`, which is
    /// case-sensitive. `"None"` in any case is missing.
    pub fn find_weapon_template(&self, name: &str) -> Option<&Arc<WeaponTemplate>> {
        if name.eq_ignore_ascii_case("None") {
            return None;
        }
        self.weapon_templates.get(name)
    }

    /// Case-insensitive fallback for callers that do not have the original key.
    pub fn find_weapon_template_ci(&self, name: &str) -> Option<&Arc<WeaponTemplate>> {
        if let Some(found) = self.find_weapon_template(name) {
            return Some(found);
        }
        if name.eq_ignore_ascii_case("None") {
            return None;
        }
        self.weapon_templates
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, template)| template)
    }

    /// Create a new weapon instance
    pub fn allocate_new_weapon(
        &self,
        template: &Arc<WeaponTemplate>,
        weapon_slot: WeaponSlotType,
    ) -> Weapon {
        Weapon::new(Arc::clone(template), weapon_slot)
    }

    /// Add a new weapon template. Assigns a NameKey when the leftover key is 0.
    pub fn add_weapon_template(
        &mut self,
        template: impl Into<WeaponTemplate>,
    ) -> Arc<WeaponTemplate> {
        let mut template = template.into();
        if template.name_key == 0 && !template.name.is_empty() {
            template.name_key = NameKeyGenerator::name_to_key(&template.name);
        }
        template.fill_historic_bonus_weapon_name();
        if template.historic_bonus_weapon.is_none()
            && !template.historic_bonus_weapon_name.is_empty()
        {
            template.historic_bonus_weapon = self
                .find_weapon_template_ci(&template.historic_bonus_weapon_name)
                .map(Arc::downgrade);
        }
        let name = template.name.clone();
        let name_key = template.name_key;
        let arc_template = Arc::new(template);

        self.weapon_templates
            .insert(name, Arc::clone(&arc_template));
        if name_key != 0 {
            self.weapon_templates_by_key
                .insert(name_key, Arc::clone(&arc_template));
        }

        arc_template
    }

    pub fn get_template_count(&self) -> usize {
        self.weapon_templates.len()
    }

    pub fn get_delayed_damage_count(&self) -> usize {
        self.delayed_damage_info.len()
    }

    pub fn get_template_names(&self) -> Vec<String> {
        self.weapon_templates.keys().cloned().collect()
    }
}

impl Default for WeaponStore {
    fn default() -> Self {
        Self::new()
    }
}

fn try_weapon_store_cell() -> Option<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::WorldDefStores,
        Option<WeaponStore>,
    >,
> {
    crate::system::engine_stores::try_active_services().map(|services| services.weapon_store())
}

fn weapon_store_cell() -> GameLogicResult<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::WorldDefStores,
        Option<WeaponStore>,
    >,
> {
    try_weapon_store_cell().ok_or_else(|| {
        GameLogicError::SystemNotInitialized(
            "WeaponStore requires with_world_services / install_services (no process bag)".into(),
        )
    })
}

/// Initialize the per-world weapon store
pub fn initialize_weapon_store() -> GameLogicResult<()> {
    let cell = weapon_store_cell()?;
    let mut store = cell.write();

    if store.is_none() {
        let mut weapon_store = WeaponStore::new();
        weapon_store.init()?;
        *store = Some(weapon_store);
    } else if let Some(weapon_store) = store.as_mut() {
        weapon_store.import_common_weapon_templates();
    }

    Ok(())
}

/// Get reference to the active world's weapon store
pub fn with_weapon_store<F, R>(f: F) -> GameLogicResult<R>
where
    F: FnOnce(&WeaponStore) -> R,
{
    let cell = weapon_store_cell()?;
    {
        let mut store = cell.write();
        if let Some(weapon_store) = store.as_mut() {
            weapon_store.import_common_weapon_templates();
        }
    }
    let store = cell.read();

    match store.as_ref() {
        Some(weapon_store) => Ok(f(weapon_store)),
        None => Err(GameLogicError::SystemNotInitialized(
            "Weapon store not initialized".to_string(),
        )),
    }
}

/// Get mutable reference to the active world's weapon store
pub fn with_weapon_store_mut<F, R>(f: F) -> GameLogicResult<R>
where
    F: FnOnce(&mut WeaponStore) -> R,
{
    let cell = weapon_store_cell()?;
    let mut store = cell.write();

    match store.as_mut() {
        Some(weapon_store) => {
            weapon_store.import_common_weapon_templates();
            Ok(f(weapon_store))
        }
        None => Err(GameLogicError::SystemNotInitialized(
            "Weapon store not initialized".to_string(),
        )),
    }
}

/// Shutdown the active world's weapon store.
pub fn shutdown_weapon_store() -> GameLogicResult<()> {
    let cell = weapon_store_cell()?;
    let mut store = cell.write();
    *store = None;
    Ok(())
}

fn bonus_field_from_index(index: usize) -> Option<WeaponBonusField> {
    Some(match index {
        0 => WeaponBonusField::Damage,
        1 => WeaponBonusField::Radius,
        2 => WeaponBonusField::Range,
        3 => WeaponBonusField::RateOfFire,
        4 => WeaponBonusField::PreAttack,
        _ => return None,
    })
}

fn bonus_condition_from_index(index: usize) -> Option<WeaponBonusConditionType> {
    use WeaponBonusConditionType::*;
    Some(match index {
        0 => Garrisoned,
        1 => Horde,
        2 => ContinuousFireMean,
        3 => ContinuousFireFast,
        4 => Nationalism,
        5 => PlayerUpgrade,
        6 => DroneSpotting,
        7 => Demoralized,
        8 => Enthusiastic,
        9 => Veteran,
        10 => Elite,
        11 => Hero,
        12 => BattleplanBombardment,
        13 => BattleplanHoldtheLine,
        14 => BattleplanSearchAndDestroy,
        15 => Subliminal,
        16 => SoloHumanEasy,
        17 => SoloHumanNormal,
        18 => SoloHumanHard,
        19 => SoloAiEasy,
        20 => SoloAiNormal,
        21 => SoloAiHard,
        22 => TargetFaerieFire,
        23 => Fanaticism,
        24 => FrenzyOne,
        25 => FrenzyTwo,
        26 => FrenzyThree,
        _ => return None,
    })
}
