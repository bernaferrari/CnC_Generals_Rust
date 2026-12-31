use super::*;
use generals_game_domain::command_options::SpecialPowerCommandOption as Options;

/// BattlePlanUpdate.cpp:252–263. Three buttons share one authored power.
/// Reject malformed selections instead of silently choosing a different plan.
pub(crate) fn battle_plan_from_options(bits: u32) -> Option<SpecialPowerType> {
    let choices = Options::from_bits_retain(bits)
        & (Options::OPTION_ONE | Options::OPTION_TWO | Options::OPTION_THREE);
    match choices {
        Options::OPTION_ONE => Some(SpecialPowerType::BattlePlanBombardment),
        Options::OPTION_TWO => Some(SpecialPowerType::BattlePlanHoldTheLine),
        Options::OPTION_THREE => Some(SpecialPowerType::BattlePlanSearchAndDestroy),
        _ => None,
    }
}

/// The retail power name alone does not specify all command targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonPower {
    Named(SpecialPowerType),
    BattlePlan(SpecialPowerType),
    PlantBoobyTrap,
}

impl ButtonPower {
    pub fn from_template(name: &str, options: u32) -> Option<Self> {
        if name.eq_ignore_ascii_case("SpecialAbilityChangeBattlePlans") {
            battle_plan_from_options(options).map(Self::BattlePlan)
        } else if name.eq_ignore_ascii_case("SpecialAbilityBoobyTrap") {
            Some(Self::PlantBoobyTrap)
        } else {
            special_power_type_from_template_name(name).map(Self::Named)
        }
    }

    pub fn ready_for(&self, logic: &GameLogic, source: ObjectId) -> bool {
        match self {
            Self::Named(power) | Self::BattlePlan(power) => {
                logic.is_special_power_ready_for(source, power)
            }
            Self::PlantBoobyTrap => {
                let Some(actor) = logic.host_object(source) else {
                    return false;
                };
                let Some(module) = actor
                    .get_template()
                    .powers
                    .special_power_modules
                    .iter()
                    .find(|m| {
                        m.special_power_template
                            .eq_ignore_ascii_case("SpecialAbilityBoobyTrap")
                    })
                else {
                    return false;
                };
                actor.is_alive()
                    && !actor.is_disabled()
                    && !actor.status.sold
                    && logic.object_may_plant_booby_trap(source)
                    && logic
                        .exact_special_power_module_readiness(source, module)
                        .is_some_and(|(ready, _)| ready)
                    && !logic.exact_special_power_module_in_use(source, module).0
            }
        }
    }

    /// Recheck the live owner at issue time. A retained button can outlive
    /// its caster, its last planted charge, or the targeted structure.
    #[cfg(feature = "game_client")]
    pub(crate) fn order(
        &self,
        logic: &GameLogic,
        source: ObjectId,
        button: &game_engine::common::ini::ini_command_button::CommandButton,
        target: PowerTarget,
    ) -> Option<CommandType> {
        use SpecialPowerType::{BurtonRemoteCharges, DemoKellRemoteCharges};
        if !self.ready_for(logic, source) {
            return None;
        }
        match self {
            Self::BattlePlan(plan) => {
                matches!(target, PowerTarget::None).then(|| CommandType::DoSpecialPower {
                    power_type: plan.clone(),
                    target,
                })
            }
            Self::PlantBoobyTrap => {
                let PowerTarget::Object(target_id) = target else {
                    return None;
                };
                let ability =
                    crate::game_logic::PendingSpecialAbility::PlantBoobyTrap { target_id };
                logic
                    .can_approach_for_ability(source, ability)
                    .then_some(CommandType::PlantBoobyTrap { target_id })
            }
            // SpecialAbilityUpdate.cpp:1520–1539. Detonation and planting
            // share a module. A zero cooldown alone cannot authorize detonation.
            Self::Named(power @ (BurtonRemoteCharges | DemoKellRemoteCharges))
                if !button.options.contextual_animates =>
            {
                let module = logic
                    .host_object(source)?
                    .get_template()
                    .special_power_module_for_command(power)?;
                let (_, empty) = logic.exact_special_power_module_in_use(source, module);
                (!empty && matches!(target, PowerTarget::None))
                    .then_some(CommandType::DetonateRemoteDemoCharges)
            }
            Self::Named(power) => Some(CommandType::DoSpecialPowerWithMetadata {
                power_type: power.clone(),
                special_power_name: button.special_power_template.clone()?,
                command_button_name: button.name.clone(),
                options_bits: button.options_bits,
                source_object_id: source.0,
                target,
            }),
        }
    }
}

