use super::TheActionManager;
use super::helpers::{
    can_place_special_object_charge, controlling_player_index, has_module,
    is_object_shrouded_for_action, special_power_at_location_ok, special_power_source_ok,
};
use crate::ai::CommandSourceType;
use crate::common::{KindOf, ObjectStatusTypes, Relationship};
use crate::helpers::ThePartitionManager;
use crate::object::Object;
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::special_power_types::SpecialPowerType;

impl TheActionManager {
    /// Can `obj` execute a special power at a location.
    /// Matches C++ ActionManager::canDoSpecialPowerAtLocation.
    pub fn can_do_special_power_at_location(
        obj: &Object,
        loc: &crate::common::Coord3D,
        command_source: CommandSourceType,
        sp_template: &SpecialPowerTemplate,
        _object_in_way: Option<&Object>,
        _command_options: u32,
        check_source_requirements: bool,
    ) -> bool {
        // C++ ActionManager.cpp:1436-1554
        if !special_power_source_ok(obj, sp_template, check_source_requirements) {
            return false;
        }
        let _ = command_source;
        special_power_at_location_ok(
            sp_template.get_special_power_type(),
            loc,
            controlling_player_index(obj),
            false,
        )
    }

    /// Host-facing leftover of C++ `canDoSpecialPowerAtLocation` location
    /// gates (underwater + fully-shrouded + object-only). No leftover Object.
    ///
    /// `shroud_unknown_is_clear` matches live host: fail-open when leftover
    /// shroud grid is not initialized.
    pub fn can_do_special_power_at_location_for_player(
        power_type: SpecialPowerType,
        loc: &crate::common::Coord3D,
        player_index: crate::common::Int,
        shroud_unknown_is_clear: bool,
    ) -> bool {
        special_power_at_location_ok(power_type, loc, player_index, shroud_unknown_is_clear)
    }

