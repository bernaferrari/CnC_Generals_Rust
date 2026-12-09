//! Dead Body admission is independent of its retained structure Update module.
//! C++ ActiveBody.cpp:641-649,1190-1226; structure updates finish without deletion.
use super::*;

/// Test-thread owner (hq-2qedt.20): Main worlds allocate entity epochs and
/// admit templates through WorldServices / CommonServices; bind both on this
/// thread only, without touching production admission.
fn bind_test_world() {
    if game_engine::common::common_services::try_common_services().is_none() {
        game_engine::common::common_services::install_common_services(std::sync::Arc::new(
            game_engine::common::common_services::CommonServices::new(),
        ));
    }
    if gamelogic::system::engine_stores::try_active_services().is_none() {
        gamelogic::system::engine_stores::install_services(
            gamelogic::system::engine_stores::new_world_services(),
        );
    }
    if crate::main_services::try_main_services().is_none() {
        crate::main_services::install_main_services(std::sync::Arc::new(
            crate::main_services::MainServices::new(),
        ));
    }
}

fn collapse_owner_world(delay: u32, initial_fx: &str) -> (GameLogic, ObjectId) {
    let source = format!(
        "Object SameNameCollapseProbe\n  KindOf = STRUCTURE IMMOBILE\n  Body = ActiveBody ModuleTag_Body\n    MaxHealth = 100\n  End\n  Behavior = StructureCollapseUpdate ModuleTag_Sink\n    MinBurstDelay = {delay}\n    MaxBurstDelay = {delay}\n    FXList = INITIAL {initial_fx}\n  End\nEnd\n"
    );
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "collapse-owner-world.ini")
        .unwrap();
    let definition = parser.get_definition("SameNameCollapseProbe").unwrap();
    let template =
        GameLogic::build_template_from_object_definition("SameNameCollapseProbe", definition, None);
    assert!(template.receiving_object_definition.is_some());
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .templates
        .insert("SameNameCollapseProbe".into(), template);
    // Authored templates spawn only through this world's admitted receiving
    // module content (C++ ThingFactory owns the parsed Object definition).
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "collapse-owner-world.ini".into(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    let id = world
        .create_object("SameNameCollapseProbe", Team::USA, Vec3::ZERO)
        .expect("create admitted structure in this world");
    (world, id)
}

#[test]
fn same_id_worlds_begin_collapse_from_their_admitted_definitions() {
    bind_test_world();
    let (mut first, first_id) = collapse_owner_world(66, "FX_FirstInitial");
    let (mut second, second_id) = collapse_owner_world(132, "FX_SecondInitial");
    assert_eq!(
        first_id, second_id,
        "fixture must exercise identical ObjectIds"
    );
    assert!(first.try_begin_structure_topple_instead_of_destroy(first_id));
    assert!(second.try_begin_structure_topple_instead_of_destroy(second_id));

    let first_data = first
        .host_object(first_id)
        .unwrap()
        .structure_collapse_data
        .as_ref()
        .unwrap();
    let second_data = second
        .host_object(second_id)
        .unwrap()
        .structure_collapse_data
        .as_ref()
        .unwrap();
    // C++ INI::parseDurationUnsignedInt: ceil(msec * 30 / 1000) frames.
    assert_eq!(first_data.min_burst_delay, 2);
    assert_eq!(first_data.fx_initial.as_deref(), Some("FX_FirstInitial"));
    assert_eq!(second_data.min_burst_delay, 4);
    assert_eq!(second_data.fx_initial.as_deref(), Some("FX_SecondInitial"));

    // Interleaving the independent owners leaves both runtime residuals stable.
    let first_rng = first.logic_random.clone();
    let second_rng = second.logic_random.clone();
    first
        .host_object_mut(first_id)
        .unwrap()
        .tick_structure_collapse(1, &first_rng);
    second
        .host_object_mut(second_id)
        .unwrap()
        .tick_structure_collapse(1, &second_rng);
    assert_eq!(
        first
            .host_object(first_id)
            .unwrap()
            .structure_collapse_data
            .as_ref()
            .unwrap()
            .min_burst_delay,
        2
    );
    assert_eq!(
        second
            .host_object(second_id)
            .unwrap()
            .structure_collapse_data
            .as_ref()
            .unwrap()
            .min_burst_delay,
        4
    );
}