/// CommandSet INI matrix / context-sensitive ControlBar.cpp.
pub fn command_type_from_button_name(name: &str) -> Option<CommandType> {
    let n = name.trim();
    if n.is_empty() {
        return None;
    }
    let lower: String = n
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    // Drop optional "command" prefix.
    let key = lower.strip_prefix("command").unwrap_or(lower.as_str());

    match key {
        "stop" => Some(CommandType::Stop),
        "scatter" => Some(CommandType::Scatter),
        "tighten" | "tightentoposition" | "gatherclick" => Some(CommandType::TightenToPosition {
            destination: glam::Vec3::ZERO,
        }),
        "attackteam" => Some(CommandType::AttackTeam {
            team: 0,
            max_shots: -1,
        }),
        "overridespecialpowerdestination" | "overridespdest" => {
            Some(CommandType::OverrideSpecialPowerDestination {
                location: glam::Vec3::ZERO,
            })
        }
        "setweaponsetflag" | "weaponsetflag" => Some(CommandType::SetWeaponSetFlag {
            flag: 0,
            enabled: true,
        }),
        "followwaypointpath" | "followwaypoints" => Some(CommandType::FollowWaypointPath {
            waypoints: Vec::new(),
            exact: false,
            as_team: false,
        }),
        "followwaypointpathexact" => Some(CommandType::FollowWaypointPath {
            waypoints: Vec::new(),
            exact: true,
            as_team: false,
        }),
        "followwaypointpathasteam" | "followwaypointsasteam" => {
            Some(CommandType::FollowWaypointPath {
                waypoints: Vec::new(),
                exact: false,
                as_team: true,
            })
        }
        "followwaypointpathasteamexact" => Some(CommandType::FollowWaypointPath {
            waypoints: Vec::new(),
            exact: true,
            as_team: true,
        }),
        "attackfollowwaypointpath" | "attackfollowwaypoints" => {
            Some(CommandType::AttackFollowWaypointPath {
                waypoints: Vec::new(),
                exact: false,
                as_team: false,
            })
        }
        "attackfollowwaypointpathasteam" => Some(CommandType::AttackFollowWaypointPath {
            waypoints: Vec::new(),
            exact: false,
            as_team: true,
        }),
        "attackfollowwaypointpathexact" => Some(CommandType::AttackFollowWaypointPath {
            waypoints: Vec::new(),
            exact: true,
            as_team: false,
        }),
        "surrender" => Some(CommandType::Surrender { surrendered: true }),
        "unsurrender" => Some(CommandType::Surrender { surrendered: false }),
        "docommandbutton" => Some(CommandType::DoCommandButton {
            button: String::new(),
        }),
        "executerailedtransport" | "railedtransport" => Some(CommandType::ExecuteRailedTransport),
        "deploy" => Some(CommandType::Deploy),
        "returntobase" => Some(CommandType::ReturnToBase),
        "cheer" | "allcheer" | "groupcheer" => Some(CommandType::Cheer),
        "createformation" | "formation" => Some(CommandType::CreateFormation),
        "viewcommandcenter" | "centerbase" => Some(CommandType::ViewCommandCenter),
        "viewlastradarevent" | "gotoradarevent" => Some(CommandType::ViewLastRadarEvent),
        "placebeacon" | "beacon" => Some(CommandType::PlaceBeacon {
            location: glam::Vec3::ZERO, // filled by map click
            text: String::new(),
        }),
        "removebeacon" | "deletebeacon" | "beacondelete" => Some(CommandType::RemoveBeacon),
        "setbeacontext" | "beacontext" | "clearbeacontext" => Some(CommandType::SetBeaconText {
            text: String::new(),
        }),
        "selfdestruct" | "surrenderobserver" => Some(CommandType::SelfDestruct {
            transfer_to_ally: true,
        }),
        "enableretaliation" | "retaliationmode" => Some(CommandType::EnableRetaliationMode {
            player_index: 0,
            enabled: true,
        }),
        "attackmove" | "attackmoveto" => Some(CommandType::AttackMoveTo {
            destination: glam::Vec3::ZERO, // filled by dispatch from cursor/world,
            max_shots: -1,
        }),
        "setrallypoint" => Some(CommandType::SetRallyPoint {
            location: glam::Vec3::ZERO, // filled by dispatch
        }),
        "guard" | "guardarea" | "guardposition" => Some(CommandType::Guard {
            target: GuardTarget::Position(glam::Vec3::ZERO),
            mode: crate::game_logic::GuardMode::Normal,
        }),
        "guardwithoutpursuit" | "guard_without_pursuit" => Some(CommandType::Guard {
            target: GuardTarget::Position(glam::Vec3::ZERO),
            mode: crate::game_logic::GuardMode::WithoutPursuit,
        }),
        "guardflying" | "guardflyingunits" | "guardflyingunitsonly" | "guard_flying_units_only" => {
            Some(CommandType::Guard {
                target: GuardTarget::Position(glam::Vec3::ZERO),
                mode: crate::game_logic::GuardMode::FlyingUnitsOnly,
            })
        }
        "patrol" | "hunt" => Some(CommandType::Patrol),
        "attackposition" => Some(CommandType::AttackPosition {
            location: Some(glam::Vec3::ZERO),
            max_shots: -1,
        }),
        "attackself" | "attackownposition" => Some(CommandType::AttackPosition {
            location: None,
            max_shots: -1,
        }),
        "attitudesleep" | "sleep" | "holdfire" => Some(CommandType::AttitudeSleep),
        "attitudepassive" | "passive" | "defend" => Some(CommandType::AttitudePassive),
        "attitudenormal" | "normal" | "normalstance" => Some(CommandType::AttitudeNormal),
        "attitudeaggressive" | "aggressive" | "attackmoveaggression" => {
            Some(CommandType::AttitudeAggressive)
        }
        "evacuate" | "structureexit" => Some(CommandType::Evacuate),
        "movetoandevacuate" | "moveevacuate" => Some(CommandType::MoveToAndEvacuate {
            destination: glam::Vec3::ZERO,
            and_exit: false,
        }),
        "movetoandevacuateandexit" | "moveevacuateexit" => Some(CommandType::MoveToAndEvacuate {
            destination: glam::Vec3::ZERO,
            and_exit: true,
        }),
        "repair" => Some(CommandType::Repair {
            target_id: ObjectId(0),
        }),
        "exit" => Some(CommandType::Exit),
        "sell" => Some(CommandType::Sell {
            object_id: crate::game_logic::ObjectId(0), // filled by dispatch
        }),
        // GeneralsExperience science purchase (name filled by UI/hotkey).
        "purchasescience" | "buyscience" => Some(CommandType::PurchaseScience {
            science_name: String::new(),
        }),
        "switchweapons" | "switchweapon" | "toggleweapon" => {
            Some(CommandType::SwitchWeapons { slot: 0 })
        }
        "combatdrop" | "rappell" | "rappel" => Some(CommandType::CombatDrop {
            target: crate::command_system::DropTarget::Location(glam::Vec3::ZERO),
        }),
        "hackinternet" | "internet" | "starthacking"
        // Retail GameData.ini:4099 Command_ChinaInfantryHackerInternetHack
        // (Command = HACK_INTERNET).
        | "chinainfantryhackerinternethack" => Some(CommandType::HackInternet),
        "resumeconstruction" | "resume" => Some(CommandType::ResumeConstruction {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "returnsupplies" | "returncargo" | "forcesupplyreturn" => Some(CommandType::ReturnSupplies),
        // Retail GameData.ini:4274 Command_AmbulanceCleanupArea (Command =
        // SPECIAL_POWER, SpecialPower = SpecialAbilityAmbulanceCleanupArea).
        "cleanuparea" | "detox" | "clearhazards" | "ambulancecleanuparea" => {
            Some(CommandType::DoSpecialPower {
                power_type: SpecialPowerType::CleanupArea,
                target: PowerTarget::None,
            })
        }
        "clearmines" | "disarmmines" => Some(CommandType::ClearMines),
        "setmineclearingdetail" | "mineclearingdetail" | "mineclearing" => {
            Some(CommandType::SetMineClearingDetail { enabled: true })
        }
        "clearmineclearingdetail" | "nomineclearing" => {
            Some(CommandType::SetMineClearingDetail { enabled: false })
        }
        "goprone" | "prone" | "hitthedirt" => Some(CommandType::GoProne),
        "setweaponlock" | "weaponlock" | "lockweapon" => Some(CommandType::SetWeaponLock {
            slot: 1,      // default secondary lock residual
            lock_type: 2, // permanent
        }),
        "releaseweaponlock" | "unlockweapon" => {
            Some(CommandType::ReleaseWeaponLock { lock_type: 2 })
        }
        "setemoticon" | "emoticon" => Some(CommandType::SetEmoticon {
            name: "Emoticon_Smile".into(),
            duration_frames: 90, // 3s @ 30Hz
        }),
        "attackarea" => Some(CommandType::AttackArea {
            center: glam::Vec3::ZERO,
            radius: 150.0,
            polygon_name: None,
        }),
        // Generic ControlBar SW button residual — power type resolved at arm time.
        "specialpower" | "dospecialpower" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ParticleCannon, // placeholder; engine resolves
            target: PowerTarget::None,
        }),
        // USA Strategy Center battle plans (immediate, no map click).
        "initiatebattleplanbombardment" | "battleplanbombardment" => {
            Some(CommandType::DoSpecialPower {
                power_type: SpecialPowerType::BattlePlanBombardment,
                target: PowerTarget::None,
            })
        }
        "initiatebattleplanholdtheline" | "battleplanholdtheline" => {
            Some(CommandType::DoSpecialPower {
                power_type: SpecialPowerType::BattlePlanHoldTheLine,
                target: PowerTarget::None,
            })
        }
        "initiatebattleplansearchanddestroy" | "battleplansearchanddestroy" => {
            Some(CommandType::DoSpecialPower {
                power_type: SpecialPowerType::BattlePlanSearchAndDestroy,
                target: PowerTarget::None,
            })
        }
        // Named superweapon / intel residual button names (map-click arm).
        "spysatellitescan" | "spysatellite" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::None,
        }),
        "ciaintelligence" | "ciaintel" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CiaIntelligence,
            target: PowerTarget::None,
        }),
        "spydrone" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpyDrone,
            target: PowerTarget::None,
        }),
        "particlecannon" | "fireparticlecannon" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ParticleCannon,
            target: PowerTarget::None,
        }),
        "nuclearmissile" | "launchnuclearmissile" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::NuclearMissile,
            target: PowerTarget::None,
        }),
        "scudstorm" | "launchesudstorm" | "launchscudstorm" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ScudStorm,
            target: PowerTarget::None,
        }),
        "carpetbomb" | "chinacarpetbomb" | "americacarpetbomb" => {
            Some(CommandType::DoSpecialPower {
                power_type: SpecialPowerType::CarpetBomb,
                target: PowerTarget::None,
            })
        }
        "artillerybarrage" | "artillery" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Artillery,
            target: PowerTarget::None,
        }),
        "emergencyrepair" | "repairvehicles" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::EmergencyRepair,
            target: PowerTarget::None,
        }),
        "airstrike" | "spectreairstrike" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Airstrike,
            target: PowerTarget::None,
        }),
        "ambush" | "rebelambush" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Ambush,
            target: PowerTarget::None,
        }),
        "sneakattack" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SneakAttack,
            target: PowerTarget::None,
        }),
        "leafletdrop" | "leaflet" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::LeafletDrop,
            target: PowerTarget::None,
        }),
        "gpsscrambler" | "gps" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::GpsScrambler,
            target: PowerTarget::None,
        }),
        "spectregunship" | "spectre" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpectreGunship,
            target: PowerTarget::None,
        }),
        "anthraxbomb" | "anthrax" => Some(CommandType::DoSpecialPower {
            power_type: SpecialPowerType::AnthraxBomb,
            target: PowerTarget::None,
        }),
        "cancelupgrade" => Some(CommandType::CancelUpgrade {
            upgrade_name: String::new(),
        }),
        "cancelunit" | "cancelunitcreate" => Some(CommandType::CancelUnitCreate {
            template_name: String::new(),
        }),
        "cancelconstruction" => Some(CommandType::DozerCancelConstruct {
            object_id: crate::game_logic::ObjectId(0),
        }),
        // Unit special-ability (target filled by map click).
        "hijack" | "hijackvehicle" => Some(CommandType::Hijack {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "sabotage" | "sabotagebuilding" => Some(CommandType::Sabotage {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "capturebuilding"
        | "rangercapturebuilding"
        | "redguardcapturebuilding"
        | "rebelcapturebuilding"
        | "blacklotuscapturebuilding" => Some(CommandType::CaptureBuilding {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "snipevehicle" | "jarmenkellsnipe" | "snipe" => Some(CommandType::SnipeVehicle {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "planttimeddemocharge" | "timeddemocharge" | "planttimedcharge" => {
            Some(CommandType::PlantTimedDemoCharge {
                target_id: crate::game_logic::ObjectId(0),
            })
        }
        "plantremotedemocharge" | "remotedemocharge" | "plantremotecharge" => {
            Some(CommandType::PlantRemoteDemoCharge {
                target_id: crate::game_logic::ObjectId(0),
            })
        }
        "detonateremotedemocharges" | "detonateremotecharges" => {
            Some(CommandType::DetonateRemoteDemoCharges)
        }
        "stealcashhack" | "blacklotusstealcash" => Some(CommandType::StealCashHack {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "disablevehiclehack" | "blacklotusdisablevehicle" => {
            Some(CommandType::DisableVehicleHack {
                target_id: crate::game_logic::ObjectId(0),
            })
        }
        "hackerdisablebuilding" | "disablebuilding" => Some(CommandType::HackerDisableBuilding {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "disguiseasvehicle" | "disguise" => Some(CommandType::DisguiseAsVehicle {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "plantboobytrap" | "boobytrap" => Some(CommandType::PlantBoobyTrap {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "converttocarbomb" | "carbomb" => Some(CommandType::ConvertToCarbomb {
            target_id: crate::game_logic::ObjectId(0),
        }),
        "demotertiarysuicide" | "suicidebomb" | "tertiarysuicide" => {
            Some(CommandType::DemoTertiarySuicide)
        }
        "toggleovercharge" | "overcharge" => Some(CommandType::ToggleOvercharge),
        _ => {
            // Command_UpgradeAmericaX / Command_Upgrade_GLA… → Upgrade_AmericaX
            if let Some(rest) = key.strip_prefix("upgrade") {
                if rest.is_empty() {
                    return None;
                }
                // Rebuild from original casing after Command_/Upgrade prefix.
                let stripped = n
                    .trim()
                    .trim_start_matches("Command_")
                    .trim_start_matches("command_")
                    .trim_start_matches("Command")
                    .trim_start_matches("command");
                let body = stripped
                    .strip_prefix("Upgrade_")
                    .or_else(|| stripped.strip_prefix("Upgrade"))
                    .or_else(|| stripped.strip_prefix("upgrade_"))
                    .or_else(|| stripped.strip_prefix("upgrade"))
                    .unwrap_or(rest)
                    .trim_start_matches('_');
                let upgrade_name = format!("Upgrade_{body}");
                Some(CommandType::QueueUpgrade { upgrade_name })
            } else {
                None
            }
        }
    }
}
