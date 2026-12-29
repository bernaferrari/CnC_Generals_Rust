//! Authored aircraft deck, deploy-style AI, auto-acquire, slave drone,
//! internet-hack, and wave-guide audio module metadata.

use super::parsing::{
    parse_bool, parse_duration_frames_prefix, parse_optional_attr,
    parse_stripped_duration_frames_prefix, parse_stripped_real, parse_stripped_unsigned_prefix,
    parse_trimmed, trimmed_nonempty,
};
use super::*;

/// Retain the source-authored `ParkingPlaceBehaviorModuleData` needed by the
/// host aircraft return/landing path.
pub(super) fn apply_authored_parking_place_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::ParkingPlaceMetadata;

    // `getPP` and ActionManager walk behavior modules in declaration order and
    // use the first ParkingPlace interface.
    let Some(module) = definition.behavior_modules.iter().find(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("ParkingPlaceBehavior")
    }) else {
        template.docking.parking_place = None;
        return;
    };

    let parse = || -> Option<ParkingPlaceMetadata> {
        // C++ module-data constructor defaults; an explicitly malformed field
        // invalidates the whole behavior so landing fails closed.
        let metadata = ParkingPlaceMetadata {
            num_rows: parse_optional_attr(module, "NumRows", parse_trimmed, 0)?,
            num_cols: parse_optional_attr(module, "NumCols", parse_trimmed, 0)?,
            approach_height: parse_optional_attr(module, "ApproachHeight", parse_trimmed, 0.0)?,
            landing_deck_height_offset: parse_optional_attr(
                module,
                "LandingDeckHeightOffset",
                parse_trimmed,
                0.0,
            )?,
            has_runways: parse_optional_attr(module, "HasRunways", parse_bool, false)?,
            park_in_hangars: parse_optional_attr(module, "ParkInHangars", parse_bool, false)?,
            heal_amount_per_second: parse_optional_attr(
                module,
                "HealAmountPerSecond",
                parse_trimmed,
                0.0,
            )?,
        };
        metadata.is_well_formed().then_some(metadata)
    };

    template.docking.parking_place = parse();
}

/// Retain source-authored `FlightDeckBehaviorModuleData`.
pub(super) fn apply_authored_flight_deck_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::FlightDeckMetadata;

    let Some(module) = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("FlightDeckBehavior"))
    else {
        template.docking.flight_deck = None;
        return;
    };

    let parse = || -> Option<FlightDeckMetadata> {
        let dur = |key: &str| parse_optional_attr(module, key, parse_duration_frames_prefix, 0);
        let payload_template = module
            .attribute("PayloadTemplate")
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        let catapult_system = [
            module
                .attribute("Runway1CatapultSystem")
                .and_then(trimmed_nonempty),
            module
                .attribute("Runway2CatapultSystem")
                .and_then(trimmed_nonempty),
        ];
        let metadata = FlightDeckMetadata {
            payload_template,
            num_rows: parse_optional_attr(module, "NumSpacesPerRunway", parse_trimmed, 0)?,
            num_cols: parse_optional_attr(module, "NumRunways", parse_trimmed, 0)?,
            approach_height: parse_optional_attr(module, "ApproachHeight", parse_trimmed, 0.0)?,
            landing_deck_height_offset: parse_optional_attr(
                module,
                "LandingDeckHeightOffset",
                parse_trimmed,
                0.0,
            )?,
            heal_amount_per_second: parse_optional_attr(
                module,
                "HealAmountPerSecond",
                parse_trimmed,
                0.0,
            )?,
            cleanup_frames: dur("ParkingCleanupPeriod")?,
            human_follow_frames: dur("HumanFollowPeriod")?,
            replacement_frames: dur("ReplacementDelay")?,
            dock_animation_frames: dur("DockAnimationDelay")?,
            launch_wave_frames: dur("LaunchWaveDelay")?,
            launch_ramp_frames: dur("LaunchRampDelay")?,
            lower_ramp_frames: dur("LowerRampDelay")?,
            catapult_fire_frames: dur("CatapultFireDelay")?,
            catapult_system,
        };
        metadata.is_well_formed().then_some(metadata)
    };

    template.docking.flight_deck = parse();
}

