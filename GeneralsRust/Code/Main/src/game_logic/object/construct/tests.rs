use super::*;
use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};

#[test]
fn always_selectable_is_selectable_even_when_dead() {
    // C++ Object.cpp:3011 — KINDOF_ALWAYS_SELECTABLE returns TRUE first.
    let mut template = ThingTemplate::new("UIBeacon");
    template.add_kind_of(KindOf::AlwaysSelectable);
    let mut obj = Object::new(template, ObjectId(1), Team::USA);
    obj.status.destroyed = true;
    obj.status.effectively_dead = true;
    assert!(!obj.is_alive());
    assert!(obj.is_selectable());
}

#[test]
fn dead_selectable_without_always_selectable_is_not_selectable() {
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Selectable);
    let mut obj = Object::new(template, ObjectId(2), Team::USA);
    obj.status.destroyed = true;
    assert!(!obj.is_selectable());
}

#[test]
fn is_selectable_keeps_contained_masked_and_hijacker_like_cpp() {
    // C++ Object.cpp:3001-3020 — no contained / MASKED / hijacker gate.
    // Bypass onContainedBy (set_contained_by) so this only tests is_selectable.
    use crate::game_logic::AIState;
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Selectable);
    let mut obj = Object::new(template, ObjectId(3), Team::USA);
    obj.transit.contained_by = Some(ObjectId(99));
    obj.set_ai_state(
        AIState::Garrisoned,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    obj.status.masked = true;
    obj.abilities.interactions.hijacker.in_vehicle = true;
    assert!(
        obj.is_selectable(),
        "garrisoned/transported/masked squad members stay isSelectable"
    );
    obj.status.unselectable = true;
    assert!(
        !obj.is_selectable(),
        "OBJECT_STATUS_UNSELECTABLE still drops isSelectable"
    );
    obj.set_ai_state(
        AIState::Docked,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    obj.status.unselectable = false;
    assert!(obj.is_selectable());
}

#[test]
fn set_contained_by_sets_unselectable_and_masked() {
    // C++ Object::onContainedBy / onRemovedFrom.
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Selectable);
    let mut obj = Object::new(template, ObjectId(4), Team::USA);
    obj.set_contained_by(Some(ObjectId(99)));
    assert!(
        obj.status.unselectable,
        "enter sets OBJECT_STATUS_UNSELECTABLE"
    );
    assert!(
        obj.status.masked,
        "enclosing enter sets OBJECT_STATUS_MASKED"
    );
    assert!(!obj.is_selectable(), "UNSELECTABLE drops click-select");
    obj.set_contained_by(None);
    assert!(!obj.status.unselectable);
    assert!(!obj.status.masked);
    assert!(obj.is_selectable());
}

#[test]
fn set_contained_by_non_enclosing_clears_masked() {
    // C++ onContainedBy: non-enclosing (Fire Base) is UNSELECTABLE but not MASKED.
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Selectable);
    let mut obj = Object::new(template, ObjectId(5), Team::USA);
    obj.set_contained_by_enclosing(Some(ObjectId(99)), false);
    assert!(obj.status.unselectable);
    assert!(!obj.status.masked);
    assert!(!obj.is_selectable());
}

#[test]
fn is_worker_and_command_center_use_kindof_not_name_peel() {
    let mut named_dozer = ThingTemplate::new("AmericaFakeDozer");
    named_dozer.add_kind_of(KindOf::Vehicle);
    let named = Object::new(named_dozer, ObjectId(61), Team::USA);
    assert!(
        !named.is_worker(),
        "name-contains Dozer is not a C++ worker gate"
    );

    let mut real = ThingTemplate::new("USA_Dozer");
    real.add_kind_of(KindOf::Dozer);
    let dozer = Object::new(real, ObjectId(62), Team::USA);
    assert!(dozer.is_worker());

    let mut named_cc = ThingTemplate::new("FakeCommandCenterHut");
    named_cc.add_kind_of(KindOf::Structure);
    let hut = Object::new(named_cc, ObjectId(63), Team::USA);
    assert!(
        !hut.is_command_center(),
        "name-contains CommandCenter is invent"
    );

    let mut real_cc = ThingTemplate::new("AmericaCommandCenter");
    real_cc.add_kind_of(KindOf::CommandCenter);
    let cc = Object::new(real_cc, ObjectId(64), Team::USA);
    assert!(cc.is_command_center());
}

