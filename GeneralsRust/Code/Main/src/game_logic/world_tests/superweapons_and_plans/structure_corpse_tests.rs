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


fn collapse_debris_owner_world() -> (GameLogic, ObjectId) {
    let source = r#"Object CollapseDebrisProbe
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 10
  GeometryMinorRadius = 10
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = StructureCollapseUpdate ModuleTag_Sink
    MinCollapseDelay = 0
    MaxCollapseDelay = 0
    MinBurstDelay = 66
    MaxBurstDelay = 66
    BigBurstFrequency = 4
    CollapseDamping = 0.0
    MaxShudder = 0.6
    FXList = INITIAL FX_CollapseInitial
    FXList = DELAY FX_CollapseDelay
    FXList = BURST FX_CollapseBurst
    FXList = FINAL FX_CollapseFinal
    OCL = INITIAL OCL_CollapseInitial
    OCL = DELAY OCL_CollapseDelay
    OCL = BURST OCL_CollapseBurst
    OCL = FINAL OCL_CollapseFinal
  End
End
Object GenericDebris
  KindOf = PROJECTILE
  Body = ActiveBody ModuleTag_DebrisBody
    MaxHealth = 10
    InitialHealth = 10
  End
  Behavior = PhysicsBehavior ModuleTag_DebrisPhysics
    Mass = 10
  End
  Behavior = LifetimeUpdate ModuleTag_DebrisLifetime
    MinLifetime = 3000
    MaxLifetime = 3000
  End
  Draw = W3DDebrisDraw ModuleTag_DebrisDraw
  End
End
"#;
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_object_creation_list_sources([
            r#"ObjectCreationList OCL_CollapseInitial
CreateDebris
ModelNames = InitialChunk
Count = 2
Mass = 10
Offset = 4 0 0
MinLifetime = 3000
MaxLifetime = 3000
Disposition = SEND_IT_FLYING
DispositionIntensity = 1
End
End
"#
            .to_string(),
            r#"ObjectCreationList OCL_CollapseBurst
CreateDebris
ModelNames = BurstChunk
Count = 1
Mass = 10
Offset = 6 0 0
MinLifetime = 3000
MaxLifetime = 3000
Disposition = SEND_IT_FLYING
DispositionIntensity = 1
End
End
"#
            .to_string(),
            r#"ObjectCreationList OCL_CollapseDelay
CreateDebris
ModelNames = DelayChunk
Count = 1
Mass = 10
Offset = 8 0 0
MinLifetime = 3000
MaxLifetime = 3000
Disposition = SEND_IT_FLYING
DispositionIntensity = 1
End
End
"#
            .to_string(),
            r#"ObjectCreationList OCL_CollapseFinal
CreateDebris
ModelNames = FinalChunk
Count = 1
Mass = 10
Offset = 10 0 0
MinLifetime = 3000
MaxLifetime = 3000
Disposition = SEND_IT_FLYING
DispositionIntensity = 1
End
End
"#
            .to_string(),
        ])
        .expect("collapse phase OCLs belong to this session");
    world
        .admit_object_ini_sources([("collapse-debris-world.ini".to_string(), source.to_string())])
        .expect("collapse debris object fixture admitted");
    let id = world
        .create_object(
            "CollapseDebrisProbe",
            Team::USA,
            Vec3::new(20.0, 0.0, 30.0),
        )
        .expect("create admitted collapse structure");
    (world, id)
}

