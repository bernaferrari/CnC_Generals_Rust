////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! FILE: ini_weapon.rs
//! Author: Colin Day, November 2001 (Converted to Rust)
//! Desc:   Parsing Weapon INI entries

use crate::common::ascii_string::AsciiString;
use crate::common::ini::INILoadType;
use crate::common::owned_lock::ProjectedWriteGuard;
use std::collections::HashMap;
use std::sync::Arc;

/// Result type for weapon parsing operations
pub type WeaponResult<T> = Result<T, WeaponError>;

/// Errors that can occur during weapon parsing
#[derive(Debug, Clone, PartialEq)]
pub enum WeaponError {
    InvalidName,
    InvalidType,
    ParseError(String),
    StoreError(String),
    NotFound,
    AlreadyExists,
}

const CPP_WEAPON_TEMPLATE_FIELDS: &[&str] = &[
    "PrimaryDamage",
    "PrimaryDamageRadius",
    "SecondaryDamage",
    "SecondaryDamageRadius",
    "ShockWaveAmount",
    "ShockWaveRadius",
    "ShockWaveTaperOff",
    "AttackRange",
    "MinimumAttackRange",
    "RequestAssistRange",
    "AcceptableAimDelta",
    "ScatterRadius",
    "ScatterTargetScalar",
    "ScatterRadiusVsInfantry",
    "DamageType",
    "DamageStatusType",
    "DeathType",
    "WeaponSpeed",
    "MinWeaponSpeed",
    "ScaleWeaponSpeed",
    "WeaponRecoil",
    "MinTargetPitch",
    "MaxTargetPitch",
    "RadiusDamageAngle",
    "ProjectileObject",
    "FireSound",
    "FireSoundLoopTime",
    "FireFX",
    "ProjectileDetonationFX",
    "FireOCL",
    "ProjectileDetonationOCL",
    "ProjectileExhaust",
    "VeterancyFireFX",
    "VeterancyProjectileDetonationFX",
    "VeterancyFireOCL",
    "VeterancyProjectileDetonationOCL",
    "VeterancyProjectileExhaust",
    "ClipSize",
    "ContinuousFireOne",
    "ContinuousFireTwo",
    "ContinuousFireCoast",
    "AutoReloadWhenIdle",
    "ClipReloadTime",
    "DelayBetweenShots",
    "ShotsPerBarrel",
    "DamageDealtAtSelfPosition",
    "RadiusDamageAffects",
    "ProjectileCollidesWith",
    "AntiAirborneVehicle",
    "AntiGround",
    "AntiProjectile",
    "AntiSmallMissile",
    "AntiMine",
    "AntiParachute",
    "AntiAirborneInfantry",
    "AntiBallisticMissile",
    "AutoReloadsClip",
    "ProjectileStreamName",
    "LaserName",
    "LaserBoneName",
    "WeaponBonus",
    "HistoricBonusTime",
    "HistoricBonusRadius",
    "HistoricBonusCount",
    "HistoricBonusWeapon",
    "LeechRangeWeapon",
    "ScatterTarget",
    "CapableOfFollowingWaypoints",
    "ShowsAmmoPips",
    "AllowAttackGarrisonedBldgs",
    "PlayFXWhenStealthed",
    "PreAttackDelay",
    "PreAttackType",
    "ContinueAttackRange",
    "SuspendFXDelay",
    "MissileCallsOnDie",
];

fn is_cpp_weapon_template_field(key: &str) -> bool {
    CPP_WEAPON_TEMPLATE_FIELDS
        .iter()
        .any(|field| field.eq_ignore_ascii_case(key))
}

fn parse_cpp_weapon_field_for_table(value: &str) -> Result<Box<dyn std::any::Any>, String> {
    Ok(Box::new(AsciiString::from(value)) as Box<dyn std::any::Any>)
}

impl std::fmt::Display for WeaponError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WeaponError::InvalidName => write!(f, "Invalid weapon name"),
            WeaponError::InvalidType => write!(f, "Invalid weapon type"),
            WeaponError::ParseError(msg) => write!(f, "Parse error: {}", msg),
            WeaponError::StoreError(msg) => write!(f, "Weapon store error: {}", msg),
            WeaponError::NotFound => write!(f, "Weapon not found"),
            WeaponError::AlreadyExists => write!(f, "Weapon already exists"),
        }
    }
}

impl std::error::Error for WeaponError {}

/// Weapon damage types
#[derive(Debug, Clone, PartialEq)]
pub enum DamageType {
    Physical,
    Explosive,
    Fire,
    Chemical,
    Electrical,
    Radiation,
    Laser,
    Plasma,
    Kinetic,
    Armor,
    Structure,
    Custom(String),
}

