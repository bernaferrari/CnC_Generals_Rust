use super::*;

/// ControlBar production cameo CanMake residual frozen for presentation/UI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PresentationCanMakeCameo {
    pub template_name: String,
    /// C++ CanMakeType ordinal (CANMAKE_*).
    pub can_make: u32,
    /// Local player's current quote, including production modifiers and handicap.
    #[serde(default)]
    pub build_cost: Option<u32>,
    /// True when CANMAKE_OK residual.
    pub available: bool,
    /// Optional HelpBox status message (None when OK / silent statuses).
    pub help_status: Option<String>,
    /// C++ ThingTemplate::getBuildable() NO / ONLY_BY_AI hide.
    #[serde(default)]
    pub buildable_hidden: bool,
}

/// Snapshot-owned factory production queue entry (host BuildingData residual).
/// Fail-closed: not full ControlBar queue UI / cancel-button WND parity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationProductionItem {
    /// Producer-local identity for stale click rejection, never serialized.
    #[serde(skip)]
    pub(crate) runtime_entry_identity: u64,
    pub template_name: String,
    /// Absolute research/build progress seconds.
    pub progress: f32,
    pub total_time: f32,
    pub cost_supplies: u32,
    /// C++ PRODUCTION_UPGRADE residual on producer queue.
    pub is_upgrade: bool,
    /// Normalized 0..1 residual for ControlBar / build-queue strip.
    pub progress_ratio: f32,
}

/// Snapshot-owned veterancy rank (host Experience residual).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresentationVeterancy {
    Rookie,
    Veteran,
    Elite,
    Heroic,
}

impl PresentationVeterancy {
    pub fn from_host(level: crate::game_logic::VeterancyLevel) -> Self {
        use crate::game_logic::VeterancyLevel as V;
        match level {
            V::Rookie => Self::Rookie,
            V::Veteran => Self::Veteran,
            V::Elite => Self::Elite,
            V::Heroic => Self::Heroic,
        }
    }

    /// GameWorld entity veterancy_ordinal.
    #[inline]
    pub fn from_ordinal(ord: u8) -> Self {
        match ord {
            1 => Self::Veteran,
            2 => Self::Elite,
            3 => Self::Heroic,
            _ => Self::Rookie,
        }
    }

    /// C++ ControlBar portrait chevron image (SSChevron*).
    pub fn chevron_overlay(self) -> Option<&'static str> {
        match self {
            Self::Rookie => None,
            Self::Veteran => Some("SSChevron1L"),
            Self::Elite => Some("SSChevron2L"),
            Self::Heroic => Some("SSChevron3L"),
        }
    }
}

/// Snapshot-owned object kind (host ObjectType).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresentationObjectType {
    Infantry,
    Vehicle,
    Aircraft,
    Building,
    Supply,
    Projectile,
    Neutral,
}

impl PresentationObjectType {
    pub fn from_host(t: crate::game_logic::ObjectType) -> Self {
        use crate::game_logic::ObjectType as T;
        match t {
            T::Infantry => Self::Infantry,
            T::Vehicle => Self::Vehicle,
            T::Aircraft => Self::Aircraft,
            T::Building => Self::Building,
            T::Supply => Self::Supply,
            T::Projectile => Self::Projectile,
            T::Neutral => Self::Neutral,
        }
    }
}

/// Snapshot-owned structure kind (host BuildingType).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresentationBuildingType {
    CommandCenter,
    Barracks,
    WarFactory,
    Airfield,
    RepairPad,
    HealPad,
    SupplyCenter,
    PowerPlant,
    DefenseTurret,
    SupplyDropZone,
    Palace,
    Propaganda,
    Bunker,
}