fn debris_model_names(world: &GameLogic) -> Vec<String> {
    let mut names = world
        .objects
        .registered_values()
        .filter(|object| object.template_name == "GenericDebris")
        .filter_map(|object| {
            object
                .debris_draw
                .as_ref()
                .map(|draw| draw.model_name.clone())
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn collapse_phase_ocls_emit_staged_building_debris() {
    bind_test_world();
    let (mut world, id) = collapse_debris_owner_world();
    let (building, partition) = world.host_object_and_partition_mut(id).unwrap();
    building.set_orientation_with_partition_owner(0.7, partition);
    assert!(world.try_begin_structure_topple_instead_of_destroy(id));
    {
        let building = world.host_object(id).unwrap();
        assert_eq!(building.thing().template.geometry_info.height, 12.0);
        assert_eq!(
            building
                .structure_collapse_data
                .as_ref()
                .unwrap()
                .building_height,
            12.0
        );
    }

    assert_eq!(
        debris_model_names(&world),
        vec!["InitialChunk".to_string(), "InitialChunk".to_string()],
        "INITIAL OCL debris is synchronized creation at the death boundary"
    );
    let initial_positions = world
        .objects
        .registered_values()
        .filter(|object| object.template_name == "GenericDebris")
        .map(|object| object.get_position())
        .collect::<Vec<_>>();
    assert_eq!(initial_positions.len(), 2);
    assert!(
        initial_positions
            .iter()
            .all(|position| (*position - Vec3::new(24.0, 0.0, 30.0)).length() < 0.01),
        "positional CreateDebris offsets stay world-aligned from the collapsing building: {initial_positions:?}"
    );
    assert!(
        world
            .objects
            .registered_values()
            .filter(|object| object.template_name == "GenericDebris")
            .all(|object| {
                (object.get_orientation() - 0.7).abs() < 0.01
                    && object.team == crate::game_logic::Team::USA
                    && object.producer_id == Some(id)
            }),
        "each debris child keeps the building orientation, team and producer"
    );

    // Force the mid-collapse frequency roll to DELAY while preserving the
    // draw itself. Burst delay is min=max=2 frames, so the same fixed raw
    // draw leaves timing unchanged.
    world.logic_random.fix_int(1, 4, 2);
    let mut saw_burst = false;
    let mut saw_delay = false;
    let mut saw_final = false;
    let mut completed = false;
    for _ in 0..240 {
        world.update();
        let models = debris_model_names(&world);
        saw_burst |= models.iter().any(|name| name == "BurstChunk");
        saw_delay |= models.iter().any(|name| name == "DelayChunk");
        saw_final |= models.iter().any(|name| name == "FinalChunk");
        completed = world
            .host_object(id)
            .and_then(|object| object.structure_collapse_data.as_ref())
            .is_some_and(|data| {
                data.state
                    == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
            });
        if completed {
            break;
        }
    }

    assert!(completed, "fixture collapse must reach DONE");
    assert!(saw_burst, "sink start must execute the BURST OCL");
    assert!(
        saw_delay,
        "the timed frequency roll must execute the DELAY OCL"
    );
    assert!(saw_final, "completion must execute the FINAL OCL");
    let final_models = debris_model_names(&world);
    assert_eq!(
        final_models
            .iter()
            .filter(|name| name.as_str() == "InitialChunk")
            .count(),
        2,
        "INITIAL must execute exactly once through the death boundary"
    );
    assert_eq!(
        final_models
            .iter()
            .filter(|name| name.as_str() == "BurstChunk")
            .count(),
        1,
        "the coupled tick/poll owner must not double-execute sink-start BURST"
    );
    assert!(
        final_models
            .iter()
            .filter(|name| name.as_str() == "DelayChunk")
            .count()
            >= 2,
        "retail gravity leaves time for repeated timed DELAY debris before DONE"
    );
    assert_eq!(
        final_models
            .iter()
            .filter(|name| name.as_str() == "FinalChunk")
            .count(),
        1,
        "the coupled tick/poll owner must not double-execute FINAL"
    );
    let object = world.host_object(id).unwrap();
    let data = object.structure_collapse_data.as_ref().unwrap();
    assert!(data.initial_played && data.start_burst_played && data.final_played);
    assert!(data.pending_phase_ocl.is_empty());
    assert!(
        data.ocl_initial_names
            == vec!["OCL_CollapseInitial".to_string()]
            && data.ocl_burst_names == vec!["OCL_CollapseBurst".to_string()]
            && data.ocl_delay_names == vec!["OCL_CollapseDelay".to_string()]
            && data.ocl_final_names == vec!["OCL_CollapseFinal".to_string()],
        "the object's own admitted StructureCollapse module must retain every phase OCL"
    );
}


/// Retail-backed gradual-transition proof: incremental damage moves the
/// licensed `CivilianHighrise01` presentation through its authored DAMAGED
/// and REALLYDAMAGED condition meshes instead of jumping straight to
/// destruction art.
#[test]
fn retail_structure_damage_states_transition_models_gradually() {
    bind_test_world();
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");

    let id = world
        .create_object("CivilianHighrise01", Team::Neutral, Vec3::new(100.0, 0.0, 100.0))
        .expect("create admitted retail civilian highrise");

    fn presented_model(world: &mut GameLogic, id: ObjectId) -> String {
        let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(world, 0)
            .expect("presentation frame");
        frame
            .unit_render_inputs()
            .into_iter()
            .find(|input| input.id == id)
            .expect("highrise render input")
            .model_key
            .clone()
    }

    world.update();
    assert_eq!(
        presented_model(&mut world, id),
        "CBHigh01",
        "full health selects the pristine mesh"
    );

    let maximum = world.host_object(id).unwrap().health.maximum;
    world
        .host_object_mut(id)
        .unwrap()
        .internal_change_health(maximum * 0.4 - maximum);
    world.update();
    assert_eq!(
        presented_model(&mut world, id),
        "CBHigh01_D",
        "crossing the damaged threshold selects the authored DAMAGED mesh"
    );

    let current = world.host_object(id).unwrap().health.current;
    world
        .host_object_mut(id)
        .unwrap()
        .internal_change_health(maximum * 0.05 - current);
    world.update();
    assert_eq!(
        presented_model(&mut world, id),
        "CBHigh01_E",
        "crossing the really-damaged threshold selects the authored REALLYDAMAGED mesh"
    );

    // The transition is gradual in both directions: repair returns the
    // building to its less-damaged authored meshes instead of sticking at
    // the worst state ever reached.
    let current = world.host_object(id).unwrap().health.current;
    world
        .host_object_mut(id)
        .unwrap()
        .internal_change_health(maximum * 0.6 - current);
    world.update();
    assert_eq!(
        presented_model(&mut world, id),
        "CBHigh01_D",
        "healing back above the really-damaged threshold restores the DAMAGED mesh"
    );
}

/// Retail-backed end-to-end proof: the actual licensed `CivilianHighrise01`
/// definition, the actual retail `ObjectCreationList.ini` collapse chains,
/// and the production collapse/debris owners. No synthetic module values,
/// no copied fixture rows.
#[test]
fn retail_collapse_content_emits_authored_debris_end_to_end() {
    bind_test_world();
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");

    let origin = Vec3::new(100.0, 0.0, 100.0);
    let id = world
        .create_object("CivilianHighrise01", Team::Neutral, origin)
        .expect("create admitted retail civilian highrise");
    assert!(
        world.try_begin_structure_topple_instead_of_destroy(id),
        "retail StructureCollapseUpdate admits the collapse death"
    );

    // Retail CivilianBuilding.ini authored module values, converted to logic
    // frames by the production parser (500/1000ms collapse, 250/800ms burst).
    {
        let object = world.host_object(id).unwrap();
        let data = object.structure_collapse_data.as_ref().unwrap();
        assert_eq!(data.min_collapse_delay, 15);
        assert_eq!(data.max_collapse_delay, 30);
        assert_eq!(data.min_burst_delay, 8);
        assert_eq!(data.max_burst_delay, 24);
        assert_eq!(data.big_burst_frequency, 4);
        assert_eq!(data.collapse_damping, 0.0);
        assert_eq!(data.max_shudder, 0.6);
        assert_eq!(
            data.building_height, 81.0,
            "retail GeometryHeight=81 drives the completion height"
        );
        assert_eq!(
            data.ocl_initial_names,
            vec!["OCL_StructureCollapseInitial".to_string()]
        );
        assert_eq!(
            data.ocl_delay_names,
            vec!["OCL_StructureCollapseDelay".to_string()]
        );
        assert!(
            data.ocl_burst_names.is_empty(),
            "retail authors no BURST OCL; only FX"
        );
        assert_eq!(
            data.ocl_final_names,
            vec!["OCL_StructureCollapseFinal".to_string()]
        );
        assert_eq!(
            data.fx_initial_names,
            vec!["FX_StructureCollapseInitial".to_string()]
        );
        assert_eq!(
            data.fx_final_names,
            vec!["FX_StructureCollapseFinal".to_string()]
        );
    }

    // OCL_StructureCollapseInitial creates exactly one of each retail chunk
    // model at its authored world-space offset from the building position.
    let initial_offsets = [
        (6.7_f32, 2.098_f32, 2.972_f32),
        (6.824, -0.988, 2.972),
        (-7.314, -1.325, 4.546),
        (5.804, -3.499, 1.245),
        (5.815, 3.508, 1.245),
        (-7.615, -3.508, 1.245),
        (-8.281, 1.964, 3.926),
    ];
    let debris = world
        .objects
        .registered_values()
        .filter(|object| object.template_name == "GenericDebris")
        .collect::<Vec<_>>();
    assert_eq!(
        debris.len(),
        7,
        "retail INITIAL chain spawns one CVGeneric_X01..X07 chunk each"
    );
    let mut models = debris
        .iter()
        .filter_map(|object| object.debris_draw.as_ref())
        .map(|draw| draw.model_name.clone())
        .collect::<Vec<_>>();
    models.sort();
    assert_eq!(
        models,
        (1..=7)
            .map(|n| format!("CVGeneric_X0{n}"))
            .collect::<Vec<_>>(),
        "instance model overrides come from the retail ModelNames rows"
    );
    for (ox, oy, oz) in initial_offsets {
        // INI rows are Z-up; the world is Y-up, so the receiving owner swaps
        // the authored vertical/lateral lanes at the boundary.
        let expected = origin + Vec3::new(ox, oz, oy);
        assert!(
            debris.iter().any(|object| {
                (object.get_position() - expected).length() < 0.02
            }),
            "one debris chunk sits at the authored retail offset ({ox},{oy},{oz})"
        );
    }
    assert!(
        debris
            .iter()
            .all(|object| object.producer_id == Some(id) && object.team == Team::Neutral),
        "every retail chunk inherits the collapsing building as producer and team"
    );

    // GeometryHeight 81 with retail gravity leaves room for repeated timed
    // DELAY waves before the FINAL chain at completion. Debris death only
    // lowers the live count, so every increase is a genuine emission wave.
    let mut emission_waves = 0usize;
    let mut last_debris_count = 7usize;
    let mut completed = false;
    let mut mid_collapse_model = None;
    for _ in 0..240 {
        world.update();
        if mid_collapse_model.is_none()
            && world
                .host_object(id)
                .and_then(|object| object.structure_collapse_data.as_ref())
                .is_some_and(|data| {
                    data.state
                        == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Collapsing
                        && data.collapse_height_offset() < -5.0
                })
        {
            let frame =
                crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0)
                    .expect("mid-collapse presentation frame");
            mid_collapse_model = frame
                .unit_render_inputs()
                .into_iter()
                .find(|input| input.id == id)
                .map(|input| (input.model_key.clone(), input.position.y));
        }
        let debris_count = world
            .objects
            .registered_values()
            .filter(|object| object.template_name == "GenericDebris")
            .filter_map(|object| object.debris_draw.as_ref())
            .count();
        if debris_count > last_debris_count {
            emission_waves += 1;
        }
        last_debris_count = debris_count;
        completed = world
            .host_object(id)
            .and_then(|object| object.structure_collapse_data.as_ref())
            .is_some_and(|data| {
                data.state
                    == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
            });
        if completed {
            break;
        }
    }
    assert!(completed, "retail highrise collapse reaches DONE");
    assert!(
        emission_waves >= 2,
        "timed DELAY chains and the FINAL chain stage emission after INITIAL: {emission_waves} waves"
    );
    let data = world
        .host_object(id)
        .and_then(|object| object.structure_collapse_data.as_ref())
        .unwrap();
    assert!(data.initial_played && data.start_burst_played && data.final_played);
    assert!(data.pending_phase_ocl.is_empty());

    // StructureCollapseUpdate.cpp:229-247 completion: RUBBLE clears and
    // POST_COLLAPSE rises on the object bank, so the sunken really-damaged
    // mesh is replaced by the authored flattened post-collapse model.
    let post_bit = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
    let rubble_bit = crate::game_logic::host_enum_table_residual::rubble_model_bit();
    let bank = world.host_object(id).unwrap().model_condition_bits;
    assert!(
        bank & (1u128 << post_bit) != 0,
        "completion raises POST_COLLAPSE on the object bank"
    );
    assert!(
        bank & (1u128 << rubble_bit) == 0,
        "completion clears RUBBLE on the object bank"
    );
    let (mid_model, mid_y) = mid_collapse_model.expect("the sinking phase is observed");
    assert_ne!(
        mid_model.as_str(),
        "CBHigh01_R",
        "the post-collapse model is completion-bound, never early: {mid_model}"
    );
    assert!(
        mid_y < 0.0,
        "the sinking translation applies while collapsing, before the completion reset: {mid_y}"
    );
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0)
        .expect("presentation frame for the collapsed highrise");
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("collapsed highrise render input");
    assert_eq!(
        input.model_key, "CBHigh01_R",
        "CivilianHighrise01 authors POST_COLLAPSE = CBHigh01_R; the projection selects it"
    );
    // StructureCollapseUpdate.cpp:243-246 resets the instance translation at
    // completion: the flattened rubble mesh sits at ground level instead of
    // staying sunk 81 units under it with the collapsed tower.
    assert_eq!(
        input.position.y, 0.0,
        "completion resets the presentation sink so the rubble mesh is visible"
    );
}

/// Retail-backed end-to-end proof for dust escaping through openings: a
/// licensed CivilianHighrise01 collapse drives the presentation tracker, the
/// sink-depth latch progresses monotonically against the authored 81-unit
/// geometry height, and the evaluated jets vent at the perimeter across the
/// surviving storeys until the depth crushes them all.
#[test]
fn retail_collapse_vents_dust_through_openings_as_storeys_crush() {
    bind_test_world();
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");

    let id = world
        .create_object("CivilianHighrise01", Team::Neutral, Vec3::new(100.0, 0.0, 100.0))
        .expect("create admitted retail civilian highrise");
    assert!(world.try_begin_structure_topple_instead_of_destroy(id));

    let mut tracker = crate::cnc_game_engine::collapse_dust::CollapseDustTracker::default();
    let mut depths = Vec::new();
    let mut venting = None;
    let mut completed = false;
    for frame_no in 0..240u32 {
        world.update();
        let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0)
            .expect("collapse presentation frame");
        tracker.observe(&frame, &world);
        let sources = tracker.sources(frame_no);
        if let Some(source) = sources.first() {
            depths.push(source.depth);
            assert_eq!(source.height, 81.0, "the authored geometry height owns venting");
            if venting.is_none() && source.depth > 4.0 && source.depth < 70.0 {
                venting = Some(*source);
            }
        }
        completed = world
            .host_object(id)
            .and_then(|object| object.structure_collapse_data.as_ref())
            .is_some_and(|data| {
                data.state
                    == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
            });
        if completed {
            // One more observation after the completion reset: the latch must
            // not fall back, so the crushed storeys stay crushed.
            let frame =
                crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0)
                    .expect("completion presentation frame");
            tracker.observe(&frame, &world);
            depths.push(tracker.sources(frame_no).first().map(|s| s.depth).unwrap_or(0.));
            break;
        }
    }
    assert!(completed, "retail highrise collapse reaches DONE");
    assert!(depths.len() > 4, "the sinking is observed across frames");
    assert!(
        depths.windows(2).all(|w| w[1] >= w[0]),
        "the depth latch is monotonic even across the completion reset: {depths:?}"
    );
    let final_depth = *depths.last().unwrap();
    assert!(
        final_depth > 70.0,
        "the latch reaches the crushed structure depth: {final_depth}"
    );

    // The mid-sink witness vents jets at the perimeter across the surviving
    // storeys; the fully crushed latch vents nothing.
    let witness = venting.expect("a mid-collapse venting frame is observed");
    let env = generals_sim::environment::EnvSample::default();
    let t = witness.age / game_client::effects::particle_renderer::COLLAPSE_DUST_SECONDS;
    let jets = game_client::effects::particle_renderer::collapse_jets(
        &witness,
        &env,
        t,
        0.,
    );
    assert!(!jets.is_empty(), "surviving storeys vent through their openings");
    let center = witness.center;
    assert!(
        jets.iter().all(|v| {
            glam::Vec2::new(v.position[0], v.position[1]).distance(center) > 4.0
        }),
        "jets escape at the perimeter, not the core"
    );
    let highest = jets.iter().map(|v| v.position[2]).fold(0.0f32, f32::max);
    assert!(
        highest > 10.0,
        "venting reaches well up the surviving structure: {highest}"
    );
    let crushed = game_client::effects::particle_renderer::collapse_jets(
        &game_client::effects::particle_renderer::CollapseDust { depth: 81.0, ..witness },
        &env,
        t,
        0.,
    );
    assert!(crushed.is_empty(), "a fully crushed structure has no openings left");
}