impl DamageType {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "physical" => Self::Physical,
            "explosive" => Self::Explosive,
            "fire" => Self::Fire,
            "chemical" => Self::Chemical,
            "electrical" => Self::Electrical,
            "radiation" => Self::Radiation,
            "laser" => Self::Laser,
            "plasma" => Self::Plasma,
            "kinetic" => Self::Kinetic,
            "armor" => Self::Armor,
            "structure" => Self::Structure,
            _ => Self::Custom(s.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Physical => "Physical",
            Self::Explosive => "Explosive",
            Self::Fire => "Fire",
            Self::Chemical => "Chemical",
            Self::Electrical => "Electrical",
            Self::Radiation => "Radiation",
            Self::Laser => "Laser",
            Self::Plasma => "Plasma",
            Self::Kinetic => "Kinetic",
            Self::Armor => "Armor",
            Self::Structure => "Structure",
            Self::Custom(name) => name,
        }
    }
}

/// Weapon attack types
#[derive(Debug, Clone, PartialEq)]
pub enum AttackType {
    Direct,
    Area,
    Projectile,
    Beam,
    Hitscan,
    Guided,
    Ballistic,
    Custom(String),
}

impl AttackType {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "direct" => Self::Direct,
            "area" => Self::Area,
            "projectile" => Self::Projectile,
            "beam" => Self::Beam,
            "hitscan" => Self::Hitscan,
            "guided" => Self::Guided,
            "ballistic" => Self::Ballistic,
            _ => Self::Custom(s.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Direct => "Direct",
            Self::Area => "Area",
            Self::Projectile => "Projectile",
            Self::Beam => "Beam",
            Self::Hitscan => "Hitscan",
            Self::Guided => "Guided",
            Self::Ballistic => "Ballistic",
            Self::Custom(name) => name,
        }
    }
}

/// Weapon firing effects
#[derive(Debug, Clone)]
pub struct FiringEffects {
    pub muzzle_flash: AsciiString,
    pub projectile_object: AsciiString,
    pub hit_effect: AsciiString,
    pub miss_effect: AsciiString,
    pub sound_effect: AsciiString,
    pub tracer_effect: AsciiString,
}

impl Default for FiringEffects {
    fn default() -> Self {
        Self {
            muzzle_flash: AsciiString::from(""),
            projectile_object: AsciiString::from(""),
            hit_effect: AsciiString::from(""),
            miss_effect: AsciiString::from(""),
            sound_effect: AsciiString::from(""),
            tracer_effect: AsciiString::from(""),
        }
    }
}

/// Weapon template definition
#[derive(Debug, Clone)]
pub struct WeaponTemplate {
    pub name: AsciiString,
    pub display_name: AsciiString,
    pub damage_type: DamageType,
    pub attack_type: AttackType,
    pub primary_damage: f32,
    pub secondary_damage: f32,
    pub damage_radius: f32,
    pub range: f32,
    pub min_range: f32,
    pub rate_of_fire: f32,
    pub reload_time: f32,
    pub accuracy: f32,
    pub projectile_speed: f32,
    pub acceptable_aim_delta: f32,
    pub min_weapon_speed: f32,
    pub scale_weapon_speed: bool,
    pub weapon_recoil: f32,
    pub min_target_pitch: f32,
    pub max_target_pitch: f32,
    pub radius_damage_angle: f32,
    pub fire_sound_loop_time: u32,
    pub continuous_fire_coast: u32,
    pub clip_reload_time: u32,
    pub auto_reload_when_idle: u32,
    /// C++ `m_antiMask`. Starts as `WEAPON_ANTI_GROUND` (0x02).
    pub anti_mask: u32,
    pub fire_fx: [Option<String>; 4],
    pub projectile_detonate_fx: [Option<String>; 4],
    pub fire_ocl: [Option<String>; 4],
    pub projectile_detonate_ocl: [Option<String>; 4],
    pub projectile_exhaust: [Option<String>; 4],
    pub clip_size: i32,
    pub continuous_fire_one: i32,
    pub continuous_fire_two: i32,
    pub shots_per_barrel: i32,
    pub historic_bonus_time: u32,
    pub historic_bonus_radius: f32,
    pub historic_bonus_count: i32,
    pub pre_attack_delay: u32,
    pub continue_attack_range: f32,
    pub suspend_fx_delay: u32,
    pub min_delay_between_shots: i32,
    pub max_delay_between_shots: i32,
    pub damage_dealt_at_self_position: bool,
    pub leech_range_weapon: bool,
    pub play_fx_when_stealthed: bool,
    pub die_on_detonate: bool,
    pub capable_of_following_waypoints: bool,
    pub shows_ammo_pips: bool,
    pub allow_attack_garrisoned_bldgs: bool,
    pub reload_type: i32,
    pub prefire_type: i32,
    pub damage_type_index: i32,
    pub damage_status_type: i32,
    pub death_type_index: i32,
    pub affects_mask: u32,
    pub collide_mask: u32,
    pub shockwave_amount: f32,
    pub shockwave_radius: f32,
    pub shockwave_taper_off: f32,
    pub projectile_stream_name: String,
    pub laser_name: String,
    pub laser_bone_name: String,
    pub historic_bonus_weapon: Option<String>,
    pub secondary_damage_radius: f32,
    pub request_assist_range: f32,
    pub scatter_radius: f32,
    pub scatter_target_scalar: f32,
    pub infantry_inaccuracy_dist: f32,
    pub projectile_count: u32,
    pub ammo_capacity: u32,
    pub penetration: f32,
    pub armor_piercing: f32,
    pub can_target_air: bool,
    pub can_target_ground: bool,
    pub can_target_water: bool,
    pub can_target_stealth: bool,
    pub can_fire_while_moving: bool,
    pub requires_los: bool, // Line of sight
    pub effects: FiringEffects,
    pub damage_fx_template: AsciiString,
    pub prerequisites: Vec<AsciiString>,
    pub properties: HashMap<String, String>,
    /// C++ `m_bonus[condition][field]`. Unset cells are `1.0`.
    pub weapon_bonus: [[f32; 5]; 27],
    /// Repeated `ScatterTarget = x y` lines (C++ appends).
    pub scatter_targets: Vec<(f32, f32)>,
}