#[test]
fn is_faction_structure_uses_kindof_not_name_peel() {
    let mut named = ThingTemplate::new("FakeBarracksHut");
    named.add_kind_of(KindOf::Structure);
    let hut = Object::new(named, ObjectId(71), Team::USA);
    assert!(
        !hut.is_faction_structure(),
        "name-contains Barracks is invent"
    );

    let mut real = ThingTemplate::new("AmericaBarracks");
    real.add_kind_of(KindOf::FSBarracks);
    let barracks = Object::new(real, ObjectId(72), Team::USA);
    assert!(barracks.is_faction_structure());
}

#[test]
fn turret_only_spawns_on_units_that_author_one() {
    use crate::assets::{BehaviorModuleDefinition, ObjectDefinition};

    let ranger = Object::new(
        ThingTemplate::new("AmericaInfantryRanger"),
        ObjectId(1),
        Team::USA,
    );
    assert!(!ranger.turrets.turret_ai.turret_enabled);
    assert!((ranger.turrets.turret_ai.turret_angle_deg).abs() < 0.01);
    assert!((ranger.turrets.turret_ai.turret_pitch_deg).abs() < 0.01);

    let dozer = Object::new(
        ThingTemplate::new("AmericaVehicleDozer"),
        ObjectId(2),
        Team::USA,
    );
    assert!(!dozer.turrets.turret_ai.turret_enabled);

    for name in ["AmericaTankCrusader", "ChinaTankBattleMaster", "GLATunnelNetwork"] {
        let object = Object::new(ThingTemplate::new(name), ObjectId(3), Team::USA);
        assert!(!object.turrets.turret_ai.turret_enabled);
    }

    let mut definition = ObjectDefinition::new("CustomCarrier".into());
    definition.behavior_modules.push(BehaviorModuleDefinition {
        class_name: "AIUpdateInterface".into(),
        module_tag: None,
        attributes: [
            ("TurretTurnRate".into(), "75".into()),
            ("RecenterTime".into(), "3000".into()),
            ("AllowsPitch".into(), "Yes".into()),
        ].into(),
    });
    let mut template = ThingTemplate::new("CustomCarrier");
    template.modules.receiving_object_definition = Some(std::sync::Arc::new(definition));
    let object = Object::new(template, ObjectId(4), Team::USA);
    assert!(object.turrets.turret_ai.turret_enabled);
    assert!((object.turrets.turret_ai.turret_turn_rate_rad - turret_deg_per_sec_to_rad_per_frame(75.0)).abs() < 1e-5);
    assert_eq!(object.turrets.turret_ai.turret_recenter_frames, 90);
    assert!(object.turrets.turret_runtime.allows_pitch);
}

#[test]
fn raw_auto_acquire_flags_follow_the_ai_update_bit_order() {
    use game_engine::common::thing::ai_update_data::{
        AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS, AUTO_ACQUIRE_IDLE_NO,
        AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
    };

    assert_eq!(
        super::parse_auto_acquire_idle_bits("= Yes+STEALTHED|notWhileAttacking, attack_buildings"),
        AUTO_ACQUIRE_IDLE
            | AUTO_ACQUIRE_IDLE_STEALTHED
            | AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING
            | AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS
    );
    assert_eq!(
        super::parse_auto_acquire_idle_bits("NO No unknown"),
        AUTO_ACQUIRE_IDLE_NO
    );
    assert_eq!(super::parse_auto_acquire_idle_bits("= unknown"), 0);
}