/// Retail-backed end-to-end proof: faction buildings do not sink-collapse;
/// their destruction IS the authored CreateObjectDie debris storm. A licensed
/// AmericaBarracks death executes `OCL_LargeStructureDebris` through the
/// production OCL pipeline: the authored nugget counts, model families,
/// footprint/height emission volume, ballistic flight and the rest-kill /
/// sink-decay lifecycle of retail `GenericDebris`.
fn retail_barracks_world(
    rules: generals_sim::world_rules::MotionRules,
) -> (GameLogic, ObjectId) {
    bind_test_world();
    let mut world = GameLogic::new();
    world.motion_rules = rules;
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");
    let id = world
        .create_object("AmericaBarracks", Team::USA, Vec3::new(100.0, 0.0, 100.0))
        .expect("create admitted retail barracks");
    (world, id)
}

fn kill_barracks(world: &mut GameLogic, id: ObjectId) {
    assert_eq!(world.apply_host_damage(id, 99999.0).unwrap().0, true);
    let _ = world.mark_object_for_destruction(id, None);
    for _ in 0..12 {
        world.update();
    }
}

/// Debris are unattattackable pseudo-objects that spawn effectively-dead by
/// retail design, so `is_alive` is the wrong lens; roster membership is what
/// renders, and destroyed fragments leave the roster when their sink ends.
fn live_debris(world: &GameLogic) -> Vec<(Vec3, f32)> {
    world
        .objects
        .registered_values()
        .filter(|object| object.template_name == "GenericDebris")
        .filter(|object| !object.status.destroyed)
        .map(|object| (object.get_position(), object.physics_mass))
        .collect()
}

