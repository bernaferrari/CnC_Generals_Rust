//! Per-world weapon definitions and scheduled impacts.

use game_engine::common::common_services::CommonServices;
use game_engine::common::ini::ini_weapon::{
    WeaponStore as ParsedWeapons, WeaponTemplate as ParsedWeapon,
};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use crate::damage::{DamageType, DeathType};
use crate::{GameLogicError, GameLogicResult};

use super::masks_enums::*;
use super::template::WeaponTemplate;
use super::weapon_instance::Weapon;
use super::weapon_instance_combat::LiveProjectile;
use crate::system::engine_stores::WorldServices;
use game_engine::common::name_key_generator::{NameKeyGenerator, NameKeyNamespace};

/// Host-only admission memo. It follows this exact catalog through replacement;
/// it is not gameplay state and has no C++ Snapshot/Xfer field.
#[derive(Debug, Default, PartialEq, Eq)]
enum HostBootstrapAdmission {
    #[default]
    Pending,
    Complete,
}

#[derive(Debug)]
struct Definition {
    template: Arc<WeaponTemplate>,
    from_ini: bool,
}

/// Weapon store managing all weapon templates
#[derive(Debug)]
pub struct WeaponStore {
    histories: super::weapon_history::WeaponHistories,
    pub(super) projectiles: Vec<LiveProjectile>,
    pub(super) defenses: super::point_defense::Defenses,
    pub(super) streams: super::streams::Streams,
    weapon_templates: HashMap<String, Definition>,
    template_order: Vec<String>,
    common: Weak<CommonServices>,
    standalone_keys: Option<NameKeyNamespace>,
    pub(crate) delayed_damage_info: Vec<WeaponDelayedDamageInfo>,
    imported: Option<ParsedWeapons>,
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
            template_order: Vec::new(),
            common: Weak::new(),
            standalone_keys: None,
            delayed_damage_info: Vec::new(),
            imported: None,
            host_bootstrap_admission: HostBootstrapAdmission::Pending,
        }
    }

    pub fn init(&mut self) -> GameLogicResult<()> {
        let world = receiving_world()?;
        self.synchronize(world.common(), catalog(&world));
        Ok(())
    }

    fn matches(&self, source: &ParsedWeapons) -> bool {
        self.imported
            .as_ref()
            .is_some_and(|prior| prior.same_snapshot(source))
    }

    /// Import only changed parser rows. Explicit host definitions take priority.
    /// Parser and runtime locks never overlap, including on reference lookup.
    fn synchronize(&mut self, common: &Arc<CommonServices>, source: ParsedWeapons) {
        if self.matches(&source) {
            return;
        }
        // A detached store can be populated before installation. Re-intern
        // its names in order, leaving any already allocated weapons intact.
        if self.standalone_keys.take().is_some() {
            for name in &self.template_order {
                let row = self
                    .weapon_templates
                    .get_mut(name)
                    .expect("ordered weapon row");
                Arc::make_mut(&mut row.template).name_key =
                    NameKeyGenerator::name_to_key_on(common, name);
            }
        }
        self.common = Arc::downgrade(common);
        if self.imported.is_some() {
            self.weapon_templates.retain(|name, entry| {
                !entry.from_ini || source.find_template_by_name(name).is_some()
            });
            self.template_order
                .retain(|name| self.weapon_templates.contains_key(name));
        }
        for row in source.iter_templates() {
            let name = row.name.as_str();
            if name.is_empty() {
                continue;
            }
            if let Some(current) = self.weapon_templates.get(name) {
                if !current.from_ini
                    || self
                        .imported
                        .as_ref()
                        .and_then(|old| old.find_template_by_name(name))
                        .is_some_and(|old| std::ptr::eq(old, row))
                {
                    continue;
                }
            }
            self.insert(WeaponTemplate::from_parsed(row), true);
        }
        self.imported = Some(source);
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
        self.template_order.clear();
        self.clear_pending_fire();
        self.imported = None;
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
        self.weapon_templates.get(name).map(|entry| &entry.template)
    }

    /// Case-insensitive fallback for callers that do not have the original key.
    pub fn find_weapon_template_ci(&self, name: &str) -> Option<&Arc<WeaponTemplate>> {
        if let Some(found) = self.find_weapon_template(name) {
            return Some(found);
        }
        if name.eq_ignore_ascii_case("None") {
            return None;
        }
        self.template_order
            .iter()
            .find(|key| key.eq_ignore_ascii_case(name))
            .and_then(|key| self.find_weapon_template(key))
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
        self.insert(template.into(), false)
    }

    fn insert(&mut self, mut template: WeaponTemplate, from_ini: bool) -> Arc<WeaponTemplate> {
        if template.name_key == 0 && !template.name.is_empty() {
            template.name_key = match self.common.upgrade() {
                Some(common) => NameKeyGenerator::name_to_key_on(&common, &template.name),
                None => self
                    .standalone_keys
                    .get_or_insert_with(NameKeyNamespace::new)
                    .name_to_key(&template.name),
            };
        }
        // HistoricBonusWeapon belongs to this row. The receiver resolves the
        // authored name at fire time; no second lookup in a published parser.
        let name = template.name.clone();
        let template = Arc::new(template);
        let entry = Definition {
            template: Arc::clone(&template),
            from_ini,
        };
        if self.weapon_templates.insert(name.clone(), entry).is_none() {
            self.template_order.push(name);
        }
        template
    }

    pub fn get_template_count(&self) -> usize {
        self.weapon_templates.len()
    }

    pub fn get_delayed_damage_count(&self) -> usize {
        self.delayed_damage_info.len()
    }

    pub fn get_template_names(&self) -> Vec<String> {
        self.template_order.clone()
    }
}

