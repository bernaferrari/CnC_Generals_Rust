//! Transport admission, garrison ownership, passenger capacity and exit rules.
use super::*;

impl Object {
    pub fn is_railed_transport(&self) -> bool {
        self.thing.template.docking.dock_kind == crate::game_logic::DockKind::RailedTransport
            || self.thing.template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::RailedTransport
    }

    pub fn can_contain(&self) -> bool {
        if !self.is_alive() {
            return false;
        }
        // C++ RiderChangeContain refuses a new rider after onRemoving starts
        // the delayed scuttle.  The object may still be alive for those
        // frames, so ordinary alive/capacity checks alone are insufficient.
        if self.thing.template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::RiderChange
            && self.rider_change.is_scuttled()
        {
            return false;
        }
        // The literal OverlordContain roster has one portable payload slot.
        // Infantry capacity belongs to that payload's actual contain module.
        if self.is_overlord_style_container() {
            return true;
        }
        // GLA Tunnel Network: TunnelContain entrance (shared team pool).
        if self.is_tunnel_network_style_container()
            || self.thing.template.transport.contain_module.kind.is_tunnel_contain()
            || self.thing.template.transport.contain_module.kind.is_cave_contain()
        {
            return self.is_kind_of(KindOf::Structure);
        }
        // C++ HealContain: barracks/hospital OpenContain, not a garrison.
        if self.thing.template.transport.contain_module.kind.is_heal_contain() {
            return self.thing.template.transport.contain_module.slots.unwrap_or(0) > 0
                || self
                    .work.building_data
                    .as_ref()
                    .is_some_and(|b| b.max_garrison > 0);
        }
        // `InternetHackContain` is a real structure-side transport
        // interface.  Its exact admission/controller checks remain in the
        // normal Enter authority path; a generic structure cannot borrow it.
        if self.thing.template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::InternetHack
        {
            return self.transit.passengers.max_transport > 0;
        }
        // `RailedTransportContain` is not a generic vehicle transport in
        // retail (the AutoFerry, for example, is KINDOF_TRANSPORT).  Its
        // explicit Slots field is nevertheless a real containment interface
        // once the separate RailedTransportDockUpdate has accepted a dock.
        if self.is_railed_transport() {
            return self.thing.template.transport.railed_transport_slots.is_some();
        }
        // C++ `canEnterObject` asks for a real ContainModuleInterface.  A
        // vehicle's footprint or selection radius cannot fabricate one.  The
        // parsed module path covers arbitrary retail TransportContain and
        // RiderChangeContain objects; the explicit flags below cover the host
        // implementations that retain their own specialized state.
        if self
            .thing
            .template
            .transport.contain_module
            .kind
            .is_mobile_container()
        {
            return self.transit.passengers.max_transport > 0;
        }
        if self.transit.passengers.is_helix_transport
            || self.transit.passengers.is_battle_bus_transport
            || self.transit.passengers.is_technical_transport
            || self.transit.passengers.is_combat_cycle_transport
            || self.transit.passengers.is_humvee_transport
            || self.transit.passengers.is_troop_crawler_transport
            || self.transit.passengers.is_combat_chinook_transport
            || self.transit.passengers.is_listening_outpost_transport
            || self.aircraft.chinook_ai.is_some()
        {
            return self.transit.passengers.max_transport > 0;
        }
        // Vehicle residual transport: any KINDOF_VEHICLE is a real container
        // (host residual; C++ TransportContain admission still applies through
        // has_capacity_for / Enter slot weighting).  Authored zero-capacity
        // modules above already returned; this covers hand-built fixtures and
        // late bootstrap where no named installer ran.
        if self.is_kind_of(KindOf::Vehicle) {
            return true;
        }

        // Structures: only garrisonable buildings with residual capacity > 0.
        // Fail-closed: faction producers / non-bunker structures reject Enter.
        if self.is_kind_of(KindOf::Structure) {
            if self.is_garrison_contain() && !self.garrison_container_accepts_entry() {
                return false;
            }
            return self
                .work.building_data
                .as_ref()
                .map(|b| b.max_garrison > 0)
                .unwrap_or(false);
        }
        false
    }

    /// C++ GarrisonContain vs Heal/Tunnel/transport structures.
    pub fn is_garrison_contain(&self) -> bool {
        self.thing.template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::Garrison
            || (self.is_kind_of(KindOf::Structure)
                && self
                    .work.building_data
                    .as_ref()
                    .is_some_and(|b| b.max_garrison > 0)
                && !self.thing.template.transport.contain_module.kind.is_heal_contain()
                && !self.thing.template.transport.contain_module.kind.is_tunnel_contain()
                && !self.thing.template.transport.contain_module.kind.is_cave_contain())
    }

    /// C++ GarrisonContain::isImmuneToClearBuildingAttacks.
    pub fn is_immune_to_clear_building_attacks(&self) -> bool {
        if self.thing.template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::Garrison
        {
            return self
                .thing
                .template
                .transport.contain_module
                .immune_to_clear_building_attacks;
        }
        // C++ OpenContain default is true; only garrisonable modules are cleared.
        true
    }

    /// C++ GarrisonContainModuleData::m_isEnclosingContainer (default true).
    pub fn is_enclosing_garrison_container(&self) -> bool {
        if !self.is_garrison_contain() {
            return true;
        }
        self.thing.template.transport.contain_module.is_enclosing_container
    }