#[test]
fn construct_defaults_auto_acquire_idle_bits_off() {
    let obj = Object::new(ThingTemplate::new("NoAcquireUnit"), ObjectId(9), Team::USA);
    assert_eq!(obj.orders.auto_acquire_idle_bits, 0);
    assert!(!obj.auto_acquire_when_idle());
    assert!(!obj.orders.forbid_player_commands);
}

#[test]
fn construct_stamps_authored_auto_acquire_when_empty() {
    let mut tpl = ThingTemplate::new("AmericaTankCrusader");
    tpl.ai.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    let obj = Object::new(tpl, ObjectId(10), Team::USA);
    assert_eq!(
        obj.orders.auto_acquire_idle_bits,
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE
    );
    assert!(obj.auto_acquire_when_idle());
}

#[test]
fn is_hero_matches_cpp_kindof_not_name_sniff() {
    let named = Object::new(ThingTemplate::new("AmericaHeroJet"), ObjectId(1), Team::USA);
    assert!(
        !named.is_hero(),
        "C++ isHero is KINDOF_HERO, not template-name sniff"
    );
    let mut hero_tpl = ThingTemplate::new("ColonelBurton");
    hero_tpl.add_kind_of(KindOf::Hero);
    let hero = Object::new(hero_tpl, ObjectId(2), Team::USA);
    assert!(hero.is_hero());
}

#[test]
fn set_status_masked_deselects_like_cpp_mask_object() {
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Selectable);
    let mut obj = Object::new(template, ObjectId(6), Team::USA);
    obj.select();
    assert!(obj.status.selected);
    obj.set_status_masked(true);
    assert!(obj.status.masked);
    assert!(!obj.status.selected, "C++ maskObject deselects when masking");
    obj.set_status_masked(false);
    assert!(!obj.status.masked);
    assert!(!obj.status.selected, "unmask does not reselect");
}

#[test]
fn set_script_disabled_fires_disabled_edge() {
    let mut obj = Object::new(
        ThingTemplate::new("AmericaCommandCenter"),
        ObjectId(7),
        Team::USA,
    );
    assert!(!obj.is_disabled());
    obj.set_script_disabled(true);
    assert!(obj.is_script_disabled());
    assert!(obj.is_disabled());
    obj.set_script_disabled(false);
    assert!(!obj.is_script_disabled());
    assert!(!obj.is_disabled());
    obj.set_script_underpowered(true);
    assert!(obj.is_script_underpowered());
    assert!(obj.is_disabled());
}

#[test]
fn construct_defaults_initial_health_to_max_without() {
    let mut tpl = ThingTemplate::new("NoLeftoverBody");
    tpl.body.max_health = 100.0;
    let obj = Object::new(tpl, ObjectId(11), Team::USA);
    assert_eq!(obj.active_body_ledger.max_health, 100.0);
    assert_eq!(obj.active_body_ledger.initial_health, 100.0);
    assert_eq!(obj.active_body_ledger.health.current, 100.0);
    assert_eq!(obj.body_initial_health(), 100.0);
    assert_eq!(obj.unit_health_script_percent(), 100);
}

#[test]
fn unit_health_percent_uses_stored_initial_not_current_max() {
    // C++ evaluateUnitHealth: (cur*100 + initial/2)/initial.
    // InitialHealth 80 / MaxHealth 100 at authored start → 100%, not 80%.
    let mut tpl = ThingTemplate::new("MismatchedInitial");
    tpl.body.max_health = 100.0;
    let mut obj = Object::new(tpl, ObjectId(12), Team::USA);
    obj.active_body_ledger.initial_health = 80.0;
    obj.active_body_ledger.health.current = 80.0;
    obj.active_body_ledger.health.maximum = 100.0;
    obj.active_body_ledger.max_health = 100.0;
    obj.active_body_ledger.previous_health = 80.0;
    assert_eq!(obj.body_initial_health(), 80.0);
    assert_eq!(obj.unit_health_script_percent(), 100);
    obj.set_initial_health_percent(50);
    assert!((obj.active_body_ledger.health.current - 40.0).abs() < 1e-4);
    assert_eq!(obj.active_body_ledger.initial_health, 80.0);
    assert_eq!(obj.unit_health_script_percent(), 50);
    obj.set_body_max_health(160.0);
    assert_eq!(obj.active_body_ledger.initial_health, 160.0);
    assert_eq!(obj.active_body_ledger.max_health, 160.0);
}

