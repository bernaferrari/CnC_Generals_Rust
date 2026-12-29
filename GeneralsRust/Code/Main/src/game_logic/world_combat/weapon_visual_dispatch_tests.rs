#![cfg(test)]

use super::super::*;
use super::weapon_visual_capture::source_is_locally_controlled;
use crate::presentation_frame::{
    FrozenW3dWeaponVisualBarrel, FrozenWeaponVisualDischarge, FrozenWeaponVisualDrawState,
    FrozenWeaponVisualFxRoute, FrozenWeaponVisualModuleProbe,
    build_frozen_weapon_visual_dispatch_plan,
};
use generals_sim::weapon::WeaponSlotType;

fn test_object(id: u32) -> Object {
    let mut object = Object::new(
        ThingTemplate::new("DispatchSource"),
        ObjectId(id),
        Team::USA,
    );
    object.armament.weapon = Some(Weapon {
        damage: 1.0,
        range: 100.0,
        ammo: Some(4),
        clip_size: 4,
        ..Weapon::default()
    });
    object
}

fn w3d_probe(
    module_index: u32,
    fire_fx_will_handle: bool,
    starts_recoil_or_muzzle: bool,
) -> FrozenWeaponVisualModuleProbe {
    FrozenWeaponVisualModuleProbe::W3dModelDraw {
        state: FrozenWeaponVisualDrawState {
            draw_module_index: module_index,
            source_template_name: "DispatchSource".into(),
            model_key: format!("Mesh_{module_index}"),
            selected_condition_state_index: module_index,
            draw_state_revision: 1,
        },
        barrel: FrozenW3dWeaponVisualBarrel {
            fire_fx_will_handle,
            starts_recoil_or_muzzle,
        },
    }
}

#[test]
fn capture_reads_ammo_and_stealth_before_mutation() {
    let mut object = test_object(41);
    object.status.stealthed = true;
    object.armament.weapon.as_mut().expect("weapon").ammo = Some(3);
    assert!(object.capture_pending_weapon_visual_dispatch(0, 10, Some(ObjectId(42)), None));
    let capture = object
        .display.visuals.pending_weapon_visual_capture
        .as_ref()
        .expect("pending capture");
    assert_eq!(capture.ammo_at_capture, Some(3));
    assert!(capture.stealthed_at_capture);
    assert!(capture.source_is_stealthed);

    Object::consume_ammo_on_fire_named(
        object.armament.weapon.as_mut().expect("weapon"),
        1.0,
        Some("DispatchSource"),
    );
    object.break_stealth();
    let capture = object
        .display.visuals.pending_weapon_visual_capture
        .as_ref()
        .expect("pending capture survives mutation");
    assert_eq!(capture.ammo_at_capture, Some(3));
    assert!(capture.stealthed_at_capture);
    assert_ne!(object.armament.weapon.as_ref().expect("weapon").ammo, Some(3));
    assert!(!object.status.stealthed);
}