impl PresentationBuildingType {
    pub fn from_host(t: crate::game_logic::BuildingType) -> Self {
        use crate::game_logic::BuildingType as B;
        match t {
            B::CommandCenter => Self::CommandCenter,
            B::Barracks => Self::Barracks,
            B::WarFactory => Self::WarFactory,
            B::Airfield => Self::Airfield,
            B::RepairPad => Self::RepairPad,
            B::HealPad => Self::HealPad,
            B::SupplyCenter => Self::SupplyCenter,
            B::PowerPlant => Self::PowerPlant,
            B::DefenseTurret => Self::DefenseTurret,
            B::SupplyDropZone => Self::SupplyDropZone,
            B::Palace => Self::Palace,
            B::Propaganda => Self::Propaganda,
            B::Bunker => Self::Bunker,
        }
    }

    /// GameWorld entity building_type_ordinal (255 = none).
    #[inline]
    pub fn from_ordinal(ord: u8) -> Option<Self> {
        match ord {
            0 => Some(Self::CommandCenter),
            1 => Some(Self::Barracks),
            2 => Some(Self::WarFactory),
            3 => Some(Self::Airfield),
            4 => Some(Self::RepairPad),
            5 => Some(Self::HealPad),
            6 => Some(Self::SupplyCenter),
            7 => Some(Self::PowerPlant),
            8 => Some(Self::DefenseTurret),
            9 => Some(Self::SupplyDropZone),
            10 => Some(Self::Palace),
            11 => Some(Self::Propaganda),
            12 => Some(Self::Bunker),
            _ => None,
        }
    }

    /// Factory / barracks / airfield residual for unit production UI.
    pub fn is_unit_producer(self) -> bool {
        matches!(self, Self::Barracks | Self::WarFactory | Self::Airfield)
    }
}

/// One C++ `Drawable::updateDrawableClipStatus` payload for a concrete
/// PRIMARY/SECONDARY/TERTIARY WeaponSet slot.
///
/// This is presentation input, not a renderer query: gameplay freezes the
/// exact remaining/max pair before the W3D path turns it into authored child
/// visibility. `None` means the current authority cannot provide a valid
/// finite clip pair and must not guess a projectile model state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresentationProjectileClipStatus {
    /// C++ `Weapon::getRemainingAmmo()` / `shotsRemaining`.
    pub shots_remaining: u32,
    /// C++ `Weapon::getClipSize()` / `maxShots`.
    pub max_shots: u32,
}

pub use generals_presentation::shroud::{
    PresentationDrawableLifetime, PresentationDrawableShroudFacts, PresentationObjectShroudStatus,
};

fn default_friendly_stealth_opacity() -> f32 {
    0.5
}

fn default_friendly_stealth_opacity_max() -> f32 {
    1.0
}

fn default_shadows_enabled() -> bool {
    true
}

fn default_terrain_decal_none() -> u8 {
    8
}

/// One renderable object as seen after a completed logic step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RenderableObject {
    // The gameplay row and the direct Drawable observe the same snapshot at
    // publication. Retained Drawables and accessibility edits can later diverge.
    data: std::sync::Arc<RenderableObjectData>,
    /// Ephemeral client sample; durable envelope bytes remain in DrawableXferPersist.
    #[serde(skip)]
    pub(crate) status_tint: [f32; 3],
}

impl RenderableObject {
    pub(super) fn reuse_unchanged(old: &Self) -> Self {
        Self {
            data: old.data.clone(),
            status_tint: [0.0; 3],
        }
    }

    pub(crate) fn shares_payload_with(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.data, &other.data)
    }
}

impl From<RenderableObjectData> for RenderableObject {
    fn from(data: RenderableObjectData) -> Self {
        Self {
            data: std::sync::Arc::new(data),
            status_tint: [0.0; 3],
        }
    }
}