    /// Can `obj` execute a special power on a target object.
    /// Matches C++ ActionManager::canDoSpecialPowerAtObject.
    pub fn can_do_special_power_at_object(
        obj: &Object,
        target: &Object,
        command_source: CommandSourceType,
        sp_template: &SpecialPowerTemplate,
        _command_options: u32,
        check_source_requirements: bool,
    ) -> bool {
        // C++ ActionManager.cpp:1558-1816
        if !special_power_source_ok(obj, sp_template, check_source_requirements) {
            return false;
        }

        if target.is_effectively_dead() {
            return false;
        }

        let relationship = obj.relationship_to(target);

        if is_object_shrouded_for_action(obj, target, command_source) {
            return false;
        }

        match sp_template.get_special_power_type() {
            SpecialPowerType::CashBounty => false,
            // C++: if relationship != ALLIES return TRUE (enemies and neutrals).
            SpecialPowerType::BattleshipBombardment => relationship != Relationship::Allies,
            SpecialPowerType::TankHunterTntAttack => {
                target.is_kind_of(KindOf::Structure)
                    || (target.is_kind_of(KindOf::Vehicle) && !target.is_kind_of(KindOf::Aircraft))
            }
            SpecialPowerType::BoobyTrap => {
                target.is_kind_of(KindOf::Structure)
                    && (relationship == Relationship::Neutral
                        || relationship == Relationship::Allies)
            }
            SpecialPowerType::MissileDefenderLaserGuidedMissiles => {
                target.is_kind_of(KindOf::Vehicle) && relationship == Relationship::Enemies
            }
            SpecialPowerType::HackerDisableBuilding => {
                if target.is_kind_of(KindOf::Structure) && relationship == Relationship::Enemies {
                    if !target.is_kind_of(KindOf::Capturable)
                        || target.is_kind_of(KindOf::RebuildHole)
                    {
                        return false;
                    }
                    return true;
                }
                false
            }
            SpecialPowerType::InfantryCaptureBuilding
            | SpecialPowerType::BlackLotusCaptureBuilding => {
                TheActionManager::can_capture_building(obj, target, command_source)
            }
            SpecialPowerType::BlackLotusDisableVehicleHack => {
                TheActionManager::can_disable_vehicle_via_hacking(
                    obj,
                    target,
                    command_source,
                    false,
                )
            }
            SpecialPowerType::BlackLotusStealCashHack => {
                TheActionManager::can_steal_cash_via_hacking(obj, target, command_source)
            }
            SpecialPowerType::CashHack => {
                if target.is_kind_of(KindOf::Structure) && relationship == Relationship::Enemies {
                    if !target.is_kind_of(KindOf::Capturable)
                        || target.is_kind_of(KindOf::RebuildHole)
                    {
                        return false;
                    }
                    if target.test_status(ObjectStatusTypes::UnderConstruction) {
                        return false;
                    }
                    return target.is_kind_of(KindOf::CashGenerator);
                }
                false
            }
            SpecialPowerType::DisguiseAsVehicle => {
                if target.is_kind_of(KindOf::Vehicle)
                    && !target.is_kind_of(KindOf::Aircraft)
                    && !target.is_kind_of(KindOf::Boat)
                    && !target.is_kind_of(KindOf::CliffJumper)
                {
                    return !has_module(target, "RailroadBehavior");
                }
                false
            }
            SpecialPowerType::Defector => {
                if target.is_kind_of(KindOf::Structure) {
                    return false;
                }
                if relationship == Relationship::Enemies {
                    return TheActionManager::can_make_object_defector(obj, target, command_source);
                }
                false
            }
            SpecialPowerType::DaisyCutter
            | SpecialPowerType::AirfDaisyCutter
            | SpecialPowerType::ParadropAmerica
            | SpecialPowerType::TankParadrop
            | SpecialPowerType::InfaParadropAmerica
            | SpecialPowerType::CarpetBomb
            | SpecialPowerType::ChinaCarpetBomb
            | SpecialPowerType::LeafletDrop
            | SpecialPowerType::EarlyLeafletDrop
            | SpecialPowerType::EarlyChinaCarpetBomb
            | SpecialPowerType::AirfCarpetBomb
            | SpecialPowerType::SuprCruiseMissile
            | SpecialPowerType::ClusterMines
            | SpecialPowerType::NukeClusterMines
            | SpecialPowerType::EmpPulse
            | SpecialPowerType::CrateDrop
            | SpecialPowerType::NapalmStrike
            | SpecialPowerType::TerrorCell
            | SpecialPowerType::Ambush
            | SpecialPowerType::NeutronMissile
            | SpecialPowerType::NukeNeutronMissile
            | SpecialPowerType::SupwNeutronMissile
            | SpecialPowerType::DetonateDirtyNuke
            | SpecialPowerType::BlackMarketNuke
            | SpecialPowerType::AnthraxBomb
            | SpecialPowerType::SpySatellite
            | SpecialPowerType::SpyDrone
            | SpecialPowerType::RadarVanScan
            | SpecialPowerType::ScudStorm
            | SpecialPowerType::A10ThunderboltStrike
            | SpecialPowerType::AirfA10ThunderboltStrike
            | SpecialPowerType::SpectreGunship
            | SpecialPowerType::AirfSpectreGunship
            | SpecialPowerType::ArtilleryBarrage
            | SpecialPowerType::Frenzy
            | SpecialPowerType::EarlyFrenzy
            | SpecialPowerType::RepairVehicles
            | SpecialPowerType::EarlyRepairVehicles
            | SpecialPowerType::GpsScrambler
            | SpecialPowerType::SlthGpsScrambler
            | SpecialPowerType::ParticleUplinkCannon
            | SpecialPowerType::ChangeBattlePlans
            | SpecialPowerType::CleanupArea
            | SpecialPowerType::LaunchBaikonurRocket
            | SpecialPowerType::SneakAttack => false,
            SpecialPowerType::RemoteCharges
            | SpecialPowerType::TimedCharges
            | SpecialPowerType::HelixNapalmBomb => {
                can_place_special_object_charge(obj, target, sp_template.get_special_power_type())
            }
            _ => false,
        }
    }