#[test]
fn accepted_tertiary_visual_capture_preserves_the_game_data_slot() {
    let mut logic = GameLogic::new();
    let mut object = test_object(43);
    let source = object.id;
    object.armament.tertiary_weapon = Some(Box::new(Weapon {
        ammo: Some(2),
        clip_size: 2,
        ..Weapon::default()
    }));

    let slot = WeaponSlotType::Tertiary as u8;
    assert!(object.capture_pending_weapon_visual_dispatch(slot, 10, None, None));
    let capture = object.display.visuals.pending_weapon_visual_capture.as_ref().unwrap();
    assert_eq!(capture.weapon_slot, WeaponSlotType::Tertiary);
    assert_eq!(capture.ammo_at_capture, Some(2));

    logic.objects.insert(source, object);
    let event = logic
        .record_accepted_weapon_discharge_with_effects(
            source,
            slot,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    assert_eq!(event.weapon_slot, 2);
    assert!(logic.objects[&source].display.visuals.pending_weapon_visual_capture.is_none());
}

#[test]
fn stealth_gate_uses_local_controller_not_team() {
    assert!(source_is_locally_controlled(Some(1), Some(1)));
    assert!(
        !source_is_locally_controlled(Some(2), Some(1)),
        "same-faction remote owner is not locally controlled"
    );
    assert!(!source_is_locally_controlled(None, Some(1)));

    let mut remote = test_object(50);
    remote.owner_player_id = Some(2);
    remote.status.stealthed = true;
    assert!(remote.capture_pending_weapon_visual_dispatch(0, 8, None, None));
    let capture = remote
        .display.visuals.pending_weapon_visual_capture
        .as_ref()
        .expect("capture");
    assert_eq!(
        capture.source_gate(false).fx_route(),
        Some(crate::presentation_frame::FrozenWeaponVisualFxRoute::DrawableSuppressed)
    );
    let local_route = capture.source_gate(true).fx_route();
    assert_ne!(
        local_route,
        Some(crate::presentation_frame::FrozenWeaponVisualFxRoute::DrawableSuppressed)
    );
}

#[test]
fn suspend_fx_nulls_fx_but_still_broadcasts_recoil() {
    let mut object = test_object(51);
    object
        .armament.weapon
        .as_mut()
        .expect("weapon")
        .set_suspend_fx_frame(20);
    assert!(object.capture_pending_weapon_visual_dispatch(0, 10, None, None));
    let capture = object
        .display.visuals.pending_weapon_visual_capture
        .as_ref()
        .expect("capture");
    assert_eq!(
        capture.source_gate(true).fx_route(),
        Some(FrozenWeaponVisualFxRoute::BroadcastWithoutFireFx)
    );
}

#[test]
fn null_fx_starts_recoil_on_every_eligible_module() {
    let plan = build_frozen_weapon_visual_dispatch_plan(
        FrozenWeaponVisualDischarge {
            world_epoch: 1,
            source: ObjectId(41),
            source_object_generation: 1,
            weapon_slot: 0,
            fired_barrel: 0,
            sequence: 1,
            logic_frame: 10,
        },
        FrozenWeaponVisualFxRoute::BroadcastWithoutFireFx,
        [w3d_probe(0, true, true), w3d_probe(1, true, true)],
    )
    .expect("null FX plan");
    assert_eq!(plan.targets.len(), 2);
    assert!(
        plan.targets
            .iter()
            .all(|target| target.starts_recoil_or_muzzle && !target.stops_after_fire_fx)
    );
}

#[test]
fn barrel_read_at_capture_does_not_advance_cursor() {
    let mut logic = GameLogic::new();
    logic.timing.frame = 12;
    let source = ObjectId(80);
    let mut object = test_object(80);
    assert!(object.set_weapon_barrel_count_for_slot(0, 3));
    object.armament.firing.weapon_instances[0].current_barrel = 1;
    object.armament.firing.weapon_instances[0].shots_left_on_barrel = 2;
    assert!(object.capture_pending_weapon_visual_dispatch(0, 12, None, None));
    assert_eq!(
        object
            .display.visuals.pending_weapon_visual_capture
            .as_ref()
            .expect("capture")
            .fired_barrel,
        1
    );
    assert_eq!(
        object
            .weapon_barrel_state_for_slot(0)
            .expect("cursor")
            .current_barrel,
        1,
        "capture must not advance the barrel"
    );
    logic.objects.insert(source, object);
    let event = logic
        .record_accepted_weapon_discharge_with_effects(
            source,
            0,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("accepted");
    assert_eq!(event.fired_barrel, 1);
    assert_eq!(
        logic
            .host_object(source)
            .expect("source")
            .weapon_barrel_state_for_slot(0)
            .expect("cursor")
            .shots_left_on_barrel,
        1,
        "advance happens exactly once in record_accepted_weapon_discharge"
    );
}

#[test]
fn projectile_detonation_selects_detonate_fx_not_fire_fx() {
    use gamelogic::effects::FXList;
    use generals_sim::weapon::WeaponDefinition as WeaponTemplate;

    let mut rule = WeaponTemplate::new("DispatchFX".into());
    let rank = generals_sim::object::VeterancyLevel::Regular as usize;
    rule.fire_fx[rank] = Some(generals_sim::weapon::WeaponFxName::new("FireOnly"));
    rule.projectile_detonate_fx[rank] = Some(generals_sim::weapon::WeaponFxName::new("DetonateOnly"));
    assert_eq!(
        super::weapon_visual_capture::select_weapon_template_fx(&rule, VeterancyLevel::Rookie, true),
        "DetonateOnly"
    );
    let mut object = test_object(90);
    assert!(object.capture_pending_weapon_visual_dispatch_ex(0, 3, None, None, true));
    let capture = object
        .display.visuals.pending_weapon_visual_capture
        .as_ref()
        .expect("capture");
    assert!(capture.is_projectile_detonation);
}

#[test]
fn admitted_visual_generation_survives_first_accepted_weapon_discharge() {
    let mut logic = GameLogic::new();
    let source = ObjectId(80);
    logic.add_object(test_object(80));
    let admitted_generation = logic.host_object(source).unwrap().display.visual_object_generation;
    assert_ne!(admitted_generation, 0);
    logic
        .record_accepted_weapon_discharge_with_effects(
            source,
            0,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("accepted weapon");
    assert_eq!(
        logic.host_object(source).unwrap().display.visual_object_generation,
        admitted_generation
    );
    let cloned = logic.host_object(source).unwrap().clone();
    assert!(logic.try_add_object(cloned.clone()).is_err());
    assert_eq!(
        logic.host_object(source).unwrap().display.visual_object_generation,
        admitted_generation
    );
    logic.destroy_object(source).unwrap();
    logic.process_destroy_list();
    logic.add_object(cloned);
    let replacement_generation = logic.host_object(source).unwrap().display.visual_object_generation;
    assert_ne!(replacement_generation, admitted_generation);
    logic
        .record_accepted_weapon_discharge_with_effects(
            source,
            0,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("replacement accepted weapon");
    assert_eq!(
        logic.host_object(source).unwrap().display.visual_object_generation,
        replacement_generation
    );
}

#[test]
fn accepted_secondary_keeps_its_fx_parameters_when_the_live_slot_changes() {
    let mut logic = GameLogic::new();
    let mut object = test_object(86);
    let id = object.id;
    object.display.visuals.has_drawable = true;
    let secondary = Weapon {
        projectile_speed: 450.0,
        splash_radius: 25.0,
        ..Weapon::default()
    };
    crate::fixture_content::arm_slot_with_stats(&mut object, 1, secondary);
    logic.timing.frame = 1;

    assert!(object.capture_pending_weapon_visual_dispatch(1, 1, None, Some(Vec3::X)));
    crate::fixture_content::arm_slot_with_stats(&mut object, 1, Weapon {
        projectile_speed: 180.0,
        splash_radius: 1.0,
        ..Weapon::default()
    });
    logic.add_object(object);
    let event = logic
        .record_accepted_weapon_discharge_with_effects(
            id,
            1,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    let plan = event.visual_plan.expect("accepted shot publishes a visual plan");
    assert_eq!(event.weapon_slot, 1);
    assert!((plan.impulse.weapon_speed - 15.0).abs() < 0.001);
    assert_eq!(plan.impulse.damage_radius, 25.0);
}

#[test]
fn accepted_weapon_discharge_does_not_advance_a_replaced_slot() {
    let mut world = GameLogic::new();
    world.timing.frame = 10;
    let source = ObjectId(88);
    let mut object = test_object(88);
    object.display.visuals.has_drawable = true;
    assert!(object.set_weapon_barrel_count_for_slot(0, 2));
    object.armament.firing.weapon_instances[0].current_barrel = 1;
    assert!(object.capture_pending_weapon_visual_dispatch(0, 10, None, None));
    world.add_object(object);
    let accepted = world.begin_accepted_weapon_discharge_with_effects(
        source, 0, &mut Default::default(),
    ).expect("shot accepted before replacing the slot");
    let object = world.host_object_mut(source).unwrap();
    assert!(object.replace_weapon_set_slot(0, Some(Weapon::default())));
    assert!(object.set_weapon_barrel_count_for_slot(0, 2));
    let event = world.finish_accepted_weapon_discharge(accepted);
    assert_eq!(event.fired_barrel, 1);
    assert_eq!(world.take_weapon_discharges_for_presentation(), vec![event]);
    let state = world.host_object(source).unwrap().weapon_barrel_state_for_slot(0).unwrap();
    assert_eq!((state.current_barrel, state.shots_left_on_barrel), (0, 1));
}

#[test]
fn unbound_weapon_name_cannot_import_ambient_fx_or_barrel_cadence() {
    use gamelogic::system::engine_stores::{new_world_services, with_world_services};
    use generals_sim::weapon::{WeaponDefinition, WeaponFxName};

    let services = new_world_services();
    with_world_services(&services, || {
        gamelogic::initialize_weapon_store().unwrap();
        let mut rule = WeaponDefinition::new("CollisionOnNamedSlot".into());
        rule.weapon_recoil = 5.0;
        rule.shots_per_barrel = 9;
        rule.fire_fx[0] = Some(WeaponFxName::new("WrongWorldFX"));
        gamelogic::with_weapon_store_mut(|store| store.add_weapon_template(rule)).unwrap();

        let mut object = Object::new(ThingTemplate::new("OrdinaryUnboundSlot"), ObjectId(87), Team::USA);
        object.template_mut().set_primary_weapon_name("CollisionOnNamedSlot");
        object.armament.weapon = Some(Weapon::default());
        assert!(object.capture_pending_weapon_visual_dispatch(0, 1, None, None));
        let capture = object.display.visuals.pending_weapon_visual_capture.as_ref().unwrap();
        assert!(!capture.selected_fx_is_present);
        assert_eq!(capture.recoil_amount, 0.0);
        assert_eq!(object.weapon_barrel_state_for_slot(0).unwrap().shots_per_barrel, 1);
    });
}
