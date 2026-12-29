//! Authored Object INI behavior metadata applied to host templates.
//!
//! Core `ThingTemplate` fields (KindOf capabilities, stealth, physics,
//! geometry, and create-time WeaponSet policy) live here; specialized behavior
//! families live in cohesive submodules under `metadata/`.

use super::*;

mod aircraft_and_ai;
mod containment;
mod death_and_pilot;
mod parsing;
mod production_and_power;
mod special_powers;

#[cfg(test)]
#[path = "contain_exit_mood_tests.rs"]
mod contain_exit_mood_tests;

#[cfg(test)]
#[path = "parachute_metadata_tests.rs"]
mod parachute_metadata_tests;

#[cfg(test)]
mod tests;

impl GameLogic {
    /// Apply the gameplay-relevant Object INI KindOf capabilities which are
    /// safe to enrich on an existing hand-authored host template.  Starter
    /// templates retain their bespoke Rust behavior, but they must not erase
    /// exact C++ targetability, collector, or projectile identity from the
    /// retail definition that describes that same object.
    pub(super) fn apply_authored_semantic_kind_bits(template: &mut ThingTemplate, kind_of: &str) {
        let has_kind = |token: &str| parsing::has_kind_token(kind_of, token);
        // Every KindOf.h token the host capability set names maps directly;
        // the branches below cover only tokens outside that table or with
        // extra admission effects.
        for token in parsing::tokenize_kind_of(kind_of) {
            if let Some(kind) = KindOf::from_ini_token(token) {
                template.add_kind_of(kind);
            }
        }
        // KindOf.h gives these independent bits. Placement checks IMMOBILE,
        // while building interactions require STRUCTURE, even for static props.
        if has_kind("immobile") {
            template.add_kind_of(KindOf::Immobile);
        }
        if has_kind("structure") {
            template
                .add_kind_of(KindOf::Structure)
                .add_kind_of(KindOf::Attackable);
        }
        // AIPathfind.cpp:9368-9380 reads the authored bit. The host's
        // from_ini_token subset does not include this KindOf.h entry.
        if has_kind("attack_needs_line_of_sight") {
            template.add_kind_of(KindOf::AttackNeedsLineOfSight);
        }
        // C++ KINDOF_HERO (KindOf.h): hero rules and the presentation bit read
        // the authored token.
        if has_kind("hero") {
            template.add_kind_of(KindOf::Hero);
        }
        if has_kind("dozer") {
            template.add_kind_of(KindOf::Dozer);
        }
        if has_kind("harvester") {
            template.add_kind_of(KindOf::Harvester);
        }
        // ActionManager uses these exact authored KindOf bits for service
        // target validation rather than BuildingType or template-name conventions.
        if has_kind("repair_pad") {
            template.add_kind_of(KindOf::RepairPad);
        }
        if has_kind("heal_pad") {
            template.add_kind_of(KindOf::HealPad);
        }
        // `InternetHackContain` accepts C++ `MONEY_HACKER`, not generic infantry.
        if has_kind("money_hacker") {
            template.add_kind_of(KindOf::MoneyHacker);
        }
        // C++ SupplyDock/SupplyPile authority remains distinct from Resource/Harvestable.
        if has_kind("supply_source") {
            template.add_kind_of(KindOf::SupplySource);
        }
        if has_kind("cannot_build_near_supplies") {
            template.add_kind_of(KindOf::CannotBuildNearSupplies);
        }
        if has_kind("unattackable") {
            template.add_kind_of(KindOf::Unattackable);
        }
        // Preserve the authored C++ WeaponSet victim categories.
        if has_kind("mine") {
            template.add_kind_of(KindOf::Mine);
        }
        if has_kind("demotrap") {
            template.add_kind_of(KindOf::DemoTrap);
        }
        if has_kind("small_missile") {
            template.add_kind_of(KindOf::SmallMissile);
        }
        if has_kind("ballistic_missile") {
            template.add_kind_of(KindOf::BallisticMissile);
        }
        // C++ treats every small/ballistic missile as a projectile too.
        if has_kind("projectile") || has_kind("small_missile") || has_kind("ballistic_missile") {
            template.add_kind_of(KindOf::Projectile);
        }
        if has_kind("parachute") {
            template.add_kind_of(KindOf::Parachute);
        }
        if has_kind("parachutable") {
            template.add_kind_of(KindOf::Parachutable);
        }
        if has_kind("disguiser") {
            template.add_kind_of(KindOf::Disguiser);
        }
        if has_kind("crate") {
            template.add_kind_of(KindOf::Crate);
        }
        if has_kind("ignores_select_all") {
            template.add_kind_of(KindOf::IgnoresSelectAll);
        }
        if has_kind("salvager") {
            template.add_kind_of(KindOf::Salvager);
        }
        if has_kind("immune_to_capture") {
            template.add_kind_of(KindOf::ImmuneToCapture);
            template.capture.immune_to_capture = true;
        }
        if has_kind("landmark_bridge") {
            template.add_kind_of(KindOf::LandmarkBridge);
            template.add_kind_of(KindOf::Bridge);
        }
        if has_kind("reveal_to_all") {
            template.vision.reveal_to_all = true;
        }
        if has_kind("always_visible") {
            template.vision.always_visible = true;
        }
        // C++ KINDOF_CAN_BE_REPULSED: civilians that flee repulsors.
        if has_kind("can_be_repulsed") {
            template.add_kind_of(KindOf::CanBeRepulsed);
        }
    }