fn lethal_owner(collapse: bool) -> (GameLogic, ObjectId, Option<ObjectId>) {
    let mut world = GameLogic::new();
    if !collapse {
        // The crushing weapon must live in this world's own WeaponStore (the
        // one its update reads), not the thread-bound test services.
        let registered = world.with_own_services(|| {
            crate::assets::ini_template_loader::register_weapons_from_ini_text(
                r#"
Weapon ToppledStructureWeapon
  PrimaryDamage = 99999
  PrimaryDamageRadius = 20
  DamageType = EXPLOSION
  DeathType = EXPLODED
End
"#
            )
        });
        assert_eq!(registered, 1);
    }
    ensure_test_player_for_team(&mut world, Team::USA);
    let mut template = ThingTemplate::new("AuthoredLethalStructure");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .set_health(100.0);
    template.authored_structure_topple = !collapse;
    if !collapse {
        let mut definition =
            crate::game_logic::host_structure_topple::definition::StructureToppleDefinition::default();
        definition.fx.weapon = "ToppledStructureWeapon".into();
        definition.fx.fx = "FX_DefaultStructureCrushing".into();
        template.structure_topple_definition = Some(Ok(std::sync::Arc::new(definition)));
    }
    template.authored_structure_collapse = collapse;
    template.energy_production = Some(10);
    template.geometry_info.authored = true;
    template.geometry_info.height = 50.0;
    template.geometry_info.major_radius = 20.0;
    template.geometry_info.minor_radius = 20.0;
    world.templates.insert(template.name.clone(), template);
    let id = world
        .create_object("AuthoredLethalStructure", Team::USA, Vec3::ZERO)
        .unwrap();
    // This control does not infer death from a template name or set HP directly.
    world.update_player_resources(0.0);
    assert_eq!(world.get_player(0).unwrap().power_produced, 10);
    let victim = if collapse {
        None
    } else {
        let mut infantry = ThingTemplate::new("StructureSweepInfantry");
        infantry
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable)
            .set_health(50.0);
        world.templates.insert(infantry.name.clone(), infantry);
        Some(
            world
                .create_object(
                    "StructureSweepInfantry",
                    Team::GLA,
                    Vec3::new(12.0, 0.0, 0.0),
                )
                .unwrap(),
        )
    };
    // apply_host_damage executes the canonical body damage path and returns its
    // lethal transition; the normal caller then dispatches the one onDie boundary.
    assert_eq!(world.apply_host_damage(id, 200.0).unwrap(), (true, false));
    assert_eq!(world.host_object(id).unwrap().health.current, 0.0);
    assert!(world.host_object(id).unwrap().status.destroyed);
    let _ = world.mark_object_for_destruction(id, None);
    assert_corpse(&world, id);
    world.update_player_resources(0.0);
    // Original onDie leaves this structure on its Team. The destructor
    // removes its energy contribution with setTeam(NULL).
    assert_eq!(world.get_player(0).unwrap().power_produced, 10);
    (world, id, victim)
}

fn assert_corpse(world: &GameLogic, id: ObjectId) {
    let object = world
        .host_object(id)
        .expect("dead body remains in its owner store");
    assert_eq!(
        object.health.current, 0.0,
        "structure admission must not heal the body"
    );
    assert!(
        object.status.destroyed,
        "body death marker is independent of physical removal"
    );
    assert!(object.status.on_die_started);
    assert!(!object.is_alive());
    assert!(world.objects_to_destroy.iter().all(|event| event.id != id));
}

fn finished(world: &GameLogic, id: ObjectId, collapse: bool) -> bool {
    let object = world.host_object(id).unwrap();
    if collapse {
        object.structure_collapse_data.as_ref().unwrap().state
            == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
    } else {
        object.structure_topple_data.as_ref().unwrap().state
            == crate::game_logic::host_structure_topple::HostStructureToppleState::Done
    }
}

fn exercise_retained_body(publish_frames: bool) {
    use crate::presentation_frame::PresentationFrame;
    bind_test_world();
    for collapse in [false, true] {
        let (mut world, id, victim) = lethal_owner(collapse);
        let mut completed = false;
        for _ in 0..800 {
            world.update();
            if publish_frames {
                world.complete_presentation_observations();
            }
            assert_corpse(&world, id);
            assert!(world.get_next_mood_target(id, true, true).is_none());
            assert_eq!(world.get_player(0).unwrap().power_produced, 10);
            completed = finished(&world, id, collapse);
            if completed {
                break;
            }
        }
        assert!(
            completed,
            "dead body must not suppress the independent Update module"
        );
        let object = world.host_object(id).unwrap();
        if collapse {
            let data = object.structure_collapse_data.as_ref().unwrap();
            assert!(data.initial_played && data.start_burst_played && data.final_played);
            assert!(
                data.pending_phase_fx.is_empty(),
                "phase output is consumed by the live driver"
            );
            assert!(object.presentation_collapse_height_offset() < -1.0);
        } else {
            let data = object.structure_topple_data.as_ref().unwrap();
            assert!(data.start_fx_played && data.done_fx_played);
            assert!(
                data.pending_fx.is_empty(),
                "topple output is consumed by the live driver"
            );
            assert!(
                data.last_crushed_location > 0.0,
                "dead structure still advances the crush sweep"
            );
            let victim = victim.unwrap();
            assert!(
                world
                    .host_object(victim)
                    .is_none_or(|body| !body.is_alive()),
                "real infantry must receive the retained corpse's crush sweep"
            );
        }
        if publish_frames {
            let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
            let corpse = frame.objects.iter().find(|row| row.id == id).unwrap();
            assert_eq!(corpse.health_current, 0.0);
            assert!(corpse.destroyed);
        }
        let _ = world.mark_object_for_destruction(id, Some(Team::GLA));
        assert_corpse(&world, id);
        world.destroy_object(id).unwrap();
        world.destroy_object(id).unwrap();
        assert_eq!(
            world
                .objects_to_destroy
                .iter()
                .filter(|event| event.id == id)
                .count(),
            1
        );
        assert_eq!(world.get_player(0).unwrap().power_produced, 10);
        world.process_destroy_list();
        assert!(world.host_object(id).is_none());
        assert_eq!(world.get_player(0).unwrap().power_produced, 0);
        if publish_frames {
            let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
            assert!(frame.objects.iter().all(|row| row.id != id));
        }
    }
}

#[test]
fn lethal_structure_body_stays_dead_while_host_update_completes() {
    crate::game_logic::game_logic::world_tick::heli_motion_tests::isolated_at(
        module_path!(),
        "lethal_structure_body_stays_dead_while_host_update_completes",
        || {
            exercise_retained_body(false);
        },
    );
}

#[test]
fn lethal_structure_corpse_is_published_until_explicit_delete() {
    crate::game_logic::game_logic::world_tick::heli_motion_tests::isolated_at(
        module_path!(),
        "lethal_structure_corpse_is_published_until_explicit_delete",
        || {
            exercise_retained_body(true);
        },
    );
}
