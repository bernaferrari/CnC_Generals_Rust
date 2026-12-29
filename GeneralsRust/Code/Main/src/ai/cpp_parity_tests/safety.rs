use super::*;

#[test]
fn is_location_safe_rejects_enemies_not_harvesters_or_undetected_stealth() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut pad = crate::game_logic::ThingTemplate::new("AmericaSupplyCenter");
    pad.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    pad.geometry.geometry_info.authored = true;
    pad.geometry.geometry_info.major_radius = 10.0;
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), pad);

    let mut ranger = crate::game_logic::ThingTemplate::new("ChinaInfantryRedguard");
    ranger
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryRedguard".into(), ranger);

    let mut harvester = crate::game_logic::ThingTemplate::new("AmericaVehicleChinook");
    harvester
        .add_kind_of(crate::game_logic::KindOf::Harvester)
        .add_kind_of(crate::game_logic::KindOf::Aircraft)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleChinook".into(), harvester);

    let mut dozer = crate::game_logic::ThingTemplate::new("ChinaVehicleDozer");
    dozer
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(200.0);
    logic.definitions.templates.insert("ChinaVehicleDozer".into(), dozer);

    let template = logic.definitions.templates.get("AmericaSupplyCenter").cloned();
    let pos = Vec3::ZERO;
    let ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    assert!(!ai.is_location_safe(&logic, pos, None));
    assert!(ai.is_location_safe(&logic, pos, template.as_ref()));

    let enemy = logic
        .create_object("ChinaInfantryRedguard", Team::China, pos)
        .expect("enemy");
    assert!(!ai.is_location_safe(&logic, pos, template.as_ref()));

    if let Some(obj) = logic.host_object_mut(enemy) {
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.status.disguised = false;
    }
    assert!(
        ai.is_location_safe(&logic, pos, template.as_ref()),
        "stealthed-unless-detected must not fail safety"
    );
    if let Some(obj) = logic.host_object_mut(enemy) {
        obj.status.detected = true;
    }
    assert!(!ai.is_location_safe(&logic, pos, template.as_ref()));

    let _ = logic.destroy_object(enemy);
    let _ = logic
        .create_object("AmericaVehicleChinook", Team::China, pos)
        .expect("harvester");
    let _ = logic
        .create_object("ChinaVehicleDozer", Team::China, pos)
        .expect("dozer");
    assert!(
        ai.is_location_safe(&logic, pos, template.as_ref()),
        "C++ rejects HARVESTER and DOZER from the safety scan"
    );
}

#[test]
fn location_safety_matches_cpp_non_faction_containment_filter() {
    use crate::game_logic::{ContainModuleKind, KindOf, ObjectId, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let pad = ThingTemplate::new("SafetyBuildPad");
    for (kind, occupied, expected_safe) in [
        (ContainModuleKind::None, false, false),
        (ContainModuleKind::Garrison, false, true),
        (ContainModuleKind::Garrison, true, false),
        (ContainModuleKind::Transport, true, true),
        (ContainModuleKind::Heal, true, true),
    ] {
        let mut template = ThingTemplate::new("CivilianSafetySite");
        template.add_kind_of(KindOf::Structure).set_health(100.0);
        template.transport.contain_module.kind = kind;
        template.transport.contain_module.slots = Some(4);
        logic.definitions.templates.insert(template.name.clone(), template);
        let id = logic
            .create_object("CivilianSafetySite", Team::China, Vec3::ZERO)
            .expect("civilian structure");
        let site = logic.host_object_mut(id).expect("site");
        assert!(site.is_non_faction_structure());
        if occupied {
            site.transit.occupants.push(ObjectId(999));
        }
        assert_eq!(
            ai.is_location_safe(&logic, Vec3::ZERO, Some(&pad)),
            expected_safe,
            "CPP allows non-buildings and rejects only empty/non-garrison civilian containers: {kind:?}, occupied={occupied}"
        );
        let _ = logic.destroy_object(id);
    }
}