/// Enhanced-mode evidence for persistent irregular rubble: the vision rule is
/// that heavy fragments remain on the ground while fine material disperses.
/// Retail authors structural fragments at mass 15-60 and fine material at
/// 1.2-10, so the mass line separates exactly the authored families.
#[test]
fn enhanced_heavy_fragments_remain_as_irregular_persistent_wreckage() {
    let (mut world, id) = retail_barracks_world(generals_sim::world_rules::MotionRules::Enhanced);
    kill_barracks(&mut world, id);
    assert_eq!(live_debris(&world).len(), 39, "the authored storm erupts whole");

    // Let every fragment finish flying, bouncing and settling.
    for _ in 0..240 {
        world.update();
    }
    let settled = live_debris(&world);
    assert_eq!(
        settled.len(),
        39,
        "every heavy structural fragment remains instead of sinking away"
    );
    assert!(
        settled.iter().all(|(_, mass)| *mass >= 15.0),
        "every survivor is a heavy authored fragment"
    );
    assert!(
        settled.iter().all(|(p, _)| p.y > -0.5 && p.y < 3.0),
        "wreckage rests at grade rather than sinking below it"
    );
    // The wreckage field is irregular: fragments rest scattered across and
    // beyond the footprint at distinct sites, never in a uniform pattern.
    let spread_x = settled.iter().map(|(p, _)| p.x).fold(f32::INFINITY, f32::min)
        ..settled.iter().map(|(p, _)| p.x).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        spread_x.end - spread_x.start > 25.0,
        "the wreckage field spreads irregularly: {:?}",
        spread_x
    );
    let mut unique_sites = settled
        .iter()
        .map(|(p, _)| ((p.x * 2.) as i32, (p.z * 2.) as i32))
        .collect::<Vec<_>>();
    unique_sites.sort();
    unique_sites.dedup();
    assert!(
        unique_sites.len() * 2 >= settled.len(),
        "resting sites are scattered, not stacked: {} sites for {} fragments",
        unique_sites.len(),
        settled.len()
    );

    // Once settled the field is stable: nothing else is lost over minutes of
    // further play, so the site persists for the battle.
    let settled_count = settled.len();
    for _ in 0..600 {
        world.update();
    }
    assert_eq!(
        live_debris(&world).len(),
        settled_count,
        "resting wreckage never resumes the retail cleanup"
    );

    // The wreckage is ordinary serialized state: a save/load round-trip
    // keeps every fragment resting instead of reviving the rest-kill.
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let (mut restored, _) = retail_barracks_world(generals_sim::world_rules::MotionRules::Enhanced);
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert_eq!(live_debris(&restored).len(), settled_count);
    for _ in 0..120 {
        restored.update();
    }
    assert_eq!(
        live_debris(&restored).len(),
        settled_count,
        "restored wreckage persists exactly as the live field"
    );

    // Classic keeps the exact retail cleanup at the same horizon.
    let (mut classic, cid) = retail_barracks_world(generals_sim::world_rules::MotionRules::Classic);
    kill_barracks(&mut classic, cid);
    for _ in 0..420 {
        classic.update();
    }
    assert_eq!(
        live_debris(&classic).len(),
        0,
        "Classic rest-kills and sinks every fragment as retail does"
    );
}