    /// C++ `ContainModuleInterface::isEnclosingContainerFor`.
    /// OpenContain default TRUE. Exceptions: Parachute always FALSE,
    /// Overlord first passenger / portable bunker FALSE, Helix portable
    /// FALSE, Garrison reads `IsEnclosingContainer` (Fire Base No).
    pub fn is_enclosing_container_for(&self, victim: &Object) -> bool {
        if self.effects.payload.paradrop_parachute
            || self.thing.template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::Parachute
        {
            return false;
        }
        if self.is_overlord_style_container()
            && self.transit.occupants.first().is_some_and(|&id| id == victim.id)
        {
            return false;
        }
        if self.transit.passengers.is_helix_transport && self.transit.passengers.overlord_portable_occupant == Some(victim.id) {
            return false;
        }
        if self.is_garrison_contain() {
            return self.is_enclosing_garrison_container();
        }
        true
    }

    /// C++ GarrisonContain::onContaining / onRemoving OBJECT_STATUS_CAN_ATTACK.
    pub fn set_garrison_can_attack(&mut self, enabled: bool) {
        if enabled {
            let _ = self.apply_status_bits_upgrade_masks(&["CAN_ATTACK"], &[]);
        } else {
            let _ = self.apply_status_bits_upgrade_masks(&[], &["CAN_ATTACK"]);
        }
    }

    pub fn garrison_evac_disposition(&self) -> u8 {
        self.work.building_data
            .as_ref()
            .map(|b| b.evac_disposition)
            .filter(|&d| d > 0)
            .unwrap_or(3)
    }

    pub fn set_garrison_evac_disposition(&mut self, disposition: u8) {
        if let Some(bd) = self.work.building_data.as_mut() {
            bd.evac_disposition = disposition;
        }
    }

    /// C++ GarrisonContain::isValidContainerFor health / ReallyDamaged gates.
    pub fn garrison_container_accepts_entry(&self) -> bool {
        if self.active_body_ledger.health.current <= 0.0 {
            return false;
        }
        if self.active_body_ledger.body_damage_state
            == generals_sim::object::BodyDamageType::ReallyDamaged
            && !self.is_kind_of(KindOf::GarrisonableUntilDestroyed)
        {
            return false;
        }
        true
    }

    pub(crate) fn restore_garrison_original_team_if_empty_with_partition_owner(
        &mut self,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.restore_garrison_original_team_if_empty_with_partition_context(
            ownership_events,
            Some(partition),
        )
    }
    fn restore_garrison_original_team_if_empty_with_partition_context(
        &mut self,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) {
        self.require_partition_owner(partition.as_deref());
        let empty = self
            .work.building_data
            .as_ref()
            .map(|b| b.garrisoned_units.is_empty())
            .unwrap_or(true);
        if !empty {
            return;
        }
        let orig = self.work.building_data.as_ref().and_then(|b| b.original_team);
        let original_owner = self
            .work.building_data
            .as_ref()
            .and_then(|b| b.original_garrison_player_id);
        if let Some(bd) = self.work.building_data.as_mut() {
            bd.original_team = None;
            bd.original_garrison_player_id = None;
            bd.hide_garrisoned_state = false;
            bd.garrison_guns.clear();
            bd.garrison_point_occupant.clear();
        }
        self.set_garrison_can_attack(false);
        if let Some(orig) = orig {
            self.set_team_and_owner_with_partition_context(
                orig,
                original_owner,
                ownership_events,
                partition,
            );
        }
    }

    /// C++ `Object::getTransportSlotCount` subset.  The raw Object INI value
    /// is zero by default in C++; missing metadata therefore must not let a
    /// source unit enter a capacity-checked normal transport.
    #[inline]
    pub fn transport_slot_count(&self) -> usize {
        // Object.cpp704: ParachuteContain isSpecialZeroSlotContainer.
        if self.thing.template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::Parachute
        {
            return 0;
        }
        self.thing.template.transport.transport_slot_count.unwrap_or(0)
    }

    /// Frozen/typed `AllowInsideKindOf` decision for normal player Enter.
    /// Specialized host transports are kept explicit rather than inferred from
    /// their template spelling; parsed source data takes precedence whenever a
    /// concrete module was retained.
    pub fn normal_enter_admission(&self) -> crate::game_logic::ContainAdmission {
        use crate::game_logic::{ContainAdmission, ContainModuleKind};

        if self.is_tunnel_network_style_container() {
            return ContainAdmission::InfantryOrVehicle;
        }
        if self.is_cave_style_container() {
            // CaveContain delegates eligibility to TunnelTracker, which
            // accepts every non-aircraft object regardless of OpenContain masks.
            return ContainAdmission::AnyMobile;
        }
        // `RiderChangeContain` is not an ordinary one-seat transport.  It is
        // admitted only when the exact parsed roster and its bounded Combat
        // Cycle transaction are available; an old name-based Combat Cycle
        // marker alone remains deliberately fail-closed.
        if self.thing.template.transport.contain_module.kind == ContainModuleKind::RiderChange {
            return if self.supports_authored_rider_change_normal_enter() {
                self.thing.template.transport.contain_module.admission
            } else {
                ContainAdmission::Unsupported
            };
        }
        if self.is_combat_cycle_style_container() {
            return ContainAdmission::Unsupported;
        }
        if self.thing.template.transport.contain_module.kind != ContainModuleKind::None {
            return self.thing.template.transport.contain_module.admission;
        }
        if self.is_humvee_style_container()
            || self.is_battle_bus_style_container()
            || self.is_technical_style_container()
            || self.is_combat_cycle_style_container()
            || self.is_listening_outpost_style_container()
            || self.is_troop_crawler_style_container()
        {
            return ContainAdmission::InfantryOnly;
        }
        if self.is_combat_chinook_style_container() || self.transit.passengers.is_helix_transport {
            return ContainAdmission::InfantryOrVehicle;
        }
        ContainAdmission::Unsupported
    }

    #[inline]
    pub fn supports_normal_enter(&self) -> bool {
        self.normal_enter_admission() != crate::game_logic::ContainAdmission::Unsupported
    }