#[test]
fn body_initial_health_falls_back_when_legacy_zero() {
    let mut tpl = ThingTemplate::new("LegacySave");
    tpl.body.max_health = 50.0;
    let mut obj = Object::new(tpl, ObjectId(13), Team::USA);
    obj.active_body_ledger.initial_health = 0.0;
    obj.active_body_ledger.health.maximum = 50.0;
    obj.active_body_ledger.max_health = 50.0;
    assert_eq!(obj.body_initial_health(), 50.0);
}

#[cfg(test)]
mod defection_timer_owner_tests {
    use super::*;

    fn object() -> Object {
        Object::new(ThingTemplate::new("Defector"), ObjectId(76001), Team::USA)
    }

    #[test]
    fn zero_duration_never_grants_cover_or_reinitializes_a_previous_timer() {
        let mut obj = object();
        obj.begin_undetected_defection(40, 60, true);
        let _ = obj.tick_defection_helper(41, true);
        let previous = obj.abilities.interactions.defection_helper.as_ref().unwrap().clone();
        obj.begin_undetected_defection(50, 0, true);
        assert!(!obj.is_undetected_defector());
        let timer = obj.abilities.interactions.defection_helper.as_ref().unwrap();
        assert_eq!(timer.detection_start, previous.detection_start);
        assert_eq!(timer.detection_end, previous.detection_end);
        assert_eq!(timer.flash_phase.to_bits(), previous.flash_phase.to_bits());
        assert_eq!(timer.do_defector_fx, previous.do_defector_fx);
        let _ = obj.tick_defection_helper(100, true);
        assert!(!obj.abilities.interactions.defection_helper.as_ref().unwrap().final_white_flash);

        let mut fresh = object();
        fresh.begin_undetected_defection(90, 0, false);
        assert!(!fresh.is_undetected_defector());
        assert_eq!(fresh.abilities.interactions.defection_helper.as_ref().unwrap().detection_end, 0);
    }

    #[test]
    fn requested_duration_is_not_clamped_to_flash_curve_window() {
        let mut obj = object();
        obj.begin_undetected_defection(20, 600, true);
        assert_eq!(obj.abilities.interactions.defection_helper.as_ref().unwrap().detection_end, 620);
        let _ = obj.tick_defection_helper(320, true);
        assert!(obj.is_undetected_defector());
        let _ = obj.tick_defection_helper(619, true);
        assert!(obj.is_undetected_defector());
        let _ = obj.tick_defection_helper(620, true);
        assert!(!obj.is_undetected_defector());
        let timer = obj.abilities.interactions.defection_helper.as_ref().unwrap();
        assert_eq!(timer.detection_end, 620);
        assert!(timer.final_white_flash);
    }

    #[test]
    fn wrapped_zero_deadline_expires_by_original_absolute_comparison() {
        let mut obj = object();
        let now = u32::MAX - 4;
        obj.begin_undetected_defection(now, 5, true);
        assert!(obj.is_undetected_defector());
        assert_eq!(obj.abilities.interactions.defection_helper.as_ref().unwrap().detection_end, 0);
        // C++ compares now >= end, rather than using wrapping elapsed time.
        let _ = obj.tick_defection_helper(now, true);
        assert!(!obj.is_undetected_defector());
        assert!(obj.abilities.interactions.defection_helper.as_ref().unwrap().final_white_flash);
    }