/// The other half of the vision rule in the same Enhanced mode: the light
/// collapse chunks retail authors at mass 1.2 are fine material, and they
/// still disperse completely — persistence never swallows the collapse look.
#[test]
fn enhanced_fine_collapse_material_still_disperses() {
    bind_test_world();
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");
    let id = world
        .create_object("CivilianHighrise01", Team::Neutral, Vec3::new(100.0, 0.0, 100.0))
        .expect("create admitted retail civilian highrise");
    assert!(world.try_begin_structure_topple_instead_of_destroy(id));
    let mut most_mass = 0.0f32;
    for _ in 0..420 {
        world.update();
        most_mass = most_mass.max(
            world
                .objects
                .registered_values()
                .filter(|object| object.template_name == "GenericDebris")
                .map(|object| object.physics_mass)
                .fold(0.0, f32::max),
        );
    }
    assert!(most_mass > 0.0 && most_mass < 15.0);
    assert_eq!(
        live_debris(&world).len(),
        0,
        "mass 1.2 collapse chunks are fine material: they still disperse in Enhanced"
    );
}

/// Retail-licensed evidence: the surviving mound of a real collapsed
/// highrise is shaped by the authored geometry — height 81 pancakes to a
/// low mound that still turns drift at storey height but lets smoke that
/// has risen past the rubble clear the footprint.
#[test]
fn retail_collapsed_highrise_shapes_drift_by_surviving_geometry() {
    bind_test_world();
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");
    let center = Vec3::new(100.0, 0.0, 100.0);
    let id = world
        .create_object("CivilianHighrise01", Team::Neutral, center)
        .expect("create admitted retail civilian highrise");
    assert!(world.try_begin_structure_topple_instead_of_destroy(id));
    for _ in 0..400 {
        world.update();
    }
    let post_bit = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
    assert!(
        world.host_object(id).unwrap().model_condition_bits & (1u128 << post_bit) != 0,
        "the retail collapse must complete into POST_COLLAPSE"
    );

    let west = center - Vec3::X * 80.0;
    let east = center + Vec3::X * 80.0;
    // Authored height 81 pancakes to a mound near 12 units: drift at storey
    // height still meets surviving geometry in the middle of the footprint.
    assert!(
        !world.airflow_clear(west.with_y(5.0), east.with_y(5.0), |_| true),
        "storey-height drift is turned aside by the surviving mound"
    );
    // Smoke that has risen past the mound no longer meets the phantom tower.
    assert!(
        world.airflow_clear(west.with_y(20.0), east.with_y(20.0), |_| true),
        "risen smoke clears the mound well below the vanished roofline"
    );
    // The mound is the surviving geometry, not the whole footprint at any
    // height: before the collapse the same 20-unit path was solid tower.
    // (Proven by the intact-phase assertions in the synthetic fixture test.)
}