impl std::ops::Deref for RenderableObject {
    type Target = RenderableObjectData;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl std::ops::DerefMut for RenderableObject {
    fn deref_mut(&mut self) -> &mut Self::Target {
        std::sync::Arc::make_mut(&mut self.data)
    }
}

mod render_components;
mod render_wire;
pub use render_components::*;

/// Immutable presentation data shared by the roster and its retained drawable.
/// The positional save and replay schema lives separately in `render_wire`.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderableObjectData {
    pub id: ObjectId,
    pub template_name: String,
    pub team: Team,
    /// Controlling host player; distinct from faction for same-faction slots.
    pub owner_player_id: Option<u32>,
    pub position: Vec3,
    pub orientation: f32,
    /// Path waypoints (capped) for line pack / debug draw.
    pub path_waypoints: std::sync::Arc<[Vec3]>,
    pub health_current: f32,
    pub health_max: f32,
    pub selected: bool,
    pub destroyed: bool,
    /// Applied upgrade tags (capped, sorted).
    pub applied_upgrades: std::sync::Arc<[String]>,
    /// Host ThingTemplate KindOf set (sorted, capped).
    /// Lets ControlBar / unit_control classify without live template re-read.
    pub kind_of: std::sync::Arc<Vec<crate::game_logic::KindOf>>,
    pub is_structure: bool,
    pub is_unit: bool,
    /// Mobile residual (infantry/vehicle/aircraft) for runtime-host select.
    pub is_mobile: bool,
    /// C++ Drawable::m_hidden. The Object still participates in roster queries.
    pub drawable_hidden: bool,
    pub orders: RenderOrders,
    pub indicators: RenderIndicators,
    pub motion: RenderMotion,
    pub terrain: RenderTerrainContact,
    pub production: RenderProduction,
    pub occupants: RenderOccupants,
    pub power: RenderPowerPlant,
    pub supply: RenderSupply,
    pub capture: RenderCapture,
    pub special_power: RenderSpecialPower,
    pub selection: RenderSelection,
    pub damage: RenderDamage,
    pub construction: RenderConstruction,
    pub experience: RenderExperience,
    pub disables: RenderDisables,
    pub stealth: RenderStealth,
    pub weapon: RenderWeapon,
    pub explosives: RenderExplosives,
    pub vision: RenderVision,
    pub transport: RenderTransport,
    pub bounds: RenderBounds,
    pub commands: RenderCommands,
    pub visual: RenderVisual,
}

/// Frozen direct-object visual source retained independently of the primary
/// GameWorld presentation roster.
///
/// C++ keeps an Object-backed Drawable resident through deferred death and
/// rubble lifetime.  The coupled GameWorld roster may intentionally omit that
/// entity before the host Object is removed, so this owned record keeps the
/// direct drawable input available without redefining gameplay destruction.
/// It deliberately contains no DrawableId, clear-frame timer, or binding
/// generation: those runtime-only associations belong to GameClient.
#[derive(Debug, Clone, PartialEq)]
pub struct PresentationDirectHostDrawable {
    /// Full frozen visual input from the host Object.  In particular,
    /// `drawable_shroud` contains the raw C++ shroud ordinal and
    /// effectively-dead fact for the direct drawable path.
    pub object: RenderableObject,
    /// GeometryInfo::getZDeltaToCenterPosition for the construction label.
    pub(crate) construction_center_height: f32,
    /// Object::getHealthBoxPosition, in native Y-up world coordinates.
    pub(crate) health_box_position: [f32; 3],
    /// Stable C++ visual identity.  A completed disguise selects
    /// `disguise_as_template`; otherwise this is the immutable ThingTemplate
    /// name, never the mutable Object `template_name` bookkeeping field.
    pub visual_template_name: String,
    pub(crate) receiving_client_template:
        Option<std::sync::Arc<crate::game_logic::thing::ReceivingClientTemplate>>,
    pub(crate) authored_client_template_required: bool,
    pub(crate) draw_indicator_color: [u8; 3],
    #[cfg(feature = "game_client")]
    pub(crate) draw_physics: game_client::core::game_client::PresentationDrawPhysics,
    pub(crate) draw_velocity_magnitude_squared: f32,
    pub(crate) receiving_visual_draw_models:
        Option<std::sync::Arc<crate::game_logic::thing::ReceivingDrawModels>>,
    /// C++ DebrisDrawInterface::setModelName instance override. The Drawable
    /// keeps its GenericDebris template/module admission; mesh submission uses
    /// this per-object model after the receiving template's conditions resolve.
    pub(crate) debris_model_override: Option<String>,
    /// Authored instance scale of `visual_template_name`.  C++ destroys and
    /// recreates the Drawable when a disguise visual is committed, so the
    /// replacement template's `ThingTemplate::asset_scale` must replace both
    /// the source mesh scale and its pre-model cull radius.
    pub visual_mesh_scale: f32,
    /// Only a resting actor can seed the adjacent publication's sync cache.
    /// This is an observation at capture time, independent of later host writes.
    #[cfg(feature = "game_client")]
    pub(crate) resting: bool,
    /// Host-object presence at frame construction.  This is intentionally
    /// independent of HP and `RenderableObject::destroyed`: removal from the
    /// host roster, rather than gameplay death, ends direct visual residency.
    pub resident: bool,
}