impl Default for WeaponStore {
    fn default() -> Self {
        Self::new()
    }
}

// Weapon.cpp:1536-1586. A replacement is a distinct definition; live weapons
// retain the immutable row they were issued with.
impl WeaponTemplate {
    fn from_parsed(source: &ParsedWeapon) -> Self {
        let mut template = Self::new(source.name.as_str().to_owned());
        template.apply_damage_and_flight(source);
        template.apply_firing_cycle(source);
        template.apply_targeting_and_payload(source);
        template.apply_effects(source);
        template.apply_bonuses(source);
        template
    }

    fn apply_damage_and_flight(&mut self, source: &ParsedWeapon) {
        self.primary_damage = source.primary_damage;
        self.primary_damage_radius = source.damage_radius;
        self.secondary_damage = source.secondary_damage;
        self.secondary_damage_radius = source.secondary_damage_radius;
        self.attack_range = source.range;
        self.minimum_attack_range = source.min_range;
        self.weapon_speed = source.projectile_speed;
        self.min_weapon_speed = source.min_weapon_speed;
        self.is_scale_weapon_speed = source.scale_weapon_speed;
        self.aim_delta = source.acceptable_aim_delta;
        self.weapon_recoil = source.weapon_recoil;
        self.min_target_pitch = source.min_target_pitch;
        self.max_target_pitch = source.max_target_pitch;
        self.radius_damage_angle = source.radius_damage_angle;
    }

    fn apply_firing_cycle(&mut self, source: &ParsedWeapon) {
        self.min_delay_between_shots = source.min_delay_between_shots;
        self.max_delay_between_shots = source.max_delay_between_shots;
        self.clip_size = source.clip_size;
        self.clip_reload_time = source.clip_reload_time as i32;
        self.pre_attack_delay = source.pre_attack_delay as i32;
        self.auto_reload_when_idle_frames = source.auto_reload_when_idle;
        self.suspend_fx_delay = source.suspend_fx_delay;
        self.fire_sound_loop_time = source.fire_sound_loop_time;
        self.continuous_fire_coast_frames = source.continuous_fire_coast;
        self.continuous_fire_one_shots_needed = source.continuous_fire_one;
        self.continuous_fire_two_shots_needed = source.continuous_fire_two;
        self.shots_per_barrel = source.shots_per_barrel;
        self.historic_bonus_time = source.historic_bonus_time;
        self.historic_bonus_radius = source.historic_bonus_radius;
        self.historic_bonus_count = source.historic_bonus_count;
    }

    fn apply_targeting_and_payload(&mut self, source: &ParsedWeapon) {
        self.scatter_radius = source.scatter_radius;
        self.scatter_target_scalar = source.scatter_target_scalar;
        self.infantry_inaccuracy_dist = source.infantry_inaccuracy_dist;
        self.scatter_targets = source
            .scatter_targets
            .iter()
            .copied()
            .map(|(x, y)| Coord2D::new(x, y))
            .collect();
        self.anti_mask = WeaponAntiMask::new(source.anti_mask);
        // Weapon.cpp:170,1706 resolves NONE after parsing, including when
        // an override clears a previously inherited projectile.
        let projectile = source
            .effects
            .projectile_object
            .as_str()
            .split_whitespace()
            .next()
            .unwrap_or_default();
        if !projectile.eq_ignore_ascii_case("None") {
            self.projectile_name = projectile.to_owned();
        }
        self.projectile_stream_name = source.projectile_stream_name.clone();
        self.laser_name = source.laser_name.clone();
        self.laser_bone_name = source.laser_bone_name.clone();
        self.shock_wave_amount = source.shockwave_amount;
        self.shock_wave_radius = source.shockwave_radius;
        self.shock_wave_taper_off = source.shockwave_taper_off;
        self.request_assist_range = source.request_assist_range;
        self.continue_attack_range = source.continue_attack_range;
        self.damage_dealt_at_self_position = source.damage_dealt_at_self_position;
        self.leech_range_weapon = source.leech_range_weapon;
        self.capable_of_following_waypoint = source.capable_of_following_waypoints;
        self.is_shows_ammo_pips = source.shows_ammo_pips;
        self.allow_attack_garrisoned_bldgs = source.allow_attack_garrisoned_bldgs;
        self.play_fx_when_stealthed = source.play_fx_when_stealthed;
        self.die_on_detonate = source.die_on_detonate;
        self.affects_mask = WeaponAffectsMask::new(source.affects_mask);
        self.collide_mask = WeaponCollideMask::new(source.collide_mask);
        self.damage_type = DamageType::from_u32(source.damage_type_index as u32);
        self.death_type = DeathType::from_u32(source.death_type_index as u32);
        self.damage_status_type = ObjectStatusTypes::new(source.damage_status_type.max(0) as u32);
    }