/// Enhanced-mode evidence for smoke responding to surviving geometry: the
/// collapsed mound is still a low obstacle that turns ground-hugging drift
/// aside, while smoke that has risen past it clears freely.
#[test]
fn surviving_rubble_still_shapes_low_smoke_drift() {
    let (mut world, id) = collapse_debris_owner_world();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let center = Vec3::new(20.0, 0.0, 30.0);
    let west = center - Vec3::X * 30.0;
    let east = center + Vec3::X * 30.0;

    // While the tower stands, its hull blocks drift at every low height.
    for _ in 0..3 {
        world.update();
    }
    assert!(!world.airflow_clear(west.with_y(2.0), east.with_y(2.0), |_| true));
    assert!(!world.airflow_clear(west.with_y(8.0), east.with_y(8.0), |_| true));

    assert!(world.try_begin_structure_topple_instead_of_destroy(id));
    // While the storeys crush, the obstacle descends with them: the path at
    // y=8 stops meeting the tower partway through the sink — before the
    // completion — because the floors that blocked it no longer survive.
    let mut cleared_at_eight = None;
    let mut completed_frame = None;
    for frame in 1..=400 {
        world.update();
        if cleared_at_eight.is_none()
            && world.airflow_clear(west.with_y(8.0), east.with_y(8.0), |_| true)
        {
            cleared_at_eight = Some(frame);
        }
        let post_bit = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
        if completed_frame.is_none()
            && world.host_object(id).is_some_and(|object| {
                object.model_condition_bits & (1u128 << post_bit) != 0
            })
        {
            completed_frame = Some(frame);
        }
        // Ground-hugging drift never passes through the footprint: first the
        // standing tower, then the descending remainder, finally the mound.
        assert!(
            !world.airflow_clear(west.with_y(0.5), east.with_y(0.5), |_| true),
            "frame {frame}: the footprint is never open at ground level"
        );
    }
    let cleared = cleared_at_eight.expect("the y=8 path opens as the tower crushes");
    let completed = completed_frame.expect("the collapse completes");
    assert!(
        cleared < completed,
        "the path opens as the surviving floors crush, before completion: cleared {cleared}, completed {completed}"
    );
    let object = world.host_object(id).expect("rubble object remains in the roster");
    let post_bit = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
    assert!(
        object.model_condition_bits & (1u128 << post_bit) != 0,
        "the collapse must complete into POST_COLLAPSE for this evidence"
    );

    // The footprint is still occupied at ground level: smoke hugging the
    // ground cannot pass straight through the mound in either direction.
    assert!(
        !world.airflow_clear(west.with_y(0.5), east.with_y(0.5), |_| true),
        "ground-hugging drift is still turned aside by the surviving rubble"
    );
    // But the obstacle is low: smoke that has risen past the mound clears
    // the footprint freely instead of meeting a phantom full-height wall.
    assert!(
        world.airflow_clear(west.with_y(8.0), east.with_y(8.0), |_| true),
        "risen smoke clears the low surviving geometry"
    );

    // Classic is exactly invariant: the collapsed object remains alive and
    // solid, so its full-height authored hull keeps blocking drift at every
    // height — the phantom-tower behavior Enhanced replaces is the baseline.
    let (mut classic, cid) = collapse_debris_owner_world();
    classic.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    assert!(classic.try_begin_structure_topple_instead_of_destroy(cid));
    for _ in 0..400 {
        classic.update();
    }
    assert!(
        !classic.airflow_clear(west.with_y(0.5), east.with_y(0.5), |_| true),
        "Classic keeps the full authored hull at ground level"
    );
    assert!(
        !classic.airflow_clear(west.with_y(8.0), east.with_y(8.0), |_| true),
        "Classic keeps the full authored hull well above the mound"
    );
}

