//! World-owned money crate registration, pickup, and save continuation.

use game_engine::common::system::kind_of::KindOfMask;
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Logic frames per second (host fixed step).
pub const MONEY_CRATE_LOGIC_FPS: f32 = 30.0;

/// Retail SupplyDropZoneCrate MoneyProvided.
pub const SUPPLY_DROP_CRATE_MONEY_PROVIDED: u32 = 250;

/// Retail UpgradedBoost for Upgrade_AmericaSupplyLines.
pub const SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST: u32 = 25;

/// Retail SupplyDropZoneCrate BuildingPickup residual.
pub const SUPPLY_DROP_CRATE_BUILDING_PICKUP: bool = true;

/// Residual unit pickup radius (crate GeometryMajorRadius 12 + unit reach).
pub const MONEY_CRATE_UNIT_PICKUP_RADIUS: f32 = 20.0;

/// Residual BuildingPickup radius (zone / structure collect residual).
/// Large enough to cover supply-drop line formation (±50 at spacing 20).
pub const MONEY_CRATE_BUILDING_PICKUP_RADIUS: f32 = 80.0;

/// Audio residual when money crate is collected.
pub const MONEY_CRATE_PICKUP_AUDIO: &str = "CrateMoney";

/// Retail SupplyDropZoneCrate ExecuteAnimation residual.
pub const MONEY_PICKUP_ANIM_TEMPLATE: &str = "MoneyPickUp";

/// Retail ExecuteAnimationTime (seconds).
pub const MONEY_PICKUP_ANIM_DISPLAY_TIME_SECONDS: f32 = 4.0;

/// Retail ExecuteAnimationZRise (world units per second).
pub const MONEY_PICKUP_ANIM_Z_RISE_PER_SECOND: f32 = 15.0;

/// Retail ExecuteAnimationFades residual.
pub const MONEY_PICKUP_ANIM_FADES: bool = true;

/// ForbiddenKindOf residual label honesty (SupplyDropZoneCrate = PROJECTILE).
pub const MONEY_CRATE_FORBIDDEN_KIND_OF: &str = "PROJECTILE";

/// Residual floating cash text Z lift for inject/MoneyPickUp tests (sabotage +20).
pub const MONEY_FLOATING_TEXT_Z_OFFSET: f32 = 20.0;

/// Residual floating cash text color for inject tests (GameMakeColor(0,255,0,255)).
pub const MONEY_FLOATING_TEXT_COLOR_RGBA: (u8, u8, u8, u8) = (0, 255, 0, 255);

/// Residual GameText key honesty for cash gain caption.
pub const MONEY_FLOATING_TEXT_ADD_CASH_KEY: &str = "GUI:AddCash";

/// C++ SalvageCrateCollide::doMoney crate pos.z += 10.
pub const SALVAGE_MONEY_FLOATING_TEXT_Z_OFFSET: f32 = 10.0;

/// C++ GameMakeColor(0,0,0,230) OR'd onto player->getPlayerColor().
pub const SALVAGE_MONEY_FLOATING_TEXT_ALPHA: u8 = 230;

/// Retail 1000DollarCrate MoneyProvided residual.
pub const DOLLAR_CRATE_1000_MONEY: u32 = 1000;
/// Retail 2500DollarCrate MoneyProvided residual.
pub const DOLLAR_CRATE_2500_MONEY: u32 = 2500;
/// Retail SupplyDropZoneCrate object name residual.
pub const SUPPLY_DROP_ZONE_CRATE_OBJECT: &str = "SupplyDropZoneCrate";
/// Retail 1000DollarCrate object name residual.
pub const DOLLAR_CRATE_1000_OBJECT: &str = "1000DollarCrate";
/// Retail 2500DollarCrate object name residual.
pub const DOLLAR_CRATE_2500_OBJECT: &str = "2500DollarCrate";

/// Retail crate GeometryMajorRadius residual.
pub const MONEY_CRATE_GEOMETRY_MAJOR_RADIUS: f32 = 12.0;
/// Retail crate GeometryMinorRadius residual.
pub const MONEY_CRATE_GEOMETRY_MINOR_RADIUS: f32 = 12.0;
/// Retail crate GeometryHeight residual.
pub const MONEY_CRATE_GEOMETRY_HEIGHT: f32 = 12.0;
/// Retail PhysicsBehavior Mass residual.
pub const MONEY_CRATE_PHYSICS_MASS: f32 = 75.0;