const fn default_presentation_allow_inside() -> bool {
    true
}

const fn default_one_f32_presentation() -> f32 {
    1.0
}

impl RenderCommands {
    /// ControlBar reads the authored set or its script override.
    /// Older frames may have only the override. Empty sets still participate
    /// in multi-selection intersections.
    pub(crate) fn effective_set_name(&self) -> &str {
        if self.command_set_name.is_empty() {
            &self.command_set_override
        } else {
            &self.command_set_name
        }
    }
}

impl RenderableObject {
    pub fn has_kind(&self, kind: KindOf) -> bool {
        match kind {
            KindOf::ForceAttackable => self.selection.is_force_attackable,
            KindOf::AlwaysSelectable => self.selection.always_selectable,
            KindOf::RejectUnmanned => self.capture.reject_unmanned,
            _ => self.kind_of.contains(&kind),
        }
    }

    /// Whether a click or a command may select this object (C++ SelectionXlat.cpp:113,
    /// Object.cpp:3011). Disabled units stay selectable.
    pub fn is_selectable(&self) -> bool {
        // The C++ status bits win over KINDOF_ALWAYS_SELECTABLE, which in turn wins over death.
        !self.drawable_hidden
            && !self.construction.sold
            && !self.selection.unselectable
            && !self.stealth.masked
            && self.occupants.contained_by.is_none()
            && (self.selection.always_selectable || !self.destroyed && self.selection.selectable)
    }

    /// Whether this object constructs buildings. GLA workers carry `DOZER` too.
    pub fn is_builder(&self) -> bool {
        self.has_kind(KindOf::Dozer)
    }

    /// Selectable together with others. Buildings are not (C++ Object.cpp:3024).
    pub fn is_mass_selectable(&self) -> bool {
        self.is_selectable()
            && !self.is_structure
            && !self.has_kind(KindOf::Structure)
            && self.commands.object_type != PresentationObjectType::Building
    }

    /// Whether the cursor passes over this object because it is dead.
    pub fn is_dead_to_picks(&self) -> bool {
        self.destroyed && !self.selection.always_selectable
    }

    /// Whether a weapon may be ordered onto this object (C++ WeaponSet::getAbleToAttackSpecificObject).
    pub fn is_attackable(&self) -> bool {
        !self.destroyed
            && !self.construction.sold
            && !self.stealth.masked
            && !self.selection.unattackable
            && self.has_kind(KindOf::Attackable)
    }

    /// The HUD keeps disabled structures visible for Sell, Stop and Cancel.
    /// Picking has additional rules for hidden and always-selectable objects.
    pub(super) fn eligible_for_selection_ui(&self) -> bool {
        !self.destroyed && !self.construction.sold && !self.selection.unselectable && !self.stealth.masked
    }