impl WeaponTemplate {
    pub fn new(name: AsciiString) -> Self {
        // C++ WeaponTemplate::WeaponTemplate (Weapon.cpp:231-303)
        Self {
            name,
            display_name: AsciiString::from(""),
            damage_type: DamageType::Explosive,
            attack_type: AttackType::Direct,
            primary_damage: 0.0,
            secondary_damage: 0.0,
            damage_radius: 0.0,
            range: 0.0,
            min_range: 0.0,
            rate_of_fire: 0.0,
            reload_time: 0.0,
            accuracy: 1.0,
            projectile_speed: 999999.0,
            acceptable_aim_delta: 0.0,
            min_weapon_speed: 999999.0,
            scale_weapon_speed: false,
            weapon_recoil: 0.0,
            min_target_pitch: -std::f32::consts::PI,
            max_target_pitch: std::f32::consts::PI,
            radius_damage_angle: std::f32::consts::PI,
            fire_sound_loop_time: 0,
            continuous_fire_coast: 0,
            clip_reload_time: 0,
            anti_mask: 0x02,
            fire_fx: [None, None, None, None],
            projectile_detonate_fx: [None, None, None, None],
            fire_ocl: [None, None, None, None],
            projectile_detonate_ocl: [None, None, None, None],
            projectile_exhaust: [None, None, None, None],
            clip_size: 0,
            continuous_fire_one: i32::MAX,
            continuous_fire_two: i32::MAX,
            shots_per_barrel: 1,
            historic_bonus_time: 0,
            historic_bonus_radius: 0.0,
            historic_bonus_count: 0,
            damage_type_index: 0,
            damage_status_type: 0,
            death_type_index: 0,
            pre_attack_delay: 0,
            continue_attack_range: 0.0,
            suspend_fx_delay: 0,
            min_delay_between_shots: 0,
            max_delay_between_shots: 0,
            damage_dealt_at_self_position: false,
            leech_range_weapon: false,
            play_fx_when_stealthed: false,
            die_on_detonate: false,
            capable_of_following_waypoints: false,
            shows_ammo_pips: false,
            allow_attack_garrisoned_bldgs: false,
            reload_type: 0,
            prefire_type: 0,
            affects_mask: 0x0E,
            collide_mask: 0x04,
            shockwave_amount: 0.0,
            shockwave_radius: 0.0,
            shockwave_taper_off: 0.0,
            projectile_stream_name: String::new(),
            laser_name: String::new(),
            laser_bone_name: String::new(),
            historic_bonus_weapon: None,
            secondary_damage_radius: 0.0,
            request_assist_range: 0.0,
            scatter_radius: 0.0,
            scatter_target_scalar: 0.0,
            infantry_inaccuracy_dist: 0.0,
            auto_reload_when_idle: 0,
            projectile_count: 1,
            ammo_capacity: 0,
            penetration: 0.0,
            armor_piercing: 1.0,
            can_target_air: false,
            can_target_ground: true,
            can_target_water: false,
            can_target_stealth: false,
            can_fire_while_moving: false,
            requires_los: true,
            effects: FiringEffects::default(),
            damage_fx_template: AsciiString::from(""),
            prerequisites: Vec::new(),
            properties: HashMap::new(),
            weapon_bonus: [[1.0; 5]; 27],
            scatter_targets: Vec::new(),
        }
    }