/// Retail KindOf residual tokens.
pub const MONEY_CRATE_KIND_OF: &str = "PARACHUTABLE CRATE";

/// Retail OCL_AmericaSupplyDropZoneCrateDrop name residual.
pub const MONEY_CRATE_OCL_SUPPLY_DROP: &str = "OCL_AmericaSupplyDropZoneCrateDrop";
/// Retail SUPERWEAPON_CrateDrop OCL residual name.
pub const SUPERWEAPON_CRATE_DROP_OCL: &str = "SUPERWEAPON_CrateDrop";
/// Retail SuperweaponCrateDrop Payload residual (`200DollarCrate 10`).
pub const SUPERWEAPON_CRATE_DROP_COUNT: u32 = 10;
/// Retail 200DollarCrate MoneyProvided residual.
pub const SUPERWEAPON_CRATE_DROP_MONEY: u32 = 200;
/// Retail SUPERWEAPON_CrateDrop DropDelay residual (msec).
pub const SUPERWEAPON_CRATE_DROP_DELAY_MS: u32 = 300;
/// DropDelay 300ms → 9 frames @ 30 FPS.
pub const SUPERWEAPON_CRATE_DROP_DELAY_FRAMES: u32 = 9;
/// Residual approach delay before first crate (cargo inbound residual).
pub const SUPERWEAPON_CRATE_DROP_APPROACH_FRAMES: u32 = 90;
/// Retail DeliveryDistance residual.
pub const SUPERWEAPON_CRATE_DROP_DELIVERY_DISTANCE: f32 = 250.0;
/// Retail RequiredScience residual.
pub const SUPERWEAPON_CRATE_DROP_REQUIRED_SCIENCE: &str = "SCIENCE_CrateDrop";
/// Retail Enum residual.
pub const SUPERWEAPON_CRATE_DROP_SPECIAL_ENUM: &str = "SPECIAL_CRATE_DROP";
/// Retail SuperweaponCrateDrop name residual.
pub const SUPERWEAPON_CRATE_DROP_SPECIAL_POWER: &str = "SuperweaponCrateDrop";
/// Residual horizontal spacing between crate spawn points.
pub const SUPERWEAPON_CRATE_DROP_SPACING: f32 = 18.0;
/// Activate audio residual.
pub const SUPERWEAPON_CRATE_DROP_ACTIVATE_AUDIO: &str = "SupplyDropZoneDrop";
/// Retail OCL Payload count residual.
pub const MONEY_CRATE_OCL_PAYLOAD_COUNT: u32 = 6;
/// Retail DeliverPayload DropDelay residual (msec).
pub const MONEY_CRATE_OCL_DROP_DELAY_MS: u32 = 350;
/// DropDelay 350ms → 11 frames @ 30 FPS.
pub const MONEY_CRATE_OCL_DROP_DELAY_FRAMES: u32 = 11;
/// Retail DeliverPayload DeliveryDistance residual.
pub const MONEY_CRATE_OCL_DELIVERY_DISTANCE: f32 = 410.0;
/// Retail DeliverPayload Transport residual.
pub const MONEY_CRATE_OCL_TRANSPORT: &str = "AmericaJetCargoPlane";
/// Retail DeliverPayload PutInContainer residual.
pub const MONEY_CRATE_OCL_PUT_IN_CONTAINER: &str = "AmericaCrateParachute";
/// Retail DeliverPayload ParachuteDirectly residual.
pub const MONEY_CRATE_OCL_PARACHUTE_DIRECTLY: bool = true;
/// Retail DeliverPayload MaxAttempts residual.
pub const MONEY_CRATE_OCL_MAX_ATTEMPTS: u32 = 4;

/// Convert residual milliseconds to logic frames @ 30 FPS.
pub fn money_crate_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / MONEY_CRATE_LOGIC_FPS)).round() as u32
}

/// Retail MoneyProvided residual for a known money-crate object name.
pub fn money_provided_for_crate_object(name: &str) -> Option<u32> {
    match name {
        "SupplyDropZoneCrate" | "TestSupplyDropZoneCrate" => Some(SUPPLY_DROP_CRATE_MONEY_PROVIDED),
        "1000DollarCrate" => Some(DOLLAR_CRATE_1000_MONEY),
        "2500DollarCrate" => Some(DOLLAR_CRATE_2500_MONEY),
        _ => None,
    }
}

/// True when residual BuildingPickup is enabled for the named crate object.
pub fn building_pickup_for_crate_object(name: &str) -> bool {
    matches!(name, "SupplyDropZoneCrate" | "TestSupplyDropZoneCrate")
}