/// Retain one exact C++ `DeployStyleAIUpdateModuleData` record from Object INI.
pub(super) fn apply_authored_deploy_style_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::DeployStyleMetadata;

    let mut deploy_modules = definition.behavior_modules.iter().filter(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("DeployStyleAIUpdate")
    });
    let Some(module) = deploy_modules.next() else {
        template.ai.deploy_style_metadata = None;
        return;
    };

    // `Object::getAI` exposes one active AI update; reject duplicate modules.
    if deploy_modules.next().is_some() {
        template.ai.deploy_style_metadata = None;
        return;
    }

    let parse = || -> Option<DeployStyleMetadata> {
        Some(DeployStyleMetadata {
            pack_time_frames: parse_optional_attr(
                module,
                "PackTime",
                parse_duration_frames_prefix,
                0,
            )?,
            unpack_time_frames: parse_optional_attr(
                module,
                "UnpackTime",
                parse_duration_frames_prefix,
                0,
            )?,
            reset_turret_before_packing: parse_optional_attr(
                module,
                "ResetTurretBeforePacking",
                parse_bool,
                false,
            )?,
            turrets_function_only_when_deployed: parse_optional_attr(
                module,
                "TurretsFunctionOnlyWhenDeployed",
                parse_bool,
                false,
            )?,
            turrets_must_center_before_packing: parse_optional_attr(
                module,
                "TurretsMustCenterBeforePacking",
                parse_bool,
                false,
            )?,
            manual_deploy_animations: parse_optional_attr(
                module,
                "ManualDeployAnimations",
                parse_bool,
                false,
            )?,
        })
    };

    template.ai.deploy_style_metadata = parse();
}

/// C++ `AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle` / `m_forbidPlayerCommands`.
pub(super) fn apply_authored_auto_acquire_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    let is_ai_update = |class_name: &str| {
        class_name.eq_ignore_ascii_case("AIUpdateInterface")
            || class_name.eq_ignore_ascii_case("AIUpdate")
            || class_name.to_ascii_lowercase().ends_with("aiupdate")
    };
    let mut bits = 0u32;
    let mut forbid = false;
    let mut mood_attack_check_rate = crate::game_logic::object::default_mood_attack_check_rate();
    let mut found = false;
    for module in &definition.behavior_modules {
        if !is_ai_update(&module.class_name) {
            continue;
        }
        found = true;
        mood_attack_check_rate = module
            .attribute("MoodAttackCheckRate")
            .and_then(|value| {
                game_engine::common::ini::ini::INI::parse_duration_unsigned_int(value).ok()
            })
            .unwrap_or(crate::game_logic::object::default_mood_attack_check_rate());
        if let Some(text) = module.attribute("AutoAcquireEnemiesWhenIdle") {
            bits |= crate::game_logic::object::parse_auto_acquire_idle_bits(text);
        }
        if module
            .attribute("ForbidPlayerCommands")
            .and_then(parse_bool)
            == Some(true)
        {
            forbid = true;
        }
    }
    if found {
        template.ai.auto_acquire_enemies_when_idle = bits;
        template.ai.forbid_player_commands = forbid;
        template.ai.mood_attack_check_rate = mood_attack_check_rate;
    }
}

/// C++ WaveGuideUpdateModuleData defaults frequency to 0 and parses it as an
/// unrestricted integer. Preserve authored 0 and 100 verbatim.
pub(super) fn apply_authored_wave_guide_audio_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    template.audio.wave_guide_audio = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("WaveGuideUpdate"))
        .and_then(|module| {
            let frequency =
                parse_optional_attr(module, "RandomSplashSoundFrequency", parse_trimmed, 0)?;
            Some(crate::game_logic::host_wave_guide::WaveGuideAudioMetadata {
                looping_sound: module
                    .attribute("LoopingSound")
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                random_splash_sound: module
                    .attribute("RandomSplashSound")
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                random_splash_sound_frequency: frequency,
            })
        });
}