    /// Get the field parse table for this template
    pub fn get_field_parse(
        &self,
    ) -> Vec<(
        &'static str,
        fn(&str) -> Result<Box<dyn std::any::Any>, String>,
    )> {
        CPP_WEAPON_TEMPLATE_FIELDS
            .iter()
            .map(|field| {
                (
                    *field,
                    parse_cpp_weapon_field_for_table
                        as fn(&str) -> Result<Box<dyn std::any::Any>, String>,
                )
            })
            .collect()
    }

    /// Update template from properties
    pub fn update_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
    ) -> WeaponResult<()> {
        let mut entries: Vec<(&String, &String)> = properties.iter().collect();
        entries.sort_by(|a, b| weapon_property_order(a.0).cmp(&weapon_property_order(b.0)));
        for (key, value) in entries {
            let field = key
                .rsplit_once('#')
                .filter(|(_, repeat)| repeat.parse::<usize>().is_ok())
                .map_or(key.as_str(), |(base, _)| base);
            self.apply_field(field, value)?;
        }
        Ok(())
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    pub fn is_valid(&self) -> bool {
        // C++ accepts utility/FX weapons with zero damage (for example
        // `ScorpionTankGunFXWeapon`) and data-only weapons with no conventional
        // attack range. Field parsers validate malformed values; the template
        // itself only requires a name.
        !self.name.is_empty()
    }

    pub fn can_target(&self, target_type: &str) -> bool {
        match target_type.to_lowercase().as_str() {
            "air" | "aircraft" => self.can_target_air,
            "ground" | "land" => self.can_target_ground,
            "water" | "naval" => self.can_target_water,
            "stealth" => self.can_target_stealth,
            _ => false,
        }
    }
}

/// C++ Weapon.cpp:1546-1586 keeps exact names in declaration order.
/// A snapshot shares immutable rows until this parser edits a definition.
#[derive(Debug, Clone, Default)]
pub struct WeaponStore {
    rows: Arc<WeaponRows>,
}

#[derive(Debug, Clone, Default)]
struct WeaponRows {
    indices: HashMap<String, usize>,
    ordered: Vec<(String, Arc<WeaponTemplate>)>,
}

impl WeaponStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Identity check for consumers already holding a snapshot of this catalog.
    pub fn same_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.rows, &other.rows)
    }

    pub fn find_template(&self, name: &AsciiString) -> Option<&WeaponTemplate> {
        self.find_template_by_name(name.as_str())
    }

    pub fn find_template_by_name(&self, name: &str) -> Option<&WeaponTemplate> {
        let index = *self.rows.indices.get(name)?;
        Some(&self.rows.ordered[index].1)
    }

    pub fn iter_templates(&self) -> impl Iterator<Item = &WeaponTemplate> {
        self.rows.ordered.iter().map(|(_, row)| row.as_ref())
    }

    pub fn find_template_mut(&mut self, name: &AsciiString) -> Option<&mut WeaponTemplate> {
        let index = *self.rows.indices.get(name.as_str())?;
        Some(Arc::make_mut(
            &mut Arc::make_mut(&mut self.rows).ordered[index].1,
        ))
    }

    pub fn new_template(&mut self, name: AsciiString) -> &mut WeaponTemplate {
        self.insert(WeaponTemplate::new(name))
    }

    pub fn register_template(&mut self, template: WeaponTemplate) {
        self.insert(template);
    }

    fn insert(&mut self, template: WeaponTemplate) -> &mut WeaponTemplate {
        let rows = Arc::make_mut(&mut self.rows);
        let key = template.name.as_str();
        let index = if let Some(&index) = rows.indices.get(key) {
            rows.ordered[index].1 = Arc::new(template);
            index
        } else {
            let index = rows.ordered.len();
            rows.indices.insert(key.to_owned(), index);
            rows.ordered.push((key.to_owned(), Arc::new(template)));
            index
        };
        Arc::make_mut(&mut rows.ordered[index].1)
    }

    pub fn register_definition(
        &mut self,
        name: AsciiString,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
    ) -> WeaponResult<()> {
        self.edit_definition(name, load_type, |template| {
            template.update_from_properties(properties)
        })
    }

    pub(super) fn register_fields(
        &mut self,
        name: AsciiString,
        fields: &[(String, String)],
        load_type: INILoadType,
    ) -> WeaponResult<()> {
        self.edit_definition(name, load_type, |template| {
            for (key, value) in fields {
                template.apply_field(key, value)?;
            }
            Ok(())
        })
    }

    fn edit_definition(
        &mut self,
        name: AsciiString,
        load_type: INILoadType,
        edit: impl FnOnce(&mut WeaponTemplate) -> WeaponResult<()>,
    ) -> WeaponResult<()> {
        let mut template = if let Some(existing) = self.find_template(&name).cloned() {
            if load_type != INILoadType::CreateOverrides {
                return Err(WeaponError::AlreadyExists);
            }
            existing
        } else {
            WeaponTemplate::new(name)
        };

        edit(&mut template)?;
        if !template.is_valid() {
            return Err(WeaponError::ParseError(
                "Invalid weapon template configuration".to_string(),
            ));
        }

        self.register_template(template);
        Ok(())
    }

    pub fn get_template_names(&self) -> Vec<&String> {
        self.rows.ordered.iter().map(|(name, _)| name).collect()
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn get_template_count(&self) -> usize {
        self.rows.ordered.len()
    }
}