/// One residual money crate registered after DeliverPayload spawn / test seed.
#[derive(Debug, Clone, PartialEq)]
pub struct HostMoneyCrateEntry {
    pub object_id: ObjectId,
    pub money_provided: u32,
    /// BuildingPickup residual (SupplyDropZoneCrate = Yes).
    pub building_pickup: bool,
    /// SupplyLines boost residual amount when upgrade present.
    pub supply_lines_boost: u32,
    /// When true, bulk BuildingPickup residual already paid for this crate
    /// (unit pickup must not double-credit).
    pub building_pickup_residual_paid: bool,
    /// C++ SalvageCrateCollide residual (not MoneyCrateCollide).
    pub is_salvage: bool,
    /// C++ VeterancyCrateCollide residual.
    pub is_veterancy: bool,
    /// C++ m_rangeOfEffect residual (0 = picker only).
    pub veterancy_effect_range: f32,
    /// C++ levels to gain (usually 1; pilot path uses owner level).
    pub veterancy_levels: u8,
    /// C++ UnitCrateCollide residual.
    pub is_unit_crate: bool,
    /// Unit template name to spawn (UnitCrateCollide m_unitType).
    pub unit_crate_type: String,
    /// How many units to spawn (m_unitCount).
    pub unit_crate_count: u32,
    /// C++ HealCrateCollide residual (heal all objects owned by picker player).
    pub is_heal_crate: bool,
    /// C++ ShroudCrateCollide residual (revealMapForPlayer).
    pub is_shroud_crate: bool,
    /// C++ CrateCollide `HumanOnly` — PLAYER_HUMAN pickers only.
    pub human_only: bool,
    /// C++ CrateCollide `ForbidOwnerPlayer` — dead guy's team cannot scoop.
    pub forbid_owner_player: bool,
    /// C++ `m_kindof` — picker must have every bit (empty = any).
    pub required_kind_of: u128,
    /// C++ `m_kindofnot` — picker must have none of these bits.
    pub forbidden_kind_of: u128,
}

fn default_forbidden_kind_of() -> u128 {
    KindOfMask::PROJECTILE.bits()
}

/// Result of a residual crate pickup.
#[derive(Debug, Clone, PartialEq)]
pub struct HostMoneyCratePickup {
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
    pub team: Team,
    pub amount: u32,
    pub supply_lines_boost: u32,
    pub via_building_pickup: bool,
}

/// Host residual ExecuteAnimation MoneyPickUp presentation descriptor.
///
/// C++ CrateCollide::onCollide → InGameUI::addWorldAnimation(MoneyPickUp, …).
/// Fail-closed: not full Anim2D GPU / WORLD_ANIM_FADE_ON_EXPIRE draw path.
#[derive(Debug, Clone, PartialEq)]
pub struct HostMoneyPickUpAnim {
    pub template: String,
    pub position: Vec3,
    pub display_time_seconds: f32,
    pub z_rise_per_second: f32,
    pub fades: bool,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

/// Host residual floating cash text presentation (InGameUI::addFloatingText family).
#[derive(Debug, Clone, PartialEq)]
pub struct HostMoneyFloatingText {
    pub text: String,
    pub text_key: String,
    pub position: Vec3,
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

/// Authored restrictions admitted from the crate's collide module.
#[derive(Debug, Clone, Copy, Default)]
pub struct CrateCollisionGates {
    pub human_only: bool,
    pub forbid_owner_player: bool,
    pub required_kind_of: Option<u128>,
    pub forbidden_kind_of: Option<u128>,
}

/// Host registry of residual money crates + honesty counters.
#[derive(Debug, Clone, Default)]
pub struct HostMoneyCrateRegistry {
    crates: HashMap<ObjectId, HostMoneyCrateEntry>,
    /// Successful residual pickups (unit or building).
    pub pickups: u32,
    /// Cash credited via residual MoneyCrateCollide path.
    pub cash_total: u32,
    /// Unit (non-structure) pickups.
    pub unit_pickups: u32,
    /// BuildingPickup residual pickups.
    pub building_pickups: u32,
    /// SupplyLines boost cash portion observed.
    pub supply_lines_boost_cash_total: u32,
    /// Bounded diagnostic history. Runtime UI animation state belongs to SessionView.
    pub money_pickup_animation_history: Vec<HostMoneyPickUpAnim>,
    /// MoneyPickUp residual spawn count (honesty).
    pub money_pickup_animation_history_total: u32,
    /// Floating cash text residual descriptors spawned this session.
    pub money_floating_texts: Vec<HostMoneyFloatingText>,
    /// Floating cash text residual spawn count (honesty).
    pub money_floating_texts_total: u32,
    /// Unit pickups rejected because crate was above terrain (honesty).
    pub above_terrain_unit_rejects: u32,
    /// Pickups rejected by ForbiddenKindOf residual (honesty).
    pub forbidden_kindof_rejects: u32,
}

impl HostMoneyCrateRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn crate_count(&self) -> usize {
        self.crates.len()
    }