    fn apply_effects(&mut self, source: &ParsedWeapon) {
        let sound = source.effects.sound_effect.as_str().trim();
        if !sound.is_empty() {
            self.fire_sound = generals_sim::weapon::WeaponSound::new(sound.to_string());
        }
        self.reload_type = match source.reload_type {
            1 => WeaponReloadType::NoReload,
            2 => WeaponReloadType::ReturnToBaseToReload,
            _ => WeaponReloadType::AutoReload,
        };
        self.prefire_type = match source.prefire_type {
            1 => WeaponPrefireType::PrefirePerAttack,
            2 => WeaponPrefireType::PrefirePerClip,
            _ => WeaponPrefireType::PrefirePerShot,
        };
        if let Some(name) = source.historic_bonus_weapon.as_deref() {
            self.set_historic_bonus_weapon_name(name);
        }
        self.fire_fx = source
            .fire_fx
            .clone()
            .map(|name| name.map(|name| generals_sim::weapon::WeaponFxName::new(&name)));
        self.projectile_detonate_fx = source
            .projectile_detonate_fx
            .clone()
            .map(|name| name.map(|name| generals_sim::weapon::WeaponFxName::new(&name)));
        self.fire_ocl_names = source.fire_ocl.clone();
        self.projectile_detonation_ocl_names = source.projectile_detonate_ocl.clone();
        self.projectile_exhaust_names = source.projectile_exhaust.clone();
    }

    fn apply_bonuses(&mut self, source: &ParsedWeapon) {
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
                self.extra_bonus
                    .get_or_insert_with(WeaponBonusSet::new)
                    .set_bonus(condition, bonus);
            }
        }
    }
}

fn receiving_world() -> GameLogicResult<Arc<WorldServices>> {
    crate::system::engine_stores::try_active_services().ok_or_else(|| {
        GameLogicError::SystemNotInitialized(
            "WeaponStore requires with_world_services / install_services".into(),
        )
    })
}

fn catalog(world: &WorldServices) -> ParsedWeapons {
    world.common().ini.weapon_handle().read().clone()
}

fn missing_store() -> GameLogicError {
    GameLogicError::SystemNotInitialized("Weapon store not initialized".into())
}

impl WorldServices {
    pub fn initialize_weapon_store(&self) {
        let source = catalog(self);
        self.weapon_store()
            .write()
            .get_or_insert_with(WeaponStore::new)
            .synchronize(self.common(), source);
    }

    /// Once admitted, ordinary lookups take shared borrows only.
    pub fn with_weapon_store<R>(&self, f: impl FnOnce(&WeaponStore) -> R) -> GameLogicResult<R> {
        let source = catalog(self);
        let cell = self.weapon_store();
        {
            let read = cell.read();
            let store = read.as_ref().ok_or_else(missing_store)?;
            if store.matches(&source) {
                return Ok(f(store));
            }
        }
        cell.write()
            .as_mut()
            .ok_or_else(missing_store)?
            .synchronize(self.common(), source);
        Ok(f(cell.read().as_ref().ok_or_else(missing_store)?))
    }

    pub fn with_weapon_store_mut<R>(
        &self,
        f: impl FnOnce(&mut WeaponStore) -> R,
    ) -> GameLogicResult<R> {
        let source = catalog(self);
        let cell = self.weapon_store();
        let mut write = cell.write();
        let store = write.as_mut().ok_or_else(missing_store)?;
        store.synchronize(self.common(), source);
        Ok(f(store))
    }
}

pub fn initialize_weapon_store() -> GameLogicResult<()> {
    receiving_world()?.initialize_weapon_store();
    Ok(())
}

pub fn with_weapon_store<F, R>(f: F) -> GameLogicResult<R>
where
    F: FnOnce(&WeaponStore) -> R,
{
    receiving_world()?.with_weapon_store(f)
}

pub fn with_weapon_store_mut<F, R>(f: F) -> GameLogicResult<R>
where
    F: FnOnce(&mut WeaponStore) -> R,
{
    receiving_world()?.with_weapon_store_mut(f)
}

pub fn shutdown_weapon_store() -> GameLogicResult<()> {
    *receiving_world()?.weapon_store().write() = None;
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

#[cfg(test)]
mod catalog_tests;