    /// Mesh and projected shadow sample the same frozen retirement clock.
    pub(crate) fn drawable_opacity(&self, frame: u32) -> f32 {
        let opacity = &self.visual.opacity;
        let fade = crate::game_logic::drawable_explicit_fade_opacity(
            opacity.fade_mode,
            opacity.fade_start_frame,
            opacity.fade_frames,
            frame,
        );
        let explicit =
            if opacity.explicit_opacity.is_finite() && opacity.explicit_opacity >= 0.0 {
                opacity.explicit_opacity.clamp(0.0, 1.0)
            } else {
                1.0
            };
        fade * explicit
    }

    pub(crate) fn ground_stride_speed(&self) -> f32 {
        self.motion.stride_speed.unwrap_or_else(|| {
            glam::Vec2::new(self.motion.velocity.x, self.motion.velocity.z).length()
        })
    }

    /// Frozen capacity for a normal player `MSG_ENTER` order.
    ///
    /// This deliberately uses only containment state that reached the
    /// presentation frame.  In particular, it does not turn every vehicle
    /// into a transport from its footprint or template spelling: C++ asks the
    /// target's ContainModule whether it can accept the selected object.
    pub fn normal_enter_capacity(&self) -> Option<usize> {
        if !self.supports_normal_enter() {
            return None;
        }
        if self.transport.contain_module_kind == crate::game_logic::ContainModuleKind::RiderChange {
            // C++ RiderChangeContain ignores normal capacity while replacing
            // the previous rider.  This sentinel is not a free transport
            // slot; input separately checks the frozen authored roster.
            return Some(usize::MAX);
        }
        // InternetHackContain is physically a structure but C++ consumes its
        // authored `Slots` through transport-slot accounting, not the
        // building garrison counter.
        if self.transport.contain_module_kind == crate::game_logic::ContainModuleKind::InternetHack
        {
            return (self.transport.max_transport > 0).then_some(self.transport.max_transport);
        }
        if self.transport.is_tunnel_network
            || self.is_structure
            || self.occupants.max_garrison > 0
            || self.transport.contain_module_kind == crate::game_logic::ContainModuleKind::Garrison
        {
            return (self.occupants.max_garrison > 0).then_some(self.occupants.max_garrison);
        }

        // `usize::MAX` is the host-frame sentinel for a non-Overlord object;
        // a positive non-sentinel value is the BattleBunker redirect capacity.
        if self.transport.overlord_bunker_capacity != usize::MAX
            && self.transport.overlord_bunker_capacity > 0
        {
            return Some(self.transport.overlord_bunker_capacity);
        }

        (self.transport.max_transport > 0).then_some(self.transport.max_transport)
    }

    /// Whether this frozen target has enough actual ContainModule/typed-role
    /// data to offer a normal player Enter command.
    pub fn supports_normal_enter(&self) -> bool {
        if self.transport.contain_module_kind == crate::game_logic::ContainModuleKind::RiderChange {
            return self.transport.contain_admission
                != crate::game_logic::ContainAdmission::Unsupported
                && !self.transport.rider_change_allowed_templates.is_empty();
        }
        if self.transport.is_combat_cycle_transport {
            return false;
        }
        if self.transport.contain_module_present {
            return self.transport.contain_admission
                != crate::game_logic::ContainAdmission::Unsupported;
        }
        self.transport.is_tunnel_network
            || (self.transport.overlord_bunker_capacity != usize::MAX
                && self.transport.overlord_bunker_capacity > 0)
            || self.transport.is_humvee_transport
            || self.transport.is_listening_outpost_transport
            || self.transport.is_troop_crawler_transport
            || self.transport.is_battle_bus_transport
            || self.transport.is_technical_transport
            || self.transport.is_combat_cycle_transport
            || self.transport.is_combat_chinook_transport
            || self.transport.is_helix_transport
    }