    #[inline]
    pub fn normal_enter_requires_infantry(&self) -> bool {
        self.normal_enter_admission() == crate::game_logic::ContainAdmission::InfantryOnly
    }

    #[inline]
    pub fn normal_enter_forbids_aircraft(&self) -> bool {
        matches!(
            self.normal_enter_admission(),
            crate::game_logic::ContainAdmission::InfantryOnly
                | crate::game_logic::ContainAdmission::InfantryOrVehicle
        )
    }

    /// `TransportContain::isValidContainerFor` is stricter than
    /// `OpenContain`: an ordinary transport, Helix, or railed transport only
    /// accepts a rider controlled by the *same player*.  This is deliberately
    /// not an alliance/faction test: two same-faction skirmish slots do not
    /// share seats.  GarrisonContain and TunnelContain retain their separate
    /// C++ rules.
    #[inline]
    pub fn normal_enter_requires_exact_controller(&self) -> bool {
        use crate::game_logic::ContainModuleKind;

        if self.is_tunnel_network_style_container() {
            return false;
        }
        match self.thing.template.transport.contain_module.kind {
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
                self.transit.passengers.is_helix_transport
                    || self.transit.passengers.is_battle_bus_transport
                    || self.transit.passengers.is_technical_transport
                    || self.transit.passengers.is_combat_cycle_transport
                    || self.transit.passengers.is_humvee_transport
                    || self.transit.passengers.is_troop_crawler_transport
                    || self.transit.passengers.is_combat_chinook_transport
                    || self.transit.passengers.is_listening_outpost_transport
            }
        }
    }

    /// Whether normal Enter capacity is measured in the rider's authored
    /// `TransportSlotCount` rather than one contained body.  C++
    /// TransportContain maintains `m_extraSlotsInUse`; GarrisonContain and
    /// TunnelTracker instead count contained objects.
    #[inline]
    pub fn normal_enter_uses_transport_slots(&self) -> bool {
        use crate::game_logic::ContainModuleKind;

        // RiderChange replaces its sole payload atomically and explicitly
        // ignores TransportContain capacity, matching C++ isValidContainerFor
        // with CHECK_CAPACITY=false.
        if self.thing.template.transport.contain_module.kind == ContainModuleKind::RiderChange {
            return false;
        }
        if self.thing.template.transport.contain_module.kind == ContainModuleKind::InternetHack {
            return true;
        }
        if self.is_tunnel_network_style_container()
            || (self.is_kind_of(KindOf::Structure)
                && !self.is_kind_of(KindOf::PortableStructure))
            || self.thing.template.transport.contain_module.kind == ContainModuleKind::Garrison
        {
            return false;
        }
        matches!(
            self.thing.template.transport.contain_module.kind,
            ContainModuleKind::Transport | ContainModuleKind::RailedTransport
        ) || self.is_overlord_style_container()
            || self.transit.passengers.is_helix_transport
            || self.transit.passengers.is_battle_bus_transport
            || self.transit.passengers.is_technical_transport
            || self.transit.passengers.is_combat_cycle_transport
            || self.transit.passengers.is_humvee_transport
            || self.transit.passengers.is_troop_crawler_transport
            || self.transit.passengers.is_combat_chinook_transport
            || self.transit.passengers.is_listening_outpost_transport
    }

    /// C++ OpenContain relationship gate with ownership-aware relationship
    /// resolution supplied by GameLogic.
    pub fn allows_normal_enter_for_relationship(
        &self,
        relationship: game_engine::common::game_common::Relationship,
    ) -> bool {
        let metadata = &self.thing.template.transport.contain_module;
        if metadata.kind == crate::game_logic::ContainModuleKind::None {
            return true;
        }
        match relationship {
            game_engine::common::game_common::Relationship::Allies => metadata.allow_allies_inside,
            game_engine::common::game_common::Relationship::Enemies => metadata.allow_enemies_inside,
            game_engine::common::game_common::Relationship::Neutral => metadata.allow_neutral_inside,
        }
    }

    pub fn has_capacity_for(&self, count: usize) -> bool {
        // InternetHackContain is a structure, but its authored `Slots` are
        // transport slots rather than GarrisonContain bodies.  Its normal
        // Enter authority already computes weighted slot availability; this
        // arrival-side guard must not reinterpret it as `max_garrison`.
        if self.thing.template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::InternetHack
        {
            let cap = self.transport_capacity();
            return cap > 0 && self.contained_unit_ids().len().saturating_add(count) <= cap;
        }
        if self.is_kind_of(KindOf::PortableStructure)
            && self.thing.template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::Transport
        {
            let cap = self.transport_capacity();
            return cap > 0 && self.contained_unit_ids().len().saturating_add(count) <= cap;
        }
        if let Some(building) = &self.work.building_data {
            if building.max_garrison == 0 {
                return false;
            }
            building.garrisoned_units.len() + count <= building.max_garrison
        } else if self.is_kind_of(KindOf::Vehicle)
            // C++ TransportContain::getContainMax (TransportContain.cpp:105)
            // is slot-based, not KindOf-based: aircraft transports such as
            // the Combat Chinook (TransportContain Slots=8, KINDOF_AIRCRAFT)
            // admit riders through the same m_slotCapacity arithmetic
            // (TransportContain.cpp:183-186) as ground vehicles.
            || self.is_kind_of(KindOf::Aircraft)
            || self.thing.template.docking.dock_kind == crate::game_logic::DockKind::RailedTransport
        {
            let cap = self.transport_capacity();
            if cap == 0 {
                return false;
            }
            self.transit.occupants.len() + count <= cap
        } else {
            false
        }
    }

    /// Residual garrison capacity (structures only). 0 = not garrisonable.
    pub fn garrison_capacity(&self) -> usize {
        self.work.building_data
            .as_ref()
            .map(|b| b.max_garrison)
            .unwrap_or(0)
    }

    /// True when this object authors an `OverlordContain` module (C++
    /// `OverlordContain::isSpecialOverlordStyleContainer`, OverlordContain.h).
    /// Its portable rider is the only add-on source; contain queries redirect
    /// to that rider's own ContainModule (OverlordContain.cpp:157-181).
    pub fn is_overlord_style_container(&self) -> bool {
        self.thing.template.transport.contain_module.is_overlord_contain
    }

    /// C++ OCL `ContainInsideSourceObject` portable-structure admission:
    /// native HelixContain slot or authored OverlordContain.
    pub(crate) fn admits_ocl_portable_structure(&self) -> bool {
        let contain = &self.thing().template.transport.contain_module;
        (self.transit.passengers.is_helix_transport && contain.is_helix_contain) || contain.is_overlord_contain
    }

    /// Install residual HelixContain transport (Slots=5).
    /// C++ OpenContain default `m_passengersAllowedToFire = FALSE`.
    /// `PassengersFireUpgrade` (Battle Bunker) sets the flag later.
    /// HelixContain still applies WEAPONBONUSCONDITION_GARRISONED on enter.
    pub fn install_helix_transport(&mut self) {
        self.transit.passengers.is_helix_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_overlord_addons::HELIX_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = false;
        // Helix can hold infantry / vehicle / portable structure.
        // Fail-closed: allow_inside matrix simplified to transport capacity.
    }

    /// C++ OverlordContain::onBodyDamageStateChange (OverlordContain.cpp:140-153)
    /// mirrors the hull state only onto a contained portable rider.
    pub fn has_portable_overlord_addon(&self) -> bool {
        self.transit.passengers.overlord_portable_occupant.is_some()
    }

    pub fn apply_overlord_addon_set_damage_state(
        &mut self,
        new_state: generals_sim::object::BodyDamageType,
    ) {
        if matches!(
            new_state,
            generals_sim::object::BodyDamageType::Rubble
        ) {
            return;
        }
        let target = self
            .condition.damage.body_damage_policy
            .health_for_state(self.active_body_ledger.health.maximum.max(0.0), new_state);
        self.internal_change_health(target - self.active_body_ledger.health.current);
    }

    /// C++ Emperor shape: innate `PropagandaTowerBehavior` authored on an
    /// `OverlordContain` host (TankGeneral.ini Tank_ChinaTankEmperor), rather
    /// than granted by the portable tower addon.
    pub fn authors_innate_propaganda_tower(&self) -> bool {
        self.authors_behavior_module("PropagandaTowerBehavior")
            && self.authors_behavior_module("OverlordContain")
    }

    /// Whether this session's exact Object definition authors a behavior
    /// module of `class_name`.
    pub(crate) fn authors_behavior_module(&self, class_name: &str) -> bool {
        self.thing()
            .template
            .modules.receiving_object_definition
            .as_deref()
            .is_some_and(|definition| {
                definition
                    .behavior_modules
                    .iter()
                    .any(|module| module.class_name.eq_ignore_ascii_case(class_name))
            })
    }

    /// Install a TunnelContain entrance. `capacity` is the receiving session's
    /// GameData `MaxTunnelCapacity` (C++ TunnelTracker.cpp:81-84 reads
    /// `TheGlobalData->m_maxTunnelCapacity`); GameLogic enforces the
    /// per-player shared pool count.
    pub fn install_tunnel_network(&mut self, capacity: usize) {
        self.transit.passengers.is_tunnel_network = true;
        if let Some(bd) = self.work.building_data.as_mut() {
            bd.max_garrison = capacity;
        } else {
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = capacity;
            self.work.building_data = Some(Box::new(bd));
        }
    }

    /// C++ `getControllingPlayer()->getTunnelSystem()` key.
    #[inline]
    pub fn tunnel_system_key(&self) -> u32 {
        crate::game_logic::host_tunnel_network::tunnel_system_key(self.owner_player_id, self.team)
    }

    /// True when this structure is a GLA Tunnel Network residual entrance.
    pub fn is_tunnel_network_style_container(&self) -> bool {
        self.transit.passengers.is_tunnel_network || self.thing.template.transport.contain_module.kind.is_tunnel_contain()
    }

    /// C++ CaveContain: CaveIndex-shared CaveSystem tracker.
    /// `capacity` is the receiving session's GameData `MaxTunnelCapacity`
    /// (CaveSystem trackers share TunnelTracker::getContainMax).
    pub fn install_cave_contain(&mut self, cave_index: i32, capacity: usize) {
        self.transit.passengers.is_cave_contain = true;
        self.transit.passengers.cave_index = cave_index;
        if let Some(bd) = self.work.building_data.as_mut() {
            bd.max_garrison = capacity;
        } else {
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = capacity;
            self.work.building_data = Some(Box::new(bd));
        }
    }

    pub fn is_cave_style_container(&self) -> bool {
        self.transit.passengers.is_cave_contain || self.thing.template.transport.contain_module.kind.is_cave_contain()
    }

    /// Install residual GLA Technical transport:
    /// C++ TransportContain Slots=5, AllowInsideKindOf=INFANTRY.
    /// Passengers ride (bed garrison residual) but do **not** fire
    /// (`PassengersAllowedToFire` unset in retail).
    /// Fail-closed: not chassis reskin / W3D gunner matrix.
    pub fn install_technical_transport(&mut self) {
        self.transit.passengers.is_technical_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_technical::TECHNICAL_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = false;
        self.transit.passengers.armed_riders_upgrade_weapon_set = false;
    }

    /// True when this vehicle is a GLA Technical residual transport.
    pub fn is_technical_style_container(&self) -> bool {
        self.transit.passengers.is_technical_transport
    }

    /// True when this vehicle is a GLA Combat Cycle residual transport.
    pub fn is_combat_cycle_style_container(&self) -> bool {
        self.transit.passengers.is_combat_cycle_transport
    }

    /// True only for the parsed, bounded RiderChangeContain path.  The
    /// specialized Combat Cycle residual is an *effect* implementation, not
    /// admission evidence: the complete Object INI roster is sufficient here;
    /// no template basename/legacy transport flag is used to enable Enter.
    #[inline]
    pub fn supports_authored_rider_change_normal_enter(&self) -> bool {
        !self.rider_change.is_scuttled()
            && self
                .thing
                .template
                .transport.contain_module
                .has_supported_rider_change_roster()
    }

    /// Install residual America Humvee transport:
    /// C++ TransportContain Slots=5, PassengersAllowedToFire=Yes,
    /// AllowInsideKindOf=INFANTRY.
    /// Fail-closed: not multi-exit-path / drone ObjectCreationUpgrade matrix.
    pub fn install_humvee_transport(&mut self) {
        self.transit.passengers.is_humvee_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_humvee::HUMVEE_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = true;
        self.transit.passengers.armed_riders_upgrade_weapon_set = false;
    }

    /// True when this vehicle is an America Humvee residual transport.
    pub fn is_humvee_style_container(&self) -> bool {
        self.transit.passengers.is_humvee_transport
    }

    /// Install residual China Troop Crawler transport:
    /// C++ TransportContain Slots=8, AllowInsideKindOf=INFANTRY,
    /// InitialPayload Redguard×8, GoAggressiveOnExit residual (exit-to-fight).
    /// Passengers do **not** fire from inside (`PassengersAllowedToFire` unset).
    /// Fail-closed: not multi-exit-path / HealthRegen / wounded retrieve matrix.
    pub fn install_troop_crawler_transport(&mut self) {
        self.transit.passengers.is_troop_crawler_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_troop_crawler::TROOP_CRAWLER_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = false;
        self.transit.passengers.armed_riders_upgrade_weapon_set = false;
    }

    /// True when this vehicle is a China Troop Crawler residual transport.
    pub fn is_troop_crawler_style_container(&self) -> bool {
        self.transit.passengers.is_troop_crawler_transport
    }

    /// Install residual Air Force Combat Chinook transport:
    /// C++ TransportContain Slots=8, PassengersAllowedToFire=Yes,
    /// ArmedRidersUpgradeMyWeaponSet=Yes, AllowInsideKindOf=INFANTRY VEHICLE.
    /// Fail-closed: leftover dual-world ropes/drawable still require OBJECT_REGISTRY.
    pub fn install_combat_chinook_transport(&mut self, frame: u32) {
        self.transit.passengers.is_combat_chinook_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = true;
        self.transit.passengers.armed_riders_upgrade_weapon_set = true;
        self.thing
            .template
            .transport.contain_module
            .weapon_bonus_passed_to_passengers = crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_WEAPON_BONUS_PASSED_TO_PASSENGERS;
        {
            use game_engine::common::system::kind_of::KindOfMask;
            let contain = &mut self.thing.template.transport.contain_module;
            contain.allow_inside_kind_of = KindOfMask::INFANTRY.bits() | KindOfMask::VEHICLE.bits();
            contain.forbid_inside_kind_of =
                KindOfMask::AIRCRAFT.bits() | KindOfMask::HUGE_VEHICLE.bits();
        }
        // Combat Chinook KindOf includes CAN_ATTACK (vanilla Chinook does not).
        self.thing.template.add_kind_of(KindOf::Attackable);
        let p = self.get_position();
        self.aircraft.chinook_ai = Some(
            Box::new(generals_sim::chinook::ChinookAi::new_combat([p.x, p.z, p.y])),
        );
        // Retail WeaponSet Conditions=None has PRIMARY NONE until PLAYER_UPGRADE
        // (ListeningOutpostUpgradedDummyWeapon). Strip kind-based Weapon::default.
        self.set_weapon_condition_at_frame(3, false, frame);
        self.armament.weapon = None;
    }

    /// Vanilla AmericaVehicleChinook: TransportContain Slots=8 + ChinookAI, no passenger fire.
    pub fn install_chinook_transport(&mut self) {
        self.transit.passengers.max_transport = crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = false;
        self.transit.passengers.armed_riders_upgrade_weapon_set = false;
        {
            use game_engine::common::system::kind_of::KindOfMask;
            let contain = &mut self.thing.template.transport.contain_module;
            contain.allow_inside_kind_of = KindOfMask::INFANTRY.bits() | KindOfMask::VEHICLE.bits();
            contain.forbid_inside_kind_of =
                KindOfMask::AIRCRAFT.bits() | KindOfMask::HUGE_VEHICLE.bits();
        }
        let p = self.get_position();
        if self.aircraft.chinook_ai.is_none() {
            self.aircraft.chinook_ai = Some(
                Box::new(generals_sim::chinook::ChinookAi::new_vanilla([p.x, p.z, p.y])),
            );
        }
    }

    /// True when this vehicle is an AirF Combat Chinook residual transport.
    pub fn is_combat_chinook_style_container(&self) -> bool {
        self.transit.passengers.is_combat_chinook_transport
    }

    /// Install residual China Listening Outpost transport + detect residual:
    /// C++ TransportContain Slots=2, PassengersAllowedToFire=Yes,
    /// ArmedRidersUpgradeMyWeaponSet=Yes, AllowInsideKindOf=INFANTRY,
    /// StealthDetectorUpdate DetectionRange=300, InnateStealth=Yes.
    /// Fail-closed: not multi-door exit / IR FX / RIDERS_ATTACKING uncloak matrix.
    pub fn install_listening_outpost_transport(&mut self, frame: u32) {
        self.transit.passengers.is_listening_outpost_transport = true;
        self.transit.passengers.max_transport =
            crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = true;
        self.transit.passengers.armed_riders_upgrade_weapon_set = true;
        // Detector residual (DetectionRange = 300).
        self.sensors.detector.enabled = true;
        self.sensors.detector.range =
            crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_DETECTION_RANGE;
        // Retail WeaponSet Conditions=None has PRIMARY NONE until PLAYER_UPGRADE.
        self.set_weapon_condition_at_frame(3, false, frame);
        self.armament.weapon = None;
        // KindOf residual includes CAN_ATTACK (for dummy weapon range residual).
        self.thing.template.add_kind_of(KindOf::Attackable);
    }

    /// True when this vehicle is a China Listening Outpost residual transport.
    pub fn is_listening_outpost_style_container(&self) -> bool {
        self.transit.passengers.is_listening_outpost_transport
    }

    /// Seats and firing rules come from the unit's admitted TransportContain
    /// definition, whichever built-in transport it resembles.
    pub(crate) fn adopt_authored_transport(&mut self) {
        let Some(exit) = self
            .thing
            .template
            .draw
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.transport_contain_exit)
        else {
            return;
        };
        if !exit.is_transport_contain {
            return;
        }
        self.transit.passengers.passengers_allowed_to_fire = exit.passengers_allowed_to_fire;
        self.transit.passengers.armed_riders_upgrade_weapon_set =
            exit.armed_riders_upgrade_weapon_set;
        if let Some(slots) = self.thing.template.transport.contain_module.slots {
            self.transit.passengers.max_transport = slots;
        }
    }

    /// C++ TransportContain ExitDelay frames for this hull.
    pub fn transport_exit_delay_frames(&self) -> u32 {
        if let Some(exit) = self
            .thing
            .template
            .draw
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.transport_contain_exit)
        {
            return exit.exit_delay_frames;
        }
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return 0;
        }
        if self.is_humvee_style_container() {
            crate::game_logic::host_humvee::HUMVEE_EXIT_DELAY_FRAMES
        } else if self.is_battle_bus_style_container() {
            crate::game_logic::host_battle_bus::BATTLE_BUS_EXIT_DELAY_FRAMES
        } else if self.is_troop_crawler_style_container() {
            crate::game_logic::host_troop_crawler::TROOP_CRAWLER_EXIT_DELAY_FRAMES
        } else if self.is_combat_chinook_style_container() || self.aircraft.chinook_ai.is_some() {
            crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_EXIT_DELAY_FRAMES
        } else if self.is_listening_outpost_style_container() {
            crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_EXIT_DELAY_FRAMES
        } else {
            0
        }
    }

    /// C++ TransportContain `DelayExitInAir` — Battle Bus only.
    pub fn transport_delay_exit_in_air(&self) -> bool {
        if let Some(exit) = self
            .thing
            .template
            .draw
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.transport_contain_exit)
        {
            return exit.delay_exit_in_air;
        }
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return false;
        }
        self.is_battle_bus_style_container()
    }

    /// C++ TransportContain `GoAggressiveOnExit`.
    pub fn transport_go_aggressive_on_exit(&self) -> bool {
        if let Some(exit) = self
            .thing
            .template
            .draw
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.transport_contain_exit)
        {
            return exit.go_aggressive_on_exit;
        }
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return false;
        }
        self.is_humvee_style_container()
            || self.is_battle_bus_style_container()
            || self.is_troop_crawler_style_container()
            || self.is_combat_chinook_style_container()
            || self.is_listening_outpost_style_container()
            || self.is_technical_style_container()
            || self.aircraft.chinook_ai.is_some()
    }

    /// C++ TransportContain `KeepContainerVelocityOnExit`.
    /// Default FALSE; only the authored store field enables the hull kick.
    pub fn transport_keep_container_velocity_on_exit(&self) -> bool {
        self.thing
            .template
            .transport.contain_module
            .keep_container_velocity_on_exit
    }

    /// C++ OpenContainModuleData::m_numberOfExitPaths.
    pub fn transport_number_of_exit_paths(&self) -> i32 {
        if let Some(exit) = self.thing.template.draw.receiving_client_template.as_ref()
            .and_then(|template| template.open_contain_exit)
        {
            return exit.path_count;
        }
        if self.is_humvee_style_container() {
            crate::game_logic::host_humvee::HUMVEE_NUMBER_OF_EXIT_PATHS as i32
        } else if self.is_battle_bus_style_container() {
            crate::game_logic::host_battle_bus::BATTLE_BUS_NUMBER_OF_EXIT_PATHS as i32
        } else if self.is_troop_crawler_style_container() {
            crate::game_logic::host_troop_crawler::TROOP_CRAWLER_NUMBER_OF_EXIT_PATHS as i32
        } else if self.is_listening_outpost_style_container() {
            crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_NUMBER_OF_EXIT_PATHS as i32
        } else if self.is_combat_chinook_style_container() {
            crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_NUMBER_OF_EXIT_PATHS as i32
        } else {
            1
        }
    }

    /// C++ `Object::isAboveTerrain` residual for DelayExitInAir.
    pub fn is_above_terrain_for_exit(&self) -> bool {
        self.status.airborne_target
            || (self.motion.surface.ground_height_from_terrain
                && self.get_position().y > self.motion.surface.ground_height + 0.01)
            || self.get_position().y > 0.5
    }

    /// C++ TransportContain::isExitBusy.
    pub fn is_transport_exit_busy(&self, frame: u32) -> bool {
        if self.transport_delay_exit_in_air() && self.is_above_terrain_for_exit() {
            return true;
        }
        frame < self.transit.passengers.frame_exit_not_busy
    }

    /// TransportContain-style vehicles that honor ExitDelay / DelayExitInAir.
    pub fn uses_transport_contain_exit_busy(&self) -> bool {
        if self.is_garrison_contain()
            || self.is_tunnel_network_style_container()
            || self.is_cave_style_container()
            || self.is_kind_of(KindOf::Structure)
        {
            return false;
        }
        self.can_contain()
            || self.is_humvee_style_container()
            || self.is_battle_bus_style_container()
            || self.is_troop_crawler_style_container()
            || self.is_combat_chinook_style_container()
            || self.is_listening_outpost_style_container()
            || self.is_technical_style_container()
            || self.transit.passengers.is_helix_transport
    }

    /// Retained transport capacity.  Capacity comes only from an authored
    /// Contain module or an explicit specialized host transport installation;
    /// never from an object's visual footprint.
    pub fn transport_capacity(&self) -> usize {
        if self.thing.template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::InternetHack
        {
            return self.transit.passengers.max_transport;
        }
        if self.is_kind_of(KindOf::Structure)
            && !self.is_kind_of(KindOf::PortableStructure)
        {
            return 0;
        }
        // C++ TransportContain::getContainMax (TransportContain.cpp:105-108)
        // is the authored Slots, independent of KindOf: the OverlordContain
        // BattleBunker rider is KINDOF_PORTABLE_STRUCTURE, not a VEHICLE.
        if self.is_kind_of(KindOf::PortableStructure)
            && self.thing.template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::Transport
        {
            return self.transit.passengers.max_transport;
        }
        let is_railed_transport =
            self.thing.template.docking.dock_kind == crate::game_logic::DockKind::RailedTransport;
        if !self.is_kind_of(KindOf::Vehicle)
            && !self.is_kind_of(KindOf::Aircraft)
            && !is_railed_transport
        {
            return 0;
        }
        // Railed transports must use their authored `Slots`; they do not gain
        // the generic vehicle footprint capacity when a custom object omitted
        // RailedTransportContain.
        if is_railed_transport {
            return self.transit.passengers.max_transport;
        }
        if self
            .thing
            .template
            .transport.contain_module
            .kind
            .is_mobile_container()
            || self.transit.passengers.is_helix_transport
            || self.transit.passengers.is_battle_bus_transport
            || self.transit.passengers.is_technical_transport
            || self.transit.passengers.is_combat_cycle_transport
            || self.transit.passengers.is_humvee_transport
            || self.transit.passengers.is_troop_crawler_transport
            || self.transit.passengers.is_combat_chinook_transport
            || self.transit.passengers.is_listening_outpost_transport
        {
            return self.transit.passengers.max_transport;
        }
        // Vehicle residual: a plain KINDOF_VEHICLE with no authored contain
        // module and no named installer keeps a minimal two-slot transport
        // floor (host MoveToAndEvacuate/Exit residual fixtures and late
        // bootstrap).  Authored zero-capacity modules above stay at 0.
        if self.is_kind_of(KindOf::Vehicle) {
            return self.transit.passengers.max_transport.max(2);
        }
        0
    }

    /// Current transport occupant count (vehicles only; structures use garrison).
    pub fn transport_count(&self) -> usize {
        if self.is_kind_of(KindOf::Structure) {
            0
        } else {
            self.transit.occupants.len()
        }
    }

    /// Current garrison/transport occupant count.
    pub fn garrison_count(&self) -> usize {
        self.contained_unit_ids().len()
    }

    pub fn set_contained_by(&mut self, container: Option<ObjectId>) {
        // Default enclosing=true matches C++ OpenContain::isEnclosingContainerFor.
        self.set_contained_by_enclosing(container, true);
    }

    /// C++ Object::onContainedBy / onRemovedFrom.
    /// Enter always sets UNSELECTABLE; MASKED only when the container encloses
    /// the occupant (Fire Base `IsEnclosingContainer=No` stays visible/targetable).
    /// Exit clears both.
    pub fn set_contained_by_enclosing(&mut self, container: Option<ObjectId>, enclosing: bool) {
        self.require_partition_owner(None);
        self.set_contained_by_enclosing_unattached(container, enclosing);
    }

    /// OpenContain::addOrRemoveObjFromWorld occurs before Object::onContainedBy
    /// / onRemovedFrom. Visible nonenclosing occupants keep their PartitionData.
    #[cfg(test)]
    pub(crate) fn set_contained_by_with_partition_owner(
        &mut self,
        container: Option<ObjectId>,
        enclosing: bool,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.require_partition_owner(Some(partition));
        let was_enclosed = self.transit.contained_by.is_some() && self.status.masked;
        if container.is_some() && enclosing {
            partition.unregister_object(self.id.0);
        } else if container.is_none() && was_enclosed {
            partition.attach_receiving_object(self);
        }
        self.set_contained_by_enclosing_unattached(container, enclosing);
    }

    /// ParkingPlaceBehavior is not OpenContain. Main retains a parking link
    /// in contained_by for command routing, but original parking never removes
    /// the aircraft's PartitionData. Keep the existing host status projection.
    pub(crate) fn set_parking_reference_with_partition_owner(
        &mut self,
        parking_place: Option<ObjectId>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.require_partition_owner(Some(partition));
        self.set_contained_by_enclosing_unattached(parking_place, true);
    }

    pub(crate) fn finish_containment_reference_with_partition_owner(
        &mut self,
        container: Option<ObjectId>,
        enclosing: bool,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.require_partition_owner(Some(partition));
        self.set_contained_by_enclosing_unattached(container, enclosing);
        self.handle_partition_cell_maintenance_with_partition_owner(partition);
    }

    fn set_contained_by_enclosing_unattached(
        &mut self,
        container: Option<ObjectId>,
        enclosing: bool,
    ) {
        if container.is_none() && self.veterancy.experience_sink == self.transit.contained_by {
            // C++ never unsinks the portable structure (it never leaves).
            // Infantry exiting the BattleBunker residual must not keep
            // forwarding later kills to a tank they no longer ride.
            self.set_experience_sink(None);
        }
        if container.is_some() {
            self.set_status_unselectable(true);
            self.set_status_masked(enclosing);
        } else {
            self.set_status_unselectable(false);
            self.set_status_masked(false);
        }
        self.transit.contained_by = container;

        // C++ OpenContain::onContaining setDrawableHidden(true) when enclosing.
        if enclosing {
            self.set_drawable_hidden(container.is_some());
        }
    }

    pub fn add_occupant(&mut self, unit_id: ObjectId) -> bool {
        if !self.can_contain() || !self.has_capacity_for(1) {
            return false;
        }
        self.add_occupant_to_local_roster(unit_id)
    }
    /// OpenContain::addToContainList is the physical push after admission;
    /// it does not repeat the earlier isValidContainerFor capacity check.
    pub(crate) fn push_railed_contained_rider(&mut self, unit_id: ObjectId) -> bool {
        if self.thing.template.transport.contain_module.kind != crate::game_logic::ContainModuleKind::RailedTransport {
            return false;
        }
        if let Some(building) = self.work.building_data.as_mut() {
            building.garrisoned_units.push(unit_id);
        } else {
            self.transit.occupants.push(unit_id);
        }
        true
    }

    /// Stage a mirror entry only when the caller will commit or roll back the
    /// session-owned CaveSystem/TunnelTracker admission in the same operation.
    pub(crate) fn add_shared_tracker_occupant(&mut self, unit_id: ObjectId) -> bool {
        if !self.can_contain()
            || !(self.is_cave_style_container() || self.is_tunnel_network_style_container())
        {
            return false;
        }
        self.add_occupant_to_local_roster(unit_id)
    }

    fn add_occupant_to_local_roster(&mut self, unit_id: ObjectId) -> bool {
        if let Some(building) = self.work.building_data.as_mut() {
            if building.garrisoned_units.contains(&unit_id) {
                return true;
            }
            building.garrisoned_units.push(unit_id);

            true
        } else {
            if self.transit.occupants.contains(&unit_id) {
                return true;
            }
            self.transit.occupants.push(unit_id);

            true
        }
    }

    /// Snapshot the roster when callbacks or mutations can change membership.
    /// Use [`Self::contained_unit_ids`] for read-only queries.
    pub fn contained_units(&self) -> Vec<ObjectId> {
        self.contained_unit_ids().to_vec()
    }

    /// C++ `ContainModule::getContainedItemsList` without copying.
    pub fn contained_unit_ids(&self) -> &[ObjectId] {
        if let Some(building) = &self.work.building_data {
            &building.garrisoned_units
        } else {
            &self.transit.occupants
        }
    }

    pub fn remove_occupant(
        &mut self,
        unit_id: ObjectId,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> bool {
        self.remove_occupant_with_partition_context(unit_id, ownership_events, None)
    }
    pub(crate) fn remove_occupant_with_partition_owner(
        &mut self,
        unit_id: ObjectId,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) -> bool {
        self.remove_occupant_with_partition_context(unit_id, ownership_events, Some(partition))
    }
    pub(in crate::game_logic) fn remove_occupant_with_partition_context(
        &mut self,
        unit_id: ObjectId,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) -> bool {
        let building_entry = self.work.building_data.as_ref()
            .is_some_and(|building| building.garrisoned_units.contains(&unit_id));
        let removed = self.unlink_occupant_with_partition_context(unit_id, partition.as_deref());
        if removed && building_entry
            && !self.is_tunnel_network_style_container() && !self.is_cave_style_container()
        {
            if let Some(building) = self.work.building_data.as_mut() {
                building.free_garrison_point_for(unit_id);
            }
            self.restore_garrison_original_team_if_empty_with_partition_context(
                ownership_events,
                partition,
            );
        }
        removed
    }

    /// OpenContain removes the roster entry before dispatching onRemoving.
    /// The receiving world owns station cleanup, bonus/HELD changes and team restoration.
    pub(crate) fn unlink_occupant_with_partition_context(
        &mut self,
        unit_id: ObjectId,
        partition: Option<&crate::game_logic::partition_manager::PartitionManager>,
    ) -> bool {
        self.require_partition_owner(partition);
        if let Some(building) = self.work.building_data.as_mut()
            && let Some(pos) = building
                .garrisoned_units
                .iter()
                .position(|&id| id == unit_id)
        {
            building.garrisoned_units.remove(pos);
            return true;
        }
        if let Some(pos) = self.transit.occupants.iter().position(|&id| id == unit_id) {
            self.transit.occupants.remove(pos);

            return true;
        }
        false
    }

    /// Begin containing an occupant (transport/garrison bookkeeping).
    pub fn enter_transport(&mut self, unit_id: ObjectId) -> bool {
        self.add_occupant(unit_id)
    }

    pub(crate) fn exit_transport_with_partition_owner(
        &mut self,
        unit_id: ObjectId,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) -> bool {
        self.exit_transport_with_partition_context(unit_id, ownership_events, Some(partition))
    }
    pub(in crate::game_logic) fn exit_transport_with_partition_context(
        &mut self,
        unit_id: ObjectId,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) -> bool {
        self.require_partition_owner(partition.as_deref());
        self.remove_occupant_with_partition_context(unit_id, ownership_events, partition)
    }
}