#[test]
fn retail_structure_death_flings_authored_debris_across_the_building_volume() {
    bind_test_world();
    let mut world = GameLogic::new();
    // The lifecycle below is the exact retail contract, so this world plays
    // by Classic rules. Enhanced deliberately keeps heavy fragments resting
    // as persistent wreckage; that divergence owns its own evidence below.
    world.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .admit_receiving_module_content(crate::fixture_content::retail_receiving_content())
        .expect("licensed retail Object namespace admission");
    world
        .admit_object_creation_list_sources([crate::fixture_content::retail_ini_text(
            "ObjectCreationList.ini",
        )])
        .expect("licensed retail ObjectCreationList admission");

    let origin = Vec3::new(100.0, 0.0, 100.0);
    let id = world
        .create_object("AmericaBarracks", Team::USA, origin)
        .expect("create admitted retail barracks");
    assert_eq!(world.apply_host_damage(id, 99999.0).unwrap().0, true);
    let _ = world.mark_object_for_destruction(id, None);
    for _ in 0..12 {
        world.update();
    }

    let debris: Vec<_> = world
        .objects
        .registered_values()
        .filter(|object| object.template_name == "GenericDebris")
        .collect();
    // Retail OCL_LargeStructureDebris authors eight corner nuggets at Count=3,
    // one mid-tier nugget at Count=10 and one top nugget at Count=5: 39
    // fragments, each drawing one model from the authored ABPwrPlant families.
    assert_eq!(debris.len(), 39, "authored nugget counts produce 39 fragments");
    let models = debris_model_names(&world);
    assert_eq!(models.len(), 39);
    assert!(
        models
            .iter()
            .all(|name| name.starts_with("ABPwrPlant_d")),
        "every fragment draws an authored structure-debris model: {models:?}"
    );
    assert!(
        models.iter().any(|name| name.starts_with("ABPwrPlant_d0"))
            && models.iter().any(|name| name.starts_with("ABPwrPlant_d2")),
        "the small-chunk and large-panel families both appear: {models:?}"
    );
    assert!(
        debris
            .iter()
            .all(|object| object.producer_id == Some(id)),
        "every fragment inherits the dying barracks as its producer"
    );

    // The emission volume is the building itself: fragments erupt across the
    // footprint corners and at graduated heights, never from a single point.
    let positions: Vec<Vec3> = debris.iter().map(|object| object.get_position()).collect();
    let min_x = positions.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let max_x = positions.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let min_z = positions.iter().map(|p| p.z).fold(f32::INFINITY, f32::min);
    let max_z = positions.iter().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max);
    let max_y = positions.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_x - min_x > 20.0 && max_z - min_z > 20.0,
        "fragments span the footprint rather than erupting from one point: x {min_x}..{max_x} z {min_z}..{max_z}"
    );
    assert!(
        max_y > 20.0,
        "the authored upper tiers erupt high in the building volume: {max_y}"
    );

    // The lifecycle is the retail GenericDebris contract: ballistic flight,
    // bouncing, kill-on-rest, then the slow-death sink. Nothing persists
    // forever; persistence belongs to the rubble rows.
    let mut last_count = debris.len();
    let mut saw_resting_sink = false;
    let mut frames_to_empty = None;
    for batch in 0..8 {
        for _ in 0..60 {
            world.update();
        }
        let remaining: Vec<_> = world
            .objects
            .registered_values()
            .filter(|object| object.template_name == "GenericDebris")
            .collect();
        if remaining
            .iter()
            .any(|object| object.get_position().y < -0.5)
        {
            saw_resting_sink = true;
        }
        if remaining.len() < last_count {
            last_count = remaining.len();
        }
        if remaining.is_empty() {
            frames_to_empty = Some(12 + (batch + 1) * 60);
            break;
        }
    }
    assert!(
        saw_resting_sink,
        "rested fragments sink below grade before destruction"
    );
    assert!(
        frames_to_empty.is_some(),
        "every fragment completes its rest-kill and slow-death lifecycle"
    );
}

#[test]
fn save_restore_mid_collapse_continues_phase_ocl_debris() {
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    bind_test_world();
    let (mut world, id) = collapse_debris_owner_world();
    assert!(world.try_begin_structure_topple_instead_of_destroy(id));
    world.update();
    assert!(
        debris_model_names(&world)
            .iter()
            .any(|name| name == "BurstChunk"),
        "save starts after sink-start debris but before collapse completion"
    );
    assert!(
        debris_model_names(&world)
            .iter()
            .all(|name| name != "FinalChunk")
    );

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let (mut restored, restored_id) = collapse_debris_owner_world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored_id, id);
    assert_eq!(debris_model_names(&restored), debris_model_names(&world));
    let saved_collapse = restored
        .host_object(id)
        .and_then(|object| object.structure_collapse_data.as_ref())
        .expect("restored collapse runtime");
    assert_eq!(
        saved_collapse.ocl_final_names,
        vec!["OCL_CollapseFinal".to_string()]
    );
    assert!(saved_collapse.pending_phase_ocl.is_empty());

    for _ in 0..30 {
        world.update();
        restored.update();
    }
    assert_eq!(debris_model_names(&restored), debris_model_names(&world));
    assert!(
        debris_model_names(&restored)
            .iter()
            .any(|name| name == "FinalChunk"),
        "the restored collapse must execute its remaining FINAL OCL"
    );
    let post_bit = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
    let rubble_bit = crate::game_logic::host_enum_table_residual::rubble_model_bit();
    for owner in [&world, &restored] {
        assert!(
            owner
                .host_object(id)
                .and_then(|object| object.structure_collapse_data.as_ref())
                .is_some_and(|data| {
                    data.state
                        == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
                })
        );
        let bank = owner.host_object(id).unwrap().model_condition_bits;
        assert!(
            bank & (1u128 << post_bit) != 0,
            "completion raises POST_COLLAPSE in live and restored worlds alike"
        );
        assert!(bank & (1u128 << rubble_bit) == 0);
    }

    // A post-completion save must round-trip the event-driven bank: unlike
    // DAMAGED/REALLYDAMAGED, POST_COLLAPSE cannot be re-derived from health.
    let post_snapshot = builder.create_world_snapshot(&world).unwrap();
    let post_encoded = generals_save::codec::encode(&post_snapshot).unwrap();
    let post_decoded = decode_bincode_world_snapshot(&post_encoded).unwrap();
    let (mut completed_world, completed_id) = collapse_debris_owner_world();
    builder
        .restore_from_snapshot(&post_decoded, &mut completed_world)
        .unwrap();
    assert_eq!(completed_id, id);
    let bank = completed_world.host_object(id).unwrap().model_condition_bits;
    assert!(
        bank & (1u128 << post_bit) != 0,
        "POST_COLLAPSE survives a post-completion save/load round-trip"
    );
    assert!(bank & (1u128 << rubble_bit) == 0);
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
            // StructureCollapseUpdate.cpp:243-246 resets the instance
            // translation at completion: the flattened POST_COLLAPSE mesh sits
            // at ground level while the machine height stays clamped at the
            // tower depth (fixture GeometryHeight = 50).
            assert_eq!(
                object.presentation_collapse_height_offset(),
                0.0,
                "completion resets the presentation sink so the rubble mesh is visible"
            );
            assert!(
                (data.collapse_height_offset() - -data.building_height).abs() < 1e-3,
                "machine height stays clamped at the template-geometry depth: {}",
                data.collapse_height_offset()
            );
            let post = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
            assert!(
                object.model_condition_bits & (1u128 << post) != 0,
                "the lethal collapse path raises POST_COLLAPSE at completion"
            );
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