    /// Frozen passenger count for a normal player `MSG_ENTER` order.
    pub fn normal_enter_occupant_count(&self) -> usize {
        if self.transport.is_tunnel_network || self.is_structure || self.occupants.max_garrison > 0
        {
            self.occupants
                .garrisoned_units
                .len()
                .max(self.occupants.occupant_count as usize)
        } else {
            (self.occupants.occupant_count as usize).max(self.occupants.garrisoned_units.len())
        }
    }

    /// C++ `TransportContain::isValidContainerFor` demands the exact same
    /// controlling player.  GarrisonContain and TunnelContain deliberately
    /// keep their different relationship/body-count behavior.
    #[inline]
    pub fn normal_enter_requires_exact_controller(&self) -> bool {
        use crate::game_logic::ContainModuleKind;

        if self.transport.is_tunnel_network {
            return false;
        }
        if self.transport.overlord_bunker_capacity != usize::MAX
            && self.transport.overlord_bunker_capacity > 0
        {
            return true;
        }
        match self.transport.contain_module_kind {
            ContainModuleKind::Transport
            | ContainModuleKind::RiderChange
            | ContainModuleKind::RailedTransport
            | ContainModuleKind::InternetHack => true,
            ContainModuleKind::Garrison
            | ContainModuleKind::Heal
            | ContainModuleKind::Cave
            | ContainModuleKind::Tunnel
            | ContainModuleKind::Parachute => false,
            ContainModuleKind::None => {
                self.transport.is_helix_transport
                    || self.transport.is_battle_bus_transport
                    || self.transport.is_technical_transport
                    || self.transport.is_humvee_transport
                    || self.transport.is_troop_crawler_transport
                    || self.transport.is_combat_chinook_transport
                    || self.transport.is_listening_outpost_transport
            }
        }
    }

    /// Whether frozen capacity is measured in authored passenger slots rather
    /// than bodies.  RiderChange intentionally returns false because it is
    /// never advertised as normal Enter before its roster transaction exists.
    #[inline]
    pub fn normal_enter_uses_transport_slots(&self) -> bool {
        use crate::game_logic::ContainModuleKind;

        if self.transport.contain_module_kind == ContainModuleKind::InternetHack {
            return true;
        }
        if self.transport.is_tunnel_network
            || self.is_structure
            || self.occupants.max_garrison > 0
            || self.transport.contain_module_kind == ContainModuleKind::Garrison
        {
            return false;
        }
        matches!(
            self.transport.contain_module_kind,
            ContainModuleKind::Transport | ContainModuleKind::RailedTransport
        ) || (self.transport.overlord_bunker_capacity != usize::MAX
            && self.transport.overlord_bunker_capacity > 0)
            || self.transport.is_helix_transport
            || self.transport.is_battle_bus_transport
            || self.transport.is_technical_transport
            || self.transport.is_humvee_transport
            || self.transport.is_troop_crawler_transport
            || self.transport.is_combat_chinook_transport
            || self.transport.is_listening_outpost_transport
    }

    /// C++ `AllowInsideKindOf = INFANTRY` role as represented by the active
    /// host containment implementations.  TunnelContain is the deliberate
    /// exception: it accepts non-aircraft units from the shared tunnel pool.
    pub fn normal_enter_requires_infantry(&self) -> bool {
        if self.transport.contain_module_present {
            return self.transport.contain_admission
                == crate::game_logic::ContainAdmission::InfantryOnly;
        }
        if self.transport.is_tunnel_network {
            return false;
        }

        self.is_structure
            || (self.transport.overlord_bunker_capacity != usize::MAX
                && self.transport.overlord_bunker_capacity > 0)
            || self.transport.is_humvee_transport
            || self.transport.is_listening_outpost_transport
            || self.transport.is_troop_crawler_transport
            || self.transport.is_battle_bus_transport
            || self.transport.is_technical_transport
            || self.transport.is_combat_cycle_transport
    }