    pub(super) fn apply_authored_dock_and_contain_modules(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
        rider_change_normal_locomotors: Option<&[String]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        containment::apply_authored_dock_and_contain_modules(
            template,
            definition,
            rider_change_normal_locomotors,
            locomotors,
        );
    }

    pub(super) fn apply_authored_parking_place_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_parking_place_metadata(template, definition);
    }

    pub(super) fn apply_authored_flight_deck_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_flight_deck_metadata(template, definition);
    }

    pub(super) fn apply_authored_deploy_style_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_deploy_style_metadata(template, definition);
    }

    pub(super) fn apply_authored_auto_acquire_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_auto_acquire_metadata(template, definition);
    }

    pub(super) fn apply_authored_wave_guide_audio_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_wave_guide_audio_metadata(template, definition);
    }

    pub(super) fn apply_authored_structure_death_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_structure_death_metadata(template, definition);
    }

    /// Retain each authored `StealthUpgrade` module's UpgradeMux triggers.
    pub(super) fn apply_authored_stealth_upgrade_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        template.stealth.stealth_upgrades = definition
            .behavior_modules
            .iter()
            .filter(|module| module.class_name.eq_ignore_ascii_case("StealthUpgrade"))
            .map(crate::game_logic::world_objects::authored_upgrade_modules::upgrade_mux_data)
            .collect();
    }

    pub(super) fn apply_authored_supply_truck_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        production_and_power::apply_authored_supply_truck_metadata(template, definition);
    }

    pub(super) fn apply_authored_production_exit_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        production_and_power::apply_authored_production_exit_metadata(template, definition);
    }

    pub(super) fn apply_authored_pilot_veterancy_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_pilot_veterancy_metadata(template, definition);
    }

    pub(super) fn apply_authored_pilot_find_vehicle(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_pilot_find_vehicle(template, definition);
    }

    pub(super) fn apply_authored_veterancy_gain_create(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_veterancy_gain_create(template, definition);
    }

    pub(super) fn apply_authored_create_modules(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        production_and_power::apply_authored_create_modules(template, definition);
    }

    pub(super) fn apply_authored_eject_pilot_die_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_eject_pilot_die_metadata(template, definition);
    }

    pub(super) fn apply_authored_rebuild_hole_expose_die_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_rebuild_hole_expose_die_metadata(template, definition);
    }

    pub(super) fn apply_authored_hack_internet_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_hack_internet_metadata(template, definition);
    }

    pub(super) fn apply_authored_special_power_module_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
    ) {
        special_powers::apply_authored_special_power_module_metadata(
            template, definition, receiving,
        );
    }

    pub(super) fn apply_authored_hacker_disable_building_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
    ) {
        special_powers::apply_authored_hacker_disable_building_metadata(
            template, definition, receiving,
        );
    }

    pub(super) fn apply_authored_charge_plant_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        special_powers::apply_authored_charge_plant_metadata(template, definition);
    }

    pub(super) fn apply_authored_special_ability_trigger_sound(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        special_powers::apply_authored_special_ability_trigger_sound(template, definition);
    }

    /// Retain the authored `Behavior = StealthUpdate` module data (C++
    /// `StealthUpdateModuleData::buildFieldParse`, StealthUpdate.cpp:72-104).
    /// A later declaration (the child's own module) overrides an inherited one.
    pub(super) fn apply_authored_stealth_update_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        let module = definition
            .behavior_modules
            .iter()
            .rev()
            .find(|module| module.class_name.eq_ignore_ascii_case("StealthUpdate"));
        template.stealth.stealth_update = module.map(crate::game_logic::object::stealth_update_from_module);
        let name = |key| {
            module
                .and_then(|module| module.attribute(key))
                .and_then(parsing::trimmed_non_none)
        };
        template.stealth.stealth_disguise_fx = name("DisguiseFX");
        template.stealth.stealth_disguise_reveal_fx = name("DisguiseRevealFX");
        template.stealth.stealth_enemy_detection_eva = name("EnemyDetectionEvaEvent");
        template.stealth.stealth_own_detection_eva = name("OwnDetectionEvaEvent");
    }

    /// The receiving ThingTemplate already resolved ordered copied-module policy.
    pub(super) fn apply_receiving_stealth_update_metadata(
        template: &mut ThingTemplate,
        name: &str,
        receiving: &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    ) -> Result<(), String> {
        let admitted = receiving
            .admitted_template(name)
            .ok_or_else(|| format!("Missing receiving stealth definition '{name}'"))?;
        let entry = admitted
            .behavior_modules()
            .iter()
            .find(|entry| entry.name.as_str() == "StealthUpdate");
        if let Some(entry) = entry {
            let guard = entry.data.read();
            let data = guard
                .as_any()
                .downcast_ref::<game_engine::common::thing::stealth_update_data::StealthUpdateModuleData>()
                .ok_or_else(|| format!("Invalid receiving StealthUpdate data on '{name}'"))?;
            template.stealth.stealth_update = Some(data.tuning);
            let (gain, reveal, enemy, own) = data.authored_presentation_names();
            template.stealth.stealth_disguise_fx = gain.map(str::to_owned);
            template.stealth.stealth_disguise_reveal_fx = reveal.map(str::to_owned);
            template.stealth.stealth_enemy_detection_eva = enemy.map(str::to_owned);
            template.stealth.stealth_own_detection_eva = own.map(str::to_owned);
        } else {
            template.stealth.stealth_update = None;
            template.stealth.stealth_disguise_fx = None;
            template.stealth.stealth_disguise_reveal_fx = None;
            template.stealth.stealth_enemy_detection_eva = None;
            template.stealth.stealth_own_detection_eva = None;
        }
        Ok(())
    }

    pub(super) fn apply_authored_overcharge_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        production_and_power::apply_authored_overcharge_metadata(template, definition);
    }

    pub(super) fn apply_authored_power_plant_update_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        production_and_power::apply_authored_power_plant_update_metadata(template, definition);
    }

    pub(super) fn apply_authored_temporary_weapon_behavior_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        death_and_pilot::apply_authored_temporary_weapon_behavior_metadata(template, definition);
    }

    /// C++ PhysicsBehaviorModuleData Mass / Shock / friction / COM / fall / KillWhenResting.
    pub(super) fn apply_authored_physics_behavior_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        use parsing::{parse_positive_f_suffix, parse_real_f_suffix, parse_stripped_bool};

        // C++ parseFrictionPerSec: per-sec -> per-frame.
        const SECONDS_PER_LOGICFRAME: f32 = 1.0 / 30.0;
        let parse_friction =
            |value: &str| parse_real_f_suffix(value).map(|v| v * SECONDS_PER_LOGICFRAME);

        let modules: Vec<_> = definition
            .behavior_modules
            .iter()
            .filter(|module| module.class_name.eq_ignore_ascii_case("PhysicsBehavior"))
            .collect();
        let [module] = modules.as_slice() else {
            return;
        };
        if let Some(mass) = module.attribute("Mass").and_then(parse_positive_f_suffix) {
            template.physics.physics_mass = mass;
        }
        if let Some(res) = module
            .attribute("ShockResistance")
            .and_then(parse_positive_f_suffix)
        {
            template.physics.shock_resistance = res;
        }
        // C++ PhysicsUpdate.cpp:149-151: INI::parsePositiveNonZeroReal each.
        if let Some(v) = module
            .attribute("ShockMaxYaw")
            .and_then(parse_positive_f_suffix)
        {
            template.physics.shock_max_yaw = v;
        }
        if let Some(v) = module
            .attribute("ShockMaxPitch")
            .and_then(parse_positive_f_suffix)
        {
            template.physics.shock_max_pitch = v;
        }
        if let Some(v) = module
            .attribute("ShockMaxRoll")
            .and_then(parse_positive_f_suffix)
        {
            template.physics.shock_max_roll = v;
        }
        if let Some(factor) = module
            .attribute("PitchRollYawFactor")
            .and_then(parse_real_f_suffix)
        {
            template.physics.pitch_roll_yaw_factor = factor;
        }
        if let Some(f) = module.attribute("ForwardFriction").and_then(parse_friction) {
            template.physics.forward_friction = f;
        }
        if let Some(f) = module.attribute("LateralFriction").and_then(parse_friction) {
            template.physics.lateral_friction = f;
        }
        if let Some(f) = module.attribute("ZFriction").and_then(parse_friction) {
            template.physics.z_friction = f;
        }
        if let Some(f) = module
            .attribute("AerodynamicFriction")
            .and_then(parse_friction)
        {
            template.physics.aerodynamic_friction = f;
        }
        if let Some(off) = module
            .attribute("CenterOfMassOffset")
            .and_then(parse_real_f_suffix)
        {
            template.physics.center_of_mass_offset = off;
        }
        if let Some(v) = module
            .attribute("AllowBouncing")
            .and_then(parse_stripped_bool)
        {
            template.physics.allow_bouncing = v;
        }
        if let Some(v) = module
            .attribute("AllowCollideForce")
            .and_then(parse_stripped_bool)
        {
            template.physics.allow_collide_force = v;
        }
        if let Some(v) = module
            .attribute("KillWhenRestingOnGround")
            .and_then(parse_stripped_bool)
        {
            template.physics.kill_when_resting_on_ground = v;
        }
        // Retain authored height so the receiving factory applies its own parsed gravity.
        let height = module
            .attribute("MinFallHeightForDamage")
            .and_then(parse_real_f_suffix)
            .unwrap_or(40.0);
        template.physics.min_fall_height_for_damage = Some(height);
        template.physics.min_fall_speed_for_damage = Object::fall_speed_per_tick_from_height(height);
        if let Some(f) = module
            .attribute("FallHeightDamageFactor")
            .and_then(parse_real_f_suffix)
        {
            template.physics.fall_height_damage_factor = f;
        }
    }

    /// C++ `ThingTemplate.cpp:201-205` / `Geometry.cpp:26-58`.
    /// Each Geometry* field writes independently; unknown tokens fail closed.
    pub(in crate::game_logic) fn apply_authored_geometry(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        use parsing::{parse_real_f_suffix, parse_stripped_bool};

        let mut geom = template.geometry.geometry_info;
        if let Some(raw) = Self::object_definition_attr(definition, "geometry") {
            if let Some(ty) = crate::game_logic::HostGeometryType::from_ini(&raw) {
                geom.geom_type = ty;
                geom.authored = true;
            }
        }
        if let Some(v) = Self::object_definition_attr(definition, "geometrymajorradius")
            .as_deref()
            .and_then(parse_real_f_suffix)
        {
            geom.major_radius = v;
            geom.authored = true;
        }
        if let Some(v) = Self::object_definition_attr(definition, "geometryminorradius")
            .as_deref()
            .and_then(parse_real_f_suffix)
        {
            geom.minor_radius = v;
            geom.authored = true;
        }
        if let Some(v) = Self::object_definition_attr(definition, "geometryheight")
            .as_deref()
            .and_then(parse_real_f_suffix)
        {
            geom.height = v;
            geom.authored = true;
        }
        if let Some(v) = Self::object_definition_attr(definition, "geometryissmall")
            .as_deref()
            .and_then(parse_stripped_bool)
        {
            geom.is_small = v;
            geom.authored = true;
        }
        template.geometry.geometry_info = geom;
        if let Some(v) = Self::object_definition_attr(definition, "structurerubbleheight")
            .as_deref()
            .and_then(parsing::parse_trimmed::<u8>)
        {
            template.destruction.structure_rubble_height = v;
        }
        if let Some(v) = Self::object_definition_attr(definition, "fencewidth")
            .as_deref()
            .and_then(parse_real_f_suffix)
        {
            template.geometry.fence_width = v;
        }
        if let Some(v) = Self::object_definition_attr(definition, "fencexoffset")
            .as_deref()
            .and_then(parse_real_f_suffix)
        {
            template.geometry.fence_x_offset = v;
        }
    }

    /// C++ Object.cpp:160-497 builds weapons and modules from ThingTemplate
    /// INI data, not from unit-name residuals.
    pub(super) fn apply_authored_weapon_set_create_policy(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        if let Some(set) = definition
            .weapon_sets
            .iter()
            .find(|set| set.is_unconditional())
        {
            template.weapons.primary_auto_choose_none = set.auto_choose_primary_none();
            template.apply_weapon_set_definition(set);
        }
        template.apply_retail_button_only_auto_choose();
    }

    pub(super) fn apply_authored_capture_metadata(
        template: &mut ThingTemplate,
        kind_of: &str,
        definition: &ObjectDefinition,
    ) {
        special_powers::apply_authored_capture_metadata(template, kind_of, definition);
    }

    pub(super) fn apply_authored_slaved_update_metadata(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        aircraft_and_ai::apply_authored_slaved_update_metadata(template, definition);
    }
}