    #[test]
    fn expiry_precedes_attack_or_death_cover_break() {
        for dead in [false, true] {
            let mut obj = object();
            obj.begin_undetected_defection(10, 30, true);
            obj.status.weapon.firing = true;
            obj.status.effectively_dead = dead;
            let flash = obj.tick_defection_helper(40, true);
            let timer = obj.abilities.interactions.defection_helper.as_ref().unwrap();
            assert!(!timer.undetected_defector);
            assert!(timer.final_white_flash);
            assert_eq!(
                flash,
                Some(crate::game_logic::host_defection_helper::DefectionFlash::Revealed)
            );
        }
        let mut early = object();
        early.begin_undetected_defection(10, 30, true);
        early.status.effectively_dead = true;
        let _ = early.tick_defection_helper(39, true);
        let timer = early.abilities.interactions.defection_helper.as_ref().unwrap();
        assert!(!timer.undetected_defector);
        assert!(!timer.final_white_flash);
        assert_eq!((timer.detection_start, timer.detection_end), (10, 40));
        assert!(timer.do_defector_fx);
    }

    #[test]
    fn helper_snapshot_continues_remaining_phase_and_expiry() {
        let mut original = object();
        original.begin_undetected_defection(10, 60, true);
        for frame in 10..35 {
            let _ = original.tick_defection_helper(frame, true);
        }
        let mut restored = object();
        restored.abilities.interactions.defection_helper = Some(
            serde_json::from_str(
                &serde_json::to_string(original.abilities.interactions.defection_helper.as_ref().unwrap()).unwrap(),
            )
            .unwrap(),
        );
        for frame in 35..=71 {
            assert_eq!(
                original.tick_defection_helper(frame, true),
                restored.tick_defection_helper(frame, true),
            );
            assert_eq!(
                serde_json::to_value(original.abilities.interactions.defection_helper.as_ref().unwrap()).unwrap(),
                serde_json::to_value(restored.abilities.interactions.defection_helper.as_ref().unwrap()).unwrap(),
            );
        }
        assert!(!restored.is_undetected_defector());
        let timer = restored.abilities.interactions.defection_helper.as_ref().unwrap();
        assert_eq!((timer.detection_start, timer.detection_end), (10, 70));
    }
}

#[test]
fn constructing_an_already_bound_unit_shares_the_definition_until_a_write() {
    let mut template = ThingTemplate::new("SharedUnit");
    template.bind_selected_weapon_sets([None, None, None]);
    let shared = SharedTemplate::from(template);
    let mut first = Object::new(shared.clone(), ObjectId(101), Team::USA);
    let second = Object::new(shared, ObjectId(102), Team::USA);
    assert!(std::ptr::eq(first.get_template(), second.get_template()));
    first.template_mut().vision.sight_range = 99.;
    assert!(!std::ptr::eq(first.get_template(), second.get_template()));
    assert_ne!(first.get_template().vision.sight_range, second.get_template().vision.sight_range);
}

#[test]
fn fixture_category_preserves_template_state_and_authored_buildings_use_ini() {
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;

    let id = ObjectId(31);
    let simple = Object::new_simple(
        id,
        ObjectType::Building,
        AMERICA_PARTICLE_CANNON_UPLINK.into(),
    );
    assert_eq!(simple.team, Team::Neutral);
    assert_eq!(simple.identity.object_type, ObjectType::Building);
    assert!(simple.work.building_data.is_none());
    assert!(simple.get_template().weapons.selected_weapon_sets.is_some());
    assert_eq!((simple.work.production.power_provided, simple.work.production.power_consumed), (0, 10));
    assert_eq!(simple.active_body_ledger.health.current, 100.);
    assert_eq!(simple.work.construction.percent, 1.);

    let mut template = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    template.add_kind_of(KindOf::Structure);
    template.power_plant.energy_production = Some(-12);
    template.body.max_health = 500.;
    template.body.body_initial_health = Some(175.);
    let authored = Object::new_with_logic_frame(template, id, Team::USA, 41);
    assert_eq!(authored.identity.object_type, ObjectType::Building);
    assert!(authored.work.building_data.is_some());
    assert!(authored.get_template().weapons.selected_weapon_sets.is_some());
    assert_eq!((authored.work.production.power_provided, authored.work.production.power_consumed), (0, 12));
    assert_eq!(authored.active_body_ledger.health.current, 175.);
    assert_eq!(authored.active_body_ledger.health.maximum, 500.);
    assert_eq!(
        authored.display.appearance.safe_occlusion_frame,
        simple.display.appearance.safe_occlusion_frame + 41
    );
}