    pub fn get(&self, id: ObjectId) -> Option<&HostMoneyCrateEntry> {
        self.crates.get(&id)
    }

    pub fn contains(&self, id: ObjectId) -> bool {
        self.crates.contains_key(&id)
    }

    /// Register a residual money crate (SupplyDropZoneCrate defaults).
    pub fn register_supply_drop_crate(&mut self, object_id: ObjectId) {
        self.register(
            object_id,
            SUPPLY_DROP_CRATE_MONEY_PROVIDED,
            true,
            SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST,
        );
    }

    /// C++ UnitCrateCollide residual registration.
    /// C++ ShroudCrateCollide residual registration.
    pub fn register_shroud_crate(&mut self, object_id: ObjectId) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided: 0,
                building_pickup: false,
                supply_lines_boost: 0,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: false,
                veterancy_effect_range: 0.0,
                veterancy_levels: 1,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: false,
                is_shroud_crate: true,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    pub fn register_unit_crate(&mut self, object_id: ObjectId, unit_type: &str, unit_count: u32) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided: 0,
                building_pickup: false,
                supply_lines_boost: 0,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: false,
                veterancy_effect_range: 0.0,
                veterancy_levels: 1,
                is_unit_crate: true,
                unit_crate_type: unit_type.to_string(),
                unit_crate_count: unit_count.max(1),
                is_heal_crate: false,
                is_shroud_crate: false,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    /// C++ HealCrateCollide residual registration.
    pub fn register_heal_crate(&mut self, object_id: ObjectId) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided: 0,
                building_pickup: false,
                supply_lines_boost: 0,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: false,
                veterancy_effect_range: 0.0,
                veterancy_levels: 1,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: true,
                is_shroud_crate: false,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    /// C++ VeterancyCrateCollide residual (Small/Medium LevelUp crates).
    /// `levels == 0` is valid (AddsOwnerVeterancy Regular) and must stay 0.
    pub fn register_level_up_crate(&mut self, object_id: ObjectId, effect_range: f32, levels: u8) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided: 0,
                building_pickup: false,
                supply_lines_boost: 0,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: true,
                veterancy_effect_range: effect_range.max(0.0),
                veterancy_levels: levels,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: false,
                is_shroud_crate: false,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    /// C++ SalvageCrate residual registration.
    pub fn register_salvage_crate(&mut self, object_id: ObjectId, money_provided: u32) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided,
                building_pickup: false,
                supply_lines_boost: 0,
                building_pickup_residual_paid: false,
                is_salvage: true,
                is_veterancy: false,
                veterancy_effect_range: 0.0,
                veterancy_levels: 1,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: false,
                is_shroud_crate: false,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    pub fn register(
        &mut self,
        object_id: ObjectId,
        money_provided: u32,
        building_pickup: bool,
        supply_lines_boost: u32,
    ) {
        self.crates.insert(
            object_id,
            HostMoneyCrateEntry {
                object_id,
                money_provided,
                building_pickup,
                supply_lines_boost,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: false,
                veterancy_effect_range: 0.0,
                veterancy_levels: 1,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: false,
                is_shroud_crate: false,
                human_only: false,
                forbid_owner_player: false,
                required_kind_of: 0,
                forbidden_kind_of: default_forbidden_kind_of(),
            },
        );
    }

    /// Stamp CrateCollide HumanOnly / ForbidOwnerPlayer / KindOf from INI.
    pub fn apply_crate_collide_gates(&mut self, object_id: ObjectId, gates: CrateCollisionGates) {
        if let Some(entry) = self.crates.get_mut(&object_id) {
            entry.human_only |= gates.human_only;
            entry.forbid_owner_player |= gates.forbid_owner_player;
            if let Some(required) = gates.required_kind_of {
                entry.required_kind_of = required;
            }
            if let Some(forbidden) = gates.forbidden_kind_of {
                entry.forbidden_kind_of = forbidden;
            }
        }
    }