fn ini_weapon_cell() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::GameplayIniDefs,
    WeaponStore,
> {
    crate::common::common_services::common_services()
        .ini
        .weapon_handle()
}

/// Initialize the weapon store on the published CommonServices (idempotent).
pub fn initialize_weapon_store() {
    let _ = ini_weapon_cell();
}

/// Get a mutable reference to the instance weapon store
pub fn get_weapon_store()
-> Option<ProjectedWriteGuard<crate::common::ini_stores::GameplayIniDefs, WeaponStore>> {
    let cell = ini_weapon_cell();
    Some(cell.write_arc())
}

/// Parse a boolean value from string
pub fn parse_bool(value: &str) -> Result<bool, String> {
    // C++ token parsers consume the first value token. This also preserves
    // compatibility with the retail Humvee weapon line whose explanatory text
    // accidentally lacks a leading semicolon.
    let value = value.split_whitespace().next().unwrap_or(value);
    match value.trim().to_lowercase().as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("Invalid boolean value: {}", value)),
    }
}

fn weapon_property_order(key: &str) -> (u32, &str) {
    let index = key
        .rsplit_once('#')
        .and_then(|(_, suffix)| suffix.parse().ok())
        .unwrap_or(0);
    (index, key)
}

/// INI parsing functions for weapons
pub struct IniWeapon;

impl IniWeapon {
    /// Parse a complete weapon template block from INI data
    pub fn parse_weapon_template_block(
        name: AsciiString,
        properties: HashMap<String, String>,
    ) -> WeaponResult<WeaponTemplate> {
        // Validate name
        if name.is_empty() {
            return Err(WeaponError::InvalidName);
        }

        // Create template
        let mut template = WeaponTemplate::new(name);

        // Update template from properties
        template.update_from_properties(&properties)?;

        // Validate template
        if !template.is_valid() {
            return Err(WeaponError::ParseError(
                "Invalid weapon template configuration".to_string(),
            ));
        }

        Ok(template)
    }

    /// Register a weapon template
    pub fn register_template(template: WeaponTemplate) -> WeaponResult<()> {
        initialize_weapon_store();

        let mut store = get_weapon_store()
            .ok_or_else(|| WeaponError::StoreError("Store not initialized".to_string()))?;

        store.register_template(template);
        Ok(())
    }

    pub fn register_definition(
        name: AsciiString,
        properties: HashMap<String, String>,
        load_type: INILoadType,
    ) -> WeaponResult<()> {
        if name.is_empty() {
            return Err(WeaponError::InvalidName);
        }

        initialize_weapon_store();

        let mut store = get_weapon_store()
            .ok_or_else(|| WeaponError::StoreError("Store not initialized".to_string()))?;
        store.register_definition(name, &properties, load_type)
    }

    /// Find a weapon template by name
    pub fn find_template_by_name(name: &AsciiString) -> Option<WeaponTemplate> {
        if let Some(store) = get_weapon_store() {
            store.find_template(name).cloned()
        } else {
            None
        }
    }

    /// Validate weapon name format
    pub fn validate_name(name: &AsciiString) -> bool {
        !name.is_empty() && name.len() < 128 // Reasonable length limit
    }
}

mod fields;

#[cfg(test)]
mod tests;