    /// Can `obj` execute a special power with no target.
    /// Matches C++ ActionManager::canDoSpecialPower.
    pub fn can_do_special_power(
        obj: &Object,
        sp_template: &SpecialPowerTemplate,
        _command_source: CommandSourceType,
        _command_options: u32,
        check_source_requirements: bool,
    ) -> bool {
        // C++ ActionManager.cpp:1820-1907 — module required, default FALSE.
        if !special_power_source_ok(obj, sp_template, check_source_requirements) {
            return false;
        }

        generals_sim::special_power::allows_no_target(sp_template.get_special_power_type())
    }

    /// Instance-bound form of C++ `ActionManager::canDoSpecialPowerAtLocation`
    /// (`ActionManager.cpp:1436`). The object facts come from `obj`, while the
    /// underwater, shroud, and map-extent queries are read from the terrain and
    /// partition manager owned by the same logic world; those location queries do
    /// not resolve the active world. This preserves the lazy query ordering of the
    /// original: `allows_location` invokes only the closures its power type
    /// needs. A missing partition manager means the shroud answer is
    /// unavailable, so shroud-restricted powers fail closed exactly as the
    /// legacy helper did when it could not acquire the global manager.
    pub fn can_do_special_power_at_location_in_world(
        obj: &Object,
        loc: &crate::common::Coord3D,
        _command_source: CommandSourceType,
        sp_template: &SpecialPowerTemplate,
        _object_in_way: Option<&Object>,
        _options: u32,
        check_source_requirements: bool,
        terrain: &crate::terrain::TerrainLogic,
        partition: Option<&crate::object::collide::partition_manager::PartitionManager>,
    ) -> bool {
        if !special_power_source_ok(obj, sp_template, check_source_requirements) {
            return false;
        }

        let player_index = controlling_player_index(obj);
        generals_sim::special_power::allows_location(
            sp_template.get_special_power_type(),
            || terrain.is_underwater(loc.x, loc.y, None, None),
            || {
                partition
                    .map(|partition| {
                        partition.get_shroud_status_for_player(player_index, loc)
                            == game_engine::common::system::radar::CellShroudStatus::Shrouded
                    })
                    .unwrap_or(true)
            },
            || {
                let extent = terrain.get_extent();
                loc.x >= extent.lo.x
                    && loc.x <= extent.hi.x
                    && loc.y >= extent.lo.y
                    && loc.y <= extent.hi.y
            },
        )
    }

    /// Can `obj` retarget an in-progress special power at `loc`
    /// (C++ ActionManager::canOverrideSpecialPowerDestination).
    pub fn can_override_special_power_destination(
        obj: &Object,
        loc: &crate::common::Coord3D,
        sp_type: SpecialPowerType,
        _command_source: CommandSourceType,
    ) -> bool {
        if obj
            .find_special_power_with_overridable_destination_active(sp_type)
            .is_none()
        {
            return false;
        }

        // C++: ThePartitionManager->getShroudStatusForPlayer(
        //          obj->getControllingPlayer()->getPlayerIndex(), loc)
        //      != CELLSHROUD_SHROUDED
        // Missing player is treated as an invalid index, which C++ maps to shrouded.
        let player_index = obj
            .with_controlling_player(|guard| guard.get_player_index())
            .or_else(|| {
                obj.get_controlling_player_id()
                    .map(|player_id| player_id as crate::common::Int)
            })
            .unwrap_or(-1);

        let Some(partition) = ThePartitionManager::get() else {
            return false;
        };
        partition.get_shroud_status_for_player(player_index, loc)
            != game_engine::common::system::radar::CellShroudStatus::Shrouded
    }
}