    /// Stamp RequiredKindOf / ForbiddenKindOf on a registered crate (tests + INI override).
    pub fn set_kindof_gates(&mut self, object_id: ObjectId, required: u128, forbidden: u128) {
        if let Some(entry) = self.crates.get_mut(&object_id) {
            entry.required_kind_of = required;
            entry.forbidden_kind_of = forbidden;
        }
    }

    pub fn forget(&mut self, object_id: ObjectId) {
        self.crates.remove(&object_id);
    }

    pub fn ids(&self) -> Vec<ObjectId> {
        self.crates.keys().copied().collect()
    }

    /// Money amount for a pickup (base + optional SupplyLines boost).
    pub fn cash_for_pickup(entry: &HostMoneyCrateEntry, has_supply_lines: bool) -> (u32, u32) {
        if entry.money_provided == 0 || entry.building_pickup_residual_paid {
            return (0, 0);
        }
        let boost = if has_supply_lines {
            entry.supply_lines_boost
        } else {
            0
        };
        (entry.money_provided.saturating_add(boost), boost)
    }

    /// Horizontal XZ distance residual (crate collide proximity).
    pub fn horizontal_distance(a: Vec3, b: Vec3) -> f32 {
        let dx = a.x - b.x;
        let dz = a.z - b.z;
        (dx * dx + dz * dz).sqrt()
    }

    /// Whether residual unit collider may pick up (CrateCollide isValidToExecute subset).
    ///
    /// C++ requires `getAIUpdateInterface()` unless BuildingPickup. ForbiddenKindOf
    /// is applied via [`Self::picker_matches_kindof`]. C++ also rejects
    /// `isKindOf(KINDOF_PARACHUTE)`. Above-terrain crates are not unit-pickable.
    pub fn is_legal_unit_picker(
        is_alive: bool,
        is_neutral: bool,
        is_structure: bool,
        is_projectile: bool,
        is_parachute_picker: bool,
        crate_above_terrain: bool,
        has_ai: bool,
    ) -> bool {
        is_alive
            && !is_neutral
            && !is_structure
            && has_ai
            && !is_projectile
            && !is_parachute_picker
            && !crate_above_terrain
    }

    /// C++ `getAIUpdateInterface() != NULL`. Mines, demo traps, projectiles,
    /// crates, and structures have no AIUpdate (buildings use BuildingPickup).
    pub fn picker_has_ai_update(
        is_structure: bool,
        is_mine: bool,
        is_projectile: bool,
        is_crate: bool,
    ) -> bool {
        !is_structure && !is_mine && !is_projectile && !is_crate
    }

    /// Whether residual structure collider may pick up (BuildingPickup).
    ///
    /// BuildingPickup may claim crates while airborne (C++ validBuildingAttempt).
    pub fn is_legal_building_picker(
        is_alive: bool,
        is_neutral: bool,
        is_structure: bool,
        is_constructed: bool,
        building_pickup: bool,
    ) -> bool {
        building_pickup && is_alive && !is_neutral && is_structure && is_constructed
    }

    /// C++ `Object::isKindOfMulti(m_kindof, m_kindofnot)`.
    pub fn picker_matches_kindof(picker_mask: u128, required: u128, forbidden: u128) -> bool {
        KindOfMask::from_bits_truncate(picker_mask).test_multi(
            KindOfMask::from_bits_truncate(required),
            KindOfMask::from_bits_truncate(forbidden),
        )
    }

    /// ForbiddenKindOf residual gate (PROJECTILE / parachute picker).
    pub fn is_forbidden_kindof_picker(is_projectile: bool, is_parachute_picker: bool) -> bool {
        is_projectile || is_parachute_picker
    }

    /// Build residual MoneyPickUp ExecuteAnimation presentation descriptor.
    pub fn money_pickup_anim(
        crate_id: ObjectId,
        picker_id: ObjectId,
        position: Vec3,
        spawn_frame: u32,
    ) -> HostMoneyPickUpAnim {
        HostMoneyPickUpAnim {
            template: MONEY_PICKUP_ANIM_TEMPLATE.to_string(),
            position,
            display_time_seconds: MONEY_PICKUP_ANIM_DISPLAY_TIME_SECONDS,
            z_rise_per_second: MONEY_PICKUP_ANIM_Z_RISE_PER_SECOND,
            fades: MONEY_PICKUP_ANIM_FADES,
            spawn_frame,
            crate_id,
            picker_id,
        }
    }