/// Retain one exact `HackInternetAIUpdate` behavior from Object INI.
pub(super) fn apply_authored_hack_internet_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::HackInternetAIUpdateMetadata;

    let modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("HackInternetAIUpdate")
        })
        .collect();
    let [module] = modules.as_slice() else {
        template.powers.hack_internet_ai_update = None;
        return;
    };

    let parse = || -> Option<HackInternetAIUpdateMetadata> {
        let dur =
            |key: &str| parse_optional_attr(module, key, parse_stripped_duration_frames_prefix, 0);
        let uint = |key: &str| parse_optional_attr(module, key, parse_stripped_unsigned_prefix, 0);
        Some(HackInternetAIUpdateMetadata {
            unpack_time_frames: dur("UnpackTime")?,
            pack_time_frames: dur("PackTime")?,
            cash_update_delay_frames: dur("CashUpdateDelay")?,
            cash_update_delay_fast_frames: dur("CashUpdateDelayFast")?,
            regular_cash_amount: uint("RegularCashAmount")?,
            veteran_cash_amount: uint("VeteranCashAmount")?,
            elite_cash_amount: uint("EliteCashAmount")?,
            heroic_cash_amount: uint("HeroicCashAmount")?,
            // C++ stores this as `UnsignedInt`; retain exact syntax before adapting to f32.
            xp_per_cash_update: uint("XpPerCashUpdate")? as f32,
            pack_unpack_variation_factor: parse_optional_attr(
                module,
                "PackUnpackVariationFactor",
                parse_stripped_real,
                0.0,
            )?,
        })
    };
    template.powers.hack_internet_ai_update = parse();
}

/// Retain one exact `SlavedUpdate` module from Object INI.
pub(super) fn apply_authored_slaved_update_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::host_slave_drones::SlavedUpdateMetadata;
    let mut modules = definition
        .behavior_modules
        .iter()
        .filter(|m| m.class_name.eq_ignore_ascii_case("SlavedUpdate"));
    template.ai.slaved_update_metadata = (|| {
        let module = modules.next()?;
        if modules.next().is_some() {
            return None;
        }
        let real = |key: &str| -> Option<f32> {
            let value = module.attribute(key).unwrap_or("0").parse::<f32>().ok()?;
            value.is_finite().then_some(value)
        };
        let int = |key: &str| module.attribute(key).unwrap_or("0").parse::<i32>().ok();
        let duration = |key: &str| -> Option<i32> {
            let value = module.attribute(key).unwrap_or("0");
            let msecs = game_engine::common::ini::INI::parse_unsigned_int(value).ok()?;
            let frames =
                game_engine::common::system::game_common::convert_duration_from_msecs_to_frames(
                    msecs as f32,
                )
                .ceil();
            i32::try_from(frames as u32).ok()
        };
        let data = SlavedUpdateMetadata {
            guard_max_range: int("GuardMaxRange")? as f32,
            guard_wander_range: int("GuardWanderRange")? as f32,
            attack_range: int("AttackRange")? as f32,
            attack_wander_range: int("AttackWanderRange")? as f32,
            scout_range: int("ScoutRange")? as f32,
            scout_wander_range: int("ScoutWanderRange")? as f32,
            range_bonus_distance: int("DistToTargetToGrantRangeBonus")? as f32,
            repair_range: int("RepairRange")? as f32,
            repair_min_altitude: real("RepairMinAltitude")?,
            repair_max_altitude: real("RepairMaxAltitude")?,
            repair_rate: real("RepairRatePerSecond")?,
            // SlavedUpdate.h:88: this is the authored integer percentage token.
            repair_priority_percent: int("RepairWhenBelowHealth%")?,
            min_ready_frames: duration("RepairMinReadyTime")?,
            max_ready_frames: duration("RepairMaxReadyTime")?,
            min_weld_frames: duration("RepairMinWeldTime")?,
            max_weld_frames: duration("RepairMaxWeldTime")?,
            welding_system: module.attribute("RepairWeldingSys").unwrap_or("").into(),
            welding_bone: module.attribute("RepairWeldingFXBone").unwrap_or("").into(),
            stay_on_master_layer: match module
                .attribute("StayOnSameLayerAsMaster")
                .unwrap_or("No")
                .to_ascii_lowercase()
                .as_str()
            {
                "yes" => true,
                "no" => false,
                _ => return None,
            },
        };
        (data.min_ready_frames <= data.max_ready_frames
            && data.min_weld_frames <= data.max_weld_frames
            && data.repair_min_altitude <= data.repair_max_altitude)
            .then_some(data)
    })();
}