#[test]
fn work_state_keeps_flat_object_json_and_independent_continuations() {
    let mut template = ThingTemplate::new("WorkSite");
    template.docking.dock_starting_boxes = Some(15);
    let mut site = Object::new(template, ObjectId(34), Team::USA);
    let worker = ObjectId(35);
    let peer = ObjectId(36);
    assert_eq!(site.warehouse_boxes(), 15);
    assert_eq!(site.work.supply.drawable_boxes, 15);
    site.set_warehouse_boxes(12);
    site.work.supply.start_collecting();
    assert!(!site.work.supply.ready_to_load(40, 4));
    assert!(!site.work.supply.force_pending);
    site.work.supply.preferred_dock_id = Some(peer);
    site.work.construction.builder_id = Some(worker);
    site.work.construction.percent = 0.25;
    site.work.construction.complete_clear_frame = 50;
    site.work.docking.active_docker = Some(worker);
    site.work.docking.repair.last_repair = Some(worker);
    site.work.docking.repair.health_per_frame = 2.5;

    let json = serde_json::to_value(&site).unwrap();
    assert_eq!(json["construction_percent"], 0.25);
    assert_eq!(json["construction_complete_clear_frame"], 50);
    assert_eq!(json["supply_truck_next_dock_action_frame"], 44);
    assert_eq!(json["warehouse_boxes"], 12);
    assert_eq!(json["drawable_supply_boxes"], 12);
    assert_eq!(json["drawable_supply_max_boxes"], 15);
    assert_eq!(
        json["dock_active_docker"],
        serde_json::to_value(worker).unwrap()
    );
    let mut loaded: Object = serde_json::from_value(json).unwrap();
    assert_eq!(
        loaded.work.supply.truck_state,
        SupplyTruckState::DockingWarehouse
    );
    assert_eq!(loaded.work.supply.preferred_dock_id, Some(peer));
    assert!(!loaded.work.supply.ready_to_load(43, 4));
    assert!(loaded.work.supply.ready_to_load(44, 4));
    assert!(!loaded.work.supply.ready_to_unload(45, 0));
    assert!(loaded.work.supply.ready_to_unload(46, 0));
    assert_eq!(site.work.supply.next_dock_action_frame, 44);
    assert_eq!(loaded.warehouse_boxes(), 12);
    assert!(loaded.work.construction.accepts_builder(worker));
    assert!(!loaded.work.construction.accepts_builder(peer));
    assert!(!loaded.tick_construction_complete_clear(49));
    assert!(loaded.tick_construction_complete_clear(50));
    assert!(!loaded.tick_construction_complete_clear(50));
    assert_eq!(site.work.construction.complete_clear_frame, 50);

    assert!(!loaded.work.docking.release(peer));
    assert_eq!(loaded.work.docking.repair.last_repair, Some(worker));
    assert!(loaded.work.docking.release(worker));
    assert_eq!(loaded.work.docking.repair.last_repair, None);
    assert_eq!(loaded.work.docking.repair.health_per_frame, 2.5);
    assert_eq!(site.work.docking.active_docker, Some(worker));
}

#[test]
fn target_eligibility_tolerates_roundoff_without_completing_construction() {
    let mut site =
        Object::new_under_construction(ThingTemplate::new("Site"), ObjectId(38), Team::USA);
    assert_eq!(site.active_body_ledger.health.current, 1.);
    assert_eq!(site.work.construction.percent, 0.);
    site.work.construction.percent = 0.999;
    assert!(site.unfinished_for_targeting());
    site.set_status_under_construction(false);
    assert!(!site.unfinished_for_targeting());
    assert!(!site.is_constructed());
    site.work.construction.percent = 0.998;
    assert!(site.unfinished_for_targeting());
    site.work.construction.percent = 1.;
    assert!(site.is_constructed());
}