    /// C++ `TunnelContain` and `CombatChinookContain` reject aircraft.
    pub fn normal_enter_forbids_aircraft(&self) -> bool {
        if self.transport.contain_module_kind == crate::game_logic::ContainModuleKind::Cave {
            return true;
        }
        if self.transport.contain_module_present {
            return matches!(
                self.transport.contain_admission,
                crate::game_logic::ContainAdmission::InfantryOnly
                    | crate::game_logic::ContainAdmission::InfantryOrVehicle
            );
        }
        self.transport.is_tunnel_network
            || self.transport.is_combat_chinook_transport
            || self.transport.is_helix_transport
    }

    /// C++ OpenContain allows relationships independently of the global
    /// non-owner-empty rule.  The frame resolves the relationship from its
    /// frozen player provenance before calling this method.
    pub fn normal_enter_allows_relationship(
        &self,
        relationship: game_engine::common::game_common::Relationship,
    ) -> bool {
        if !self.transport.contain_module_present {
            return true;
        }
        match relationship {
            game_engine::common::game_common::Relationship::Allies => {
                self.transport.contain_allow_allies_inside
            }
            game_engine::common::game_common::Relationship::Enemies => {
                self.transport.contain_allow_enemies_inside
            }
            game_engine::common::game_common::Relationship::Neutral => {
                self.transport.contain_allow_neutral_inside
            }
        }
    }
}

#[cfg(test)]
mod drawable_shroud_tests {
    use super::*;
    use std::hash::Hash;

    #[test]
    fn drawable_shroud_status_keeps_cxx_ordinals_and_safe_defaults() {
        fn requires_hash<T: Hash>() {}

        let statuses = [
            PresentationObjectShroudStatus::Invalid,
            PresentationObjectShroudStatus::Clear,
            PresentationObjectShroudStatus::PartialClear,
            PresentationObjectShroudStatus::Fogged,
            PresentationObjectShroudStatus::Shrouded,
            PresentationObjectShroudStatus::InvalidButPreviousValid,
        ];
        for (ordinal, status) in statuses.into_iter().enumerate() {
            let facts = PresentationDrawableShroudFacts::direct_host_object(status, true);
            assert_eq!(status as u8, ordinal as u8);
            assert_eq!(facts.direct_game_client_status(), Some((status, true)));
            assert_eq!(facts.requires_scene_shroud_material(), ordinal > 1);
        }

        requires_hash::<PresentationObjectShroudStatus>();
        requires_hash::<PresentationDrawableLifetime>();
        requires_hash::<PresentationDrawableShroudFacts>();

        let default_from_old_frame: PresentationDrawableShroudFacts =
            serde_json::from_str("{}").expect("missing fields use safe defaults");
        assert_eq!(
            default_from_old_frame,
            PresentationDrawableShroudFacts::default()
        );
        assert_eq!(
            default_from_old_frame.lifetime,
            PresentationDrawableLifetime::Unknown
        );
        assert_eq!(
            default_from_old_frame.raw_status,
            PresentationObjectShroudStatus::Invalid
        );
        assert!(!default_from_old_frame.requires_scene_shroud_material());
        assert!(default_from_old_frame.direct_game_client_status().is_none());

        let partial = PresentationDrawableShroudFacts::direct_host_object(
            PresentationObjectShroudStatus::PartialClear,
            false,
        );
        assert!(partial.requires_scene_shroud_material());
        assert_eq!(
            partial.direct_game_client_status(),
            Some((
                generals_sim::object::ObjectShroudStatus::PartialClear,
                false
            ))
        );
        assert!(
            !PresentationDrawableShroudFacts::direct_host_object(
                PresentationObjectShroudStatus::Clear,
                false,
            )
            .requires_scene_shroud_material()
        );
        assert!(
            PresentationDrawableShroudFacts::direct_host_object(
                PresentationObjectShroudStatus::InvalidButPreviousValid,
                true,
            )
            .requires_scene_shroud_material()
        );
    }
}

fn missing_recrew_kind() -> bool {
    true
}