    /// Build residual floating cash text presentation for a successful pickup.
    pub fn money_floating_text(
        crate_id: ObjectId,
        picker_id: ObjectId,
        position: Vec3,
        amount: u32,
        spawn_frame: u32,
    ) -> HostMoneyFloatingText {
        HostMoneyFloatingText {
            text: format!("+${amount}"),
            text_key: MONEY_FLOATING_TEXT_ADD_CASH_KEY.to_string(),
            position: Vec3::new(
                position.x,
                position.y + MONEY_FLOATING_TEXT_Z_OFFSET,
                position.z,
            ),
            color_rgba: MONEY_FLOATING_TEXT_COLOR_RGBA,
            amount,
            spawn_frame,
            crate_id,
            picker_id,
        }
    }

    /// C++ SalvageCrateCollide::doMoney: GUI:AddCash at crate pos +10z,
    /// player color | GameMakeColor(0,0,0,230).
    pub fn salvage_money_floating_text(
        crate_id: ObjectId,
        picker_id: ObjectId,
        position: Vec3,
        amount: u32,
        spawn_frame: u32,
        player_color_rgb: (u8, u8, u8),
    ) -> HostMoneyFloatingText {
        HostMoneyFloatingText {
            text: format!("+${amount}"),
            text_key: MONEY_FLOATING_TEXT_ADD_CASH_KEY.to_string(),
            position: Vec3::new(
                position.x,
                position.y + SALVAGE_MONEY_FLOATING_TEXT_Z_OFFSET,
                position.z,
            ),
            color_rgba: (
                player_color_rgb.0,
                player_color_rgb.1,
                player_color_rgb.2,
                SALVAGE_MONEY_FLOATING_TEXT_ALPHA,
            ),
            amount,
            spawn_frame,
            crate_id,
            picker_id,
        }
    }

    /// Apply a successful residual pickup: remove crate entry and update honesty.
    pub fn record_pickup(
        &mut self,
        crate_id: ObjectId,
        amount: u32,
        supply_lines_boost: u32,
        via_building_pickup: bool,
    ) -> bool {
        if amount == 0 {
            return false;
        }
        if self.crates.remove(&crate_id).is_none() {
            return false;
        }
        self.record_money_pickup(amount, supply_lines_boost, via_building_pickup);
        true
    }

    pub(crate) fn record_authored_money_pickup(
        &mut self,
        crate_id: ObjectId,
        amount: u32,
        supply_lines_boost: u32,
        via_building_pickup: bool,
    ) {
        self.crates.remove(&crate_id);
        self.record_money_pickup(amount, supply_lines_boost, via_building_pickup);
    }

    fn record_money_pickup(
        &mut self,
        amount: u32,
        supply_lines_boost: u32,
        via_building_pickup: bool,
    ) {
        self.pickups = self.pickups.saturating_add(1);
        self.cash_total = self.cash_total.saturating_add(amount);
        self.supply_lines_boost_cash_total = self
            .supply_lines_boost_cash_total
            .saturating_add(supply_lines_boost.min(amount));
        if via_building_pickup {
            self.building_pickups = self.building_pickups.saturating_add(1);
        } else {
            self.unit_pickups = self.unit_pickups.saturating_add(1);
        }
    }

    /// Record residual MoneyPickUp Anim2D presentation after a successful pickup.
    pub fn record_money_pickup_anim(&mut self, anim: HostMoneyPickUpAnim) {
        self.money_pickup_animation_history_total =
            self.money_pickup_animation_history_total.saturating_add(1);
        self.money_pickup_animation_history.push(anim);
        // Keep a small residual window for presentation consumers / tests.
        if self.money_pickup_animation_history.len() > 32 {
            let drain = self.money_pickup_animation_history.len() - 32;
            self.money_pickup_animation_history.drain(0..drain);
        }
    }

    pub fn record_money_floating_text(&mut self, text: HostMoneyFloatingText) {
        self.money_floating_texts_total = self.money_floating_texts_total.saturating_add(1);
        self.money_floating_texts.push(text);
        if self.money_floating_texts.len() > 32 {
            let drain = self.money_floating_texts.len() - 32;
            self.money_floating_texts.drain(0..drain);
        }
    }

    pub fn record_above_terrain_unit_reject(&mut self) {
        self.above_terrain_unit_rejects = self.above_terrain_unit_rejects.saturating_add(1);
    }