#[test]
fn enhanced_collapse_opens_the_footprint_as_rubble_while_classic_waits_for_removal() {
    use crate::game_logic::host_structure_collapse::HostStructureCollapseState;
    use generals_sim::world_rules::MotionRules;
    bind_test_world();
    for rules in [MotionRules::Classic, MotionRules::Ambient, MotionRules::Enhanced] {
        let (mut world, id) = collapse_owner_world(0, "FX_Probe");
        world.motion_rules = rules;
        assert!(world.try_begin_structure_topple_instead_of_destroy(id));
        let mut released = None;
        for _ in 0..120 {
            world.update();
            let Some(data) = world
                .host_object(id)
                .and_then(|o| o.structure_collapse_data.as_ref())
            else {
                break;
            };
            if data.state == HostStructureCollapseState::Collapsing {
                released = Some(data.nav_released);
                break;
            }
        }
        let released = released.expect("the structure begins to collapse");
        assert_eq!(released, rules.enhanced(), "{rules:?}");
        if rules.enhanced() {
            let grid = &world.pathfinding_system.grid;
            let cell = grid.world_to_grid(world.host_object(id).unwrap().get_position());
            assert_eq!(
                grid.cell_type(cell),
                generals_sim::pathfinding::PathfindCellType::Rubble,
                "routes may cross the falling building's rubble"
            );
        }
    }
}

#[test]
fn enhanced_buildings_slump_away_from_the_blow_and_classic_sinks_straight_down() {
    use crate::game_logic::host_structure_collapse::{
        HostStructureCollapseData, HostStructureCollapseState,
    };
    use generals_sim::world_rules::MotionRules;
    bind_test_world();
    for rules in [MotionRules::Classic, MotionRules::Ambient, MotionRules::Enhanced] {
        let (mut world, id) = collapse_owner_world(0, "FX_Probe");
        world.motion_rules = rules;
        let attacker = world
            .create_object("SameNameCollapseProbe", Team::USA, Vec3::new(-60.0, 0.0, 0.0))
            .unwrap();
        world.host_object_mut(id).unwrap().last_damage_source = Some(attacker);
        if !rules.enhanced() {
            let origin = world.host_object(id).unwrap().get_position();
            world.note_section_damage(id, origin + Vec3::Z * 10., 100.);
        }
        assert!(world.try_begin_structure_topple_instead_of_destroy(id));
        let mut fall = None;
        for _ in 0..120 {
            world.update();
            let data = world.host_object(id).unwrap().structure_collapse_data.as_ref().unwrap();
            if data.state == HostStructureCollapseState::Collapsing {
                fall = Some(data.fall_dir);
                break;
            }
        }
        let fall = fall.expect("the structure begins to collapse");
        if rules.enhanced() {
            let [x, z] = fall.expect("an attacker on record sets the fall");
            assert!((x - 1.0).abs() < 1e-4 && z.abs() < 1e-4, "{x},{z}");
        } else {
            assert_eq!(fall, None, "the footprint stays fixed");
            let obj = world.host_object_mut(id).unwrap();
            let data = obj.structure_collapse_data.as_mut().unwrap();
            data.building_height = 40.;
            data.current_height = -20.;
            let [x, z] = obj.presentation_collapse_lean();
            assert_eq!(x, 0.);
            assert_eq!(z, if rules.environment() { 0.09 } else { 0. });
            assert_eq!(
                obj.structure_collapse_data.as_ref().unwrap().slump_offset(),
                (0., 0.)
            );
        }
    }
    let mut data = HostStructureCollapseData {
        state: HostStructureCollapseState::Collapsing,
        building_height: 40.0,
        current_height: -20.0,
        ..Default::default()
    };
    assert_eq!(data.slump_offset(), (0.0, 0.0));
    data.fall_dir = Some([0.0, 1.0]);
    assert_eq!(data.slump_offset(), (0.0, 4.0));
    assert!((data.lean_radians() - 0.09).abs() < 1e-6, "half sunk, half the ten-degree lean");
    data.state = HostStructureCollapseState::Done;
    assert_eq!(data.slump_offset(), (0.0, 0.0), "rubble settles on the footprint");
    assert_eq!(data.lean_radians(), 0.0);
}