    pub fn record_forbidden_kindof_reject(&mut self) {
        self.forbidden_kindof_rejects = self.forbidden_kindof_rejects.saturating_add(1);
    }

    /// Mark crates as BuildingPickup residual bulk-paid (unit path disabled).
    pub fn mark_building_pickup_residual_paid(&mut self, crate_ids: &[ObjectId]) {
        for id in crate_ids {
            if let Some(entry) = self.crates.get_mut(id) {
                entry.building_pickup_residual_paid = true;
            }
        }
    }

    // --- Honesty ---
}

impl HostMoneyCrateRegistry {
    pub fn snapshot(&self) -> MoneyCrateRegistrySnapshot {
        let mut crates: Vec<_> = self.crates.values().map(capture_entry).collect();
        crates.sort_unstable_by_key(|entry| entry.object_id);
        MoneyCrateRegistrySnapshot {
            crates,
            pickups: self.pickups,
            cash_total: self.cash_total,
            unit_pickups: self.unit_pickups,
            building_pickups: self.building_pickups,
            supply_lines_boost_cash_total: self.supply_lines_boost_cash_total,
            money_pickup_animation_history: self
                .money_pickup_animation_history
                .iter()
                .map(capture_anim)
                .collect(),
            money_pickup_animation_history_total: self.money_pickup_animation_history_total,
            money_floating_texts: self.money_floating_texts.iter().map(capture_text).collect(),
            money_floating_texts_total: self.money_floating_texts_total,
            above_terrain_unit_rejects: self.above_terrain_unit_rejects,
            forbidden_kindof_rejects: self.forbidden_kindof_rejects,
        }
    }

    pub fn from_snapshot(snapshot: &MoneyCrateRegistrySnapshot) -> Self {
        Self {
            crates: snapshot
                .crates
                .iter()
                .map(|entry| (entry.object_id, restore_entry(entry)))
                .collect(),
            pickups: snapshot.pickups,
            cash_total: snapshot.cash_total,
            unit_pickups: snapshot.unit_pickups,
            building_pickups: snapshot.building_pickups,
            supply_lines_boost_cash_total: snapshot.supply_lines_boost_cash_total,
            money_pickup_animation_history: snapshot
                .money_pickup_animation_history
                .iter()
                .map(restore_anim)
                .collect(),
            money_pickup_animation_history_total: snapshot.money_pickup_animation_history_total,
            money_floating_texts: snapshot
                .money_floating_texts
                .iter()
                .map(restore_text)
                .collect(),
            money_floating_texts_total: snapshot.money_floating_texts_total,
            above_terrain_unit_rejects: snapshot.above_terrain_unit_rejects,
            forbidden_kindof_rejects: snapshot.forbidden_kindof_rejects,
        }
    }
}

/// Schema-87 typed money/salvage crate registry state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MoneyCrateRegistrySnapshot {
    pub crates: Vec<MoneyCrateEntrySnapshot>,
    pub pickups: u32,
    pub cash_total: u32,
    pub unit_pickups: u32,
    pub building_pickups: u32,
    pub supply_lines_boost_cash_total: u32,
    pub money_pickup_animation_history: Vec<MoneyPickUpAnimSnapshot>,
    pub money_pickup_animation_history_total: u32,
    pub money_floating_texts: Vec<MoneyFloatingTextSnapshot>,
    pub money_floating_texts_total: u32,
    pub above_terrain_unit_rejects: u32,
    pub forbidden_kindof_rejects: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyCrateEntrySnapshot {
    pub object_id: ObjectId,
    pub money_provided: u32,
    pub building_pickup: bool,
    pub supply_lines_boost: u32,
    pub building_pickup_residual_paid: bool,
    pub is_salvage: bool,
    pub is_veterancy: bool,
    pub veterancy_effect_range_bits: u32,
    pub veterancy_levels: u8,
    pub is_unit_crate: bool,
    pub unit_crate_type: String,
    pub unit_crate_count: u32,
    pub is_heal_crate: bool,
    pub is_shroud_crate: bool,
    pub human_only: bool,
    pub forbid_owner_player: bool,
    pub required_kind_of: u128,
    pub forbidden_kind_of: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyPickUpAnimSnapshot {
    pub template: String,
    pub position_bits: [u32; 3],
    pub display_time_seconds_bits: u32,
    pub z_rise_per_second_bits: u32,
    pub fades: bool,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyFloatingTextSnapshot {
    pub text: String,
    pub text_key: String,
    pub position_bits: [u32; 3],
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

fn capture_entry(entry: &HostMoneyCrateEntry) -> MoneyCrateEntrySnapshot {
    MoneyCrateEntrySnapshot {
        object_id: entry.object_id,
        money_provided: entry.money_provided,
        building_pickup: entry.building_pickup,
        supply_lines_boost: entry.supply_lines_boost,
        building_pickup_residual_paid: entry.building_pickup_residual_paid,
        is_salvage: entry.is_salvage,
        is_veterancy: entry.is_veterancy,
        veterancy_effect_range_bits: entry.veterancy_effect_range.to_bits(),
        veterancy_levels: entry.veterancy_levels,
        is_unit_crate: entry.is_unit_crate,
        unit_crate_type: entry.unit_crate_type.clone(),
        unit_crate_count: entry.unit_crate_count,
        is_heal_crate: entry.is_heal_crate,
        is_shroud_crate: entry.is_shroud_crate,
        human_only: entry.human_only,
        forbid_owner_player: entry.forbid_owner_player,
        required_kind_of: entry.required_kind_of,
        forbidden_kind_of: entry.forbidden_kind_of,
    }
}

fn restore_entry(entry: &MoneyCrateEntrySnapshot) -> HostMoneyCrateEntry {
    HostMoneyCrateEntry {
        object_id: entry.object_id,
        money_provided: entry.money_provided,
        building_pickup: entry.building_pickup,
        supply_lines_boost: entry.supply_lines_boost,
        building_pickup_residual_paid: entry.building_pickup_residual_paid,
        is_salvage: entry.is_salvage,
        is_veterancy: entry.is_veterancy,
        veterancy_effect_range: f32::from_bits(entry.veterancy_effect_range_bits),
        veterancy_levels: entry.veterancy_levels,
        is_unit_crate: entry.is_unit_crate,
        unit_crate_type: entry.unit_crate_type.clone(),
        unit_crate_count: entry.unit_crate_count,
        is_heal_crate: entry.is_heal_crate,
        is_shroud_crate: entry.is_shroud_crate,
        human_only: entry.human_only,
        forbid_owner_player: entry.forbid_owner_player,
        required_kind_of: entry.required_kind_of,
        forbidden_kind_of: entry.forbidden_kind_of,
    }
}

fn capture_anim(anim: &HostMoneyPickUpAnim) -> MoneyPickUpAnimSnapshot {
    MoneyPickUpAnimSnapshot {
        template: anim.template.clone(),
        position_bits: anim.position.to_array().map(f32::to_bits),
        display_time_seconds_bits: anim.display_time_seconds.to_bits(),
        z_rise_per_second_bits: anim.z_rise_per_second.to_bits(),
        fades: anim.fades,
        spawn_frame: anim.spawn_frame,
        crate_id: anim.crate_id,
        picker_id: anim.picker_id,
    }
}

fn restore_anim(anim: &MoneyPickUpAnimSnapshot) -> HostMoneyPickUpAnim {
    HostMoneyPickUpAnim {
        template: anim.template.clone(),
        position: Vec3::from_array(anim.position_bits.map(f32::from_bits)),
        display_time_seconds: f32::from_bits(anim.display_time_seconds_bits),
        z_rise_per_second: f32::from_bits(anim.z_rise_per_second_bits),
        fades: anim.fades,
        spawn_frame: anim.spawn_frame,
        crate_id: anim.crate_id,
        picker_id: anim.picker_id,
    }
}

fn capture_text(text: &HostMoneyFloatingText) -> MoneyFloatingTextSnapshot {
    MoneyFloatingTextSnapshot {
        text: text.text.clone(),
        text_key: text.text_key.clone(),
        position_bits: text.position.to_array().map(f32::to_bits),
        color_rgba: text.color_rgba,
        amount: text.amount,
        spawn_frame: text.spawn_frame,
        crate_id: text.crate_id,
        picker_id: text.picker_id,
    }
}

fn restore_text(text: &MoneyFloatingTextSnapshot) -> HostMoneyFloatingText {
    HostMoneyFloatingText {
        text: text.text.clone(),
        text_key: text.text_key.clone(),
        position: Vec3::from_array(text.position_bits.map(f32::from_bits)),
        color_rgba: text.color_rgba,
        amount: text.amount,
        spawn_frame: text.spawn_frame,
        crate_id: text.crate_id,
        picker_id: text.picker_id,
    }
}
