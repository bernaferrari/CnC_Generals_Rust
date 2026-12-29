use super::*;

fn authored_die_template(name: &str, die_class: &str) -> crate::game_logic::ThingTemplate {
    use crate::game_logic::{KindOf, ThingTemplate};
    let source = format!(
        "Object {name}\n  KindOf = STRUCTURE\n  Behavior = {die_class} ModuleTag_{die_class}\n  End\nEnd\n"
    );
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "authored-die-fixture.ini")
        .unwrap();
    let definition = parser.get_definition(name).unwrap().clone();
    let mut template =
        GameLogic::build_template_from_object_definition(name, &definition, None);
    template.set_health(1000.0);
    template.add_kind_of(KindOf::Structure);
    template
}

fn admit_death_module_fixture_objects(logic: &mut GameLogic) {
    let source = r#"
Object Dam
  KindOf = STRUCTURE
  Body = ActiveBody DamBody
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = DamDie ModuleTag_Dam
  End
End
Object WaveGuide
  KindOf = WAVEGUIDE
  Body = ActiveBody WaveBody
    MaxHealth = 1
    InitialHealth = 1
  End
End
Object WaveGuide1
  KindOf = WAVEGUIDE
  Body = ActiveBody WaveBody
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object TestTank
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody TankBody
    MaxHealth = 200
    InitialHealth = 200
  End
End
Object TechOilDerrick
  KindOf = STRUCTURE
  Body = ActiveBody OilBody
    MaxHealth = 500
    InitialHealth = 500
  End
  Behavior = KeepObjectDie ModuleTag_Keep
  End
End
"#;
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "death-module-fixtures.ini".to_owned(),
                source.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
}

#[test]
fn wave_guide_moves_and_damages_after_dam_die() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let dam = authored_die_template("Dam", "DamDie");
    logic.definitions.templates.insert("Dam".into(), dam);
    let mut wg = ThingTemplate::new("WaveGuide");
    wg.set_health(1.0);
    wg.add_kind_of(KindOf::WaveGuide);
    logic.definitions.templates.insert("WaveGuide".into(), wg);
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(200.0);
    tank.add_kind_of(KindOf::Vehicle);
    tank.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("TestTank".into(), tank);
    admit_death_module_fixture_objects(&mut logic);

    let dam_id = logic
        .create_object("Dam", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let wg_id = logic
        .create_object("WaveGuide", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic
        .objects
        .get_mut(&wg_id)
        .unwrap()
        .status
        .disabled.default = true;
    logic.set_fixture_object_orientation(wg_id, 0.0); // +X
    let tank_id = logic
        .create_object("TestTank", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();

    // An installed ToppleUpdate is sufficient even without a prop-like name.
    // Keep the fixture alive through the same water damage so we can inspect it.
    use crate::game_logic::host_topple::{
        HostToppleData, HostToppleState, TOPPLE_OPTIONS_NO_BOUNCE, TOPPLE_OPTIONS_NO_FX,
    };
    let mut prop = ThingTemplate::new("Marker");
    prop.set_health(200_000.);
    let prop_id = crate::game_logic::ObjectId(999);
    let mut marker = crate::game_logic::Object::new(prop, prop_id, Team::Neutral);
    marker.set_position(glam::Vec3::new(30., 0., 3.));
    marker.display.collapse.topple_data = Some(Box::new(HostToppleData::default()));
    logic.objects.insert(prop_id, marker);

    let _ = logic.mark_object_for_destruction(dam_id, None);
    assert!(!logic.objects.get(&wg_id).unwrap().status.disabled.default);
    assert!(logic.objects.get(&wg_id).unwrap().display.collapse.wave_guide_data.is_some());

    // Advance past WaveDelay (~23 frames) + motion into tank.
    for _ in 0..40 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_wave_guides();
    }
    let tank = logic.objects.get(&tank_id);
    assert!(
        tank.map(|t| !t.is_alive() || t.active_body_ledger.health.current <= 0.0 || t.status.destroyed)
            .unwrap_or(true),
        "wave must flood-damage nearby tank"
    );
    let marker = &logic.objects[&prop_id];
    assert!(marker.status.wet);
    let fall = marker.display.collapse.topple_data.as_ref().unwrap();
    assert_eq!(fall.state, HostToppleState::Falling);
    assert_eq!(fall.options, TOPPLE_OPTIONS_NO_BOUNCE | TOPPLE_OPTIONS_NO_FX);
    assert!(fall.dir_x > 0. && fall.dir_y > 0.);
    // Wave moved +X
    let wp = logic.objects.get(&wg_id).unwrap().get_position();
    assert!(wp.x > 1.0, "waveguide must advance along facing");
}

#[test]
fn wave_guide_pushes_add_water_velocity_onto_grid_queue() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    // Observe the same synchronous receiving capability used by the native
    // update route; a standalone update intentionally has no terrain receiver.
    #[derive(Default)]
    struct WaterReceiver(Vec<(f32, f32, f32, f32)>);
    impl crate::game_logic::script_presentation::NativeTerrainEffects for WaterReceiver {
        fn oversize_terrain(&mut self, _: i32) {}
        fn remove_for_construction(&mut self, _: [f32; 3], _: f32, _: f32, _: bool, _: f32) {}
        fn placement_bib(&mut self, _: u32, _: glam::Mat4, _: f32, _: f32, _: bool) {}
        fn retain_placement_bibs(&mut self, _: &[u32]) {}
        fn clear_placement_bibs(&mut self) {}
        fn add_water_velocity(&mut self, x: f32, y: f32, velocity: f32, height: f32) {
            self.0.push((x, y, velocity, height));
        }
        fn add_scorch(&mut self, _: [f32; 3], _: f32, _: i32) {}
        fn accepted_height(&mut self, _: generals_sim::terrain::TerrainHeightChange) {}
        fn water_state(&mut self, _: &generals_sim::terrain::WaterGridState) {}
    }
    let mut terrain = WaterReceiver::default();
    let mut logic = GameLogic::new();
    let dam = authored_die_template("Dam", "DamDie");
    logic.definitions.templates.insert("Dam".into(), dam);
    let mut wg = ThingTemplate::new("WaveGuide1");
    wg.set_health(100.0);
    wg.add_kind_of(KindOf::WaveGuide);
    logic.definitions.templates.insert("WaveGuide1".into(), wg);
    admit_death_module_fixture_objects(&mut logic);
    let dam_id = logic
        .create_object("Dam", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let wg_id = logic
        .create_object("WaveGuide1", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic.set_fixture_object_orientation(wg_id, 0.0);
    logic
        .objects
        .get_mut(&wg_id)
        .unwrap()
        .status
        .disabled.default = true;
    let _ = logic.mark_object_for_destruction(dam_id, None);
    for _ in 0..30 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_wave_guides_with_effects(&mut crate::game_logic::ScriptPresentationEffects {
            terrain: Some(&mut terrain),
            ..Default::default()
});
    }
    let impulses = terrain.0;
    assert!(
        !impulses.is_empty(),
        "Dam flood WaveGuide must push leftover addWaterVelocity"
    );
    assert!(
        impulses
            .iter()
            .any(|(_, _, v, h)| *v > 0.0 && (*h - 40.0).abs() < 0.01),
        "impulses must carry WaterVelocity + PreferredHeight: {impulses:?}"
    );
}

#[test]
fn terrorist_name_without_authored_die_module_does_not_splash() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("GLAInfantryTerrorist");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("GLAInfantryTerrorist".into(), t);
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(200.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("TestTank".into(), tank);

    let terror_id = logic
        .create_object(
            "GLAInfantryTerrorist",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let tank_id = logic
        .create_object("TestTank", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    logic.objects.get_mut(&terror_id).unwrap().active_body_ledger.health.current = 0.0;
    logic
        .objects_to_destroy
        .push_back(DestructionEvent::after_death(terror_id, None));
    logic.process_destroy_list();
    let tank = logic.objects.get(&tank_id);
    assert_eq!(
        tank.map(|t| t.active_body_ledger.health.current),
        Some(200.0),
        "C++ FireWeaponWhenDeadBehavior requires authored module content; the name alone is inert"
    );
}

#[test]
fn keep_object_die_defers_destroy() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Oil peels skip StructureTopple residual and use KeepObjectDie directly.
    let t = authored_die_template("TechOilDerrick", "KeepObjectDie");
    logic.definitions.templates.insert("TechOilDerrick".into(), t);
    admit_death_module_fixture_objects(&mut logic);
    let id = logic
        .create_object(
            "TechOilDerrick",
            Team::Neutral,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .unwrap();
    let _ = logic.mark_object_for_destruction(id, None);
    let obj = logic.objects.get(&id).expect("rubble remains");
    assert!(obj.status.death.keep_as_rubble);
    assert!(obj.status.effectively_dead);
    assert!(!obj.status.destroyed);
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id));
}

#[test]
fn dam_die_enables_waveguides() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let dam = authored_die_template("Dam", "DamDie");
    logic.definitions.templates.insert("Dam".into(), dam);
    let mut wg = ThingTemplate::new("WaveGuide1");
    wg.set_health(100.0);
    wg.add_kind_of(KindOf::WaveGuide);
    logic.definitions.templates.insert("WaveGuide1".into(), wg);
    admit_death_module_fixture_objects(&mut logic);
    let dam_id = logic
        .create_object("Dam", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let wg_id = logic
        .create_object("WaveGuide1", Team::Neutral, glam::Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    logic
        .objects
        .get_mut(&wg_id)
        .unwrap()
        .status
        .disabled.default = true;
    assert!(logic.objects.get(&wg_id).unwrap().is_disabled());
    let _ = logic.mark_object_for_destruction(dam_id, None);
    assert!(!logic.objects.get(&wg_id).unwrap().status.disabled.default);
    assert!(!logic.objects.get(&wg_id).unwrap().is_disabled());
}

#[test]
fn wave_guide_starts_disabled_until_dam_die() {
    // C++ WaveGuideUpdate.cpp:101 m_needDisable; update:739-743 setDisabled(DISABLED_DEFAULT).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let dam = authored_die_template("Dam", "DamDie");
    logic.definitions.templates.insert("Dam".into(), dam);
    let mut wg = ThingTemplate::new("WaveGuide1");
    wg.set_health(100.0);
    wg.add_kind_of(KindOf::WaveGuide);
    logic.definitions.templates.insert("WaveGuide1".into(), wg);
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(200.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("TestTank".into(), tank);
    admit_death_module_fixture_objects(&mut logic);
    let dam_id = logic
        .create_object("Dam", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let wg_id = logic
        .create_object("WaveGuide1", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic.set_fixture_object_orientation(wg_id, 0.0);
    let tank_id = logic
        .create_object("TestTank", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let _ = logic.update_wave_guides();
    assert!(
        logic.objects.get(&wg_id).unwrap().status.disabled.default,
        "waveguide first tick must set DISABLED_DEFAULT"
    );
    let start = logic.objects.get(&wg_id).unwrap().get_position();
    for _ in 0..40 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_wave_guides();
    }
    let mid = logic.objects.get(&wg_id).unwrap().get_position();
    assert!(
        (mid.x - start.x).abs() < 0.01,
        "disabled waveguide must not flood before dam death"
    );
    assert!(
        logic
            .objects
            .get(&tank_id)
            .map(|t| t.is_alive() && t.active_body_ledger.health.current > 199.0)
            .unwrap_or(false),
        "tank must not take flood damage before DamDie"
    );
    let _ = logic.mark_object_for_destruction(dam_id, None);
    assert!(!logic.objects.get(&wg_id).unwrap().status.disabled.default);
}

#[test]
fn wave_guide_plays_dambreak_loop_and_random_splash() {
    // C++ WaveGuideUpdate.cpp:138-140 startMoving TheAudio LoopingSound;
    // :790-795 splash roll GameLogicRandomValue(1,100) > frequency.
    use crate::game_logic::host_wave_guide::{WAVE_LOOPING_SOUND, WAVE_RANDOM_SPLASH_SOUND};
    use crate::game_logic::{KindOf, Team};
    let mut logic = GameLogic::new();
    let source = r#"
Object Dam
  KindOf = STRUCTURE
  Body = ActiveBody DamBody
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = DamDie ModuleTag_Dam
  End
End
Object WaveGuide
  KindOf = WAVEGUIDE
  Body = ActiveBody WaveBody
    MaxHealth = 1
    InitialHealth = 1
  End
  Behavior = WaveGuideUpdate ModuleTag_Wave
    LoopingSound = DamBreakWaveLoop
    RandomSplashSound = WaveRandomSplash
    RandomSplashSoundFrequency = 0
  End
End
"#;
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(source, "wave-audio.ini").unwrap();
    let mut wg = GameLogic::build_template_from_object_definition(
        "WaveGuide",
        parser.get_definition("WaveGuide").unwrap(),
        None,
    );
    wg.set_health(1.0);
    wg.add_kind_of(KindOf::WaveGuide);
    assert_eq!(
        wg.audio.wave_guide_audio
            .as_ref()
            .unwrap()
            .random_splash_sound_frequency,
        0
    );
    let expected_audio = wg.audio.wave_guide_audio.clone();
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "wave-audio.ini".to_owned(),
                source.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    assert_eq!(
        logic.definitions.templates["WaveGuide"].audio.wave_guide_audio,
        expected_audio
    );
    assert_eq!(logic.definitions.templates["WaveGuide"].body.max_health, 1.0);
    assert_eq!(logic.definitions.templates["Dam"].body.max_health, 1000.0);
    let dam_id = logic
        .create_object("Dam", Team::Neutral, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let wg_id = logic
        .create_object("WaveGuide", Team::Neutral, glam::Vec3::new(500.0, 0.0, 0.0))
        .unwrap();
    logic
        .objects
        .get_mut(&wg_id)
        .unwrap()
        .status
        .disabled.default = true;
    logic.set_fixture_object_orientation(wg_id, 0.0);
    logic.queued_audio_events.clear();
    let _ = logic.update_wave_guides();
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != WAVE_LOOPING_SOUND
                && e.event_type != WAVE_RANDOM_SPLASH_SOUND),
        "disabled waveguide must stay silent: {:?}",
        logic.queued_audio_events
    );
    let _ = logic.mark_object_for_destruction(dam_id, None);
    // Simulate WaveGuide1 last waypoint so dest-check does not eat the wave
    // on the first moving tick (C++ PATH_EXTRA_DISTANCE).
    if let Some(wg) = logic
        .objects
        .get_mut(&wg_id)
        .and_then(|o| o.display.collapse.wave_guide_data.as_mut())
    {
        wg.final_destination = Some((5000.0, 0.0));
        wg.initialized = true;
    }
    logic.queued_audio_events.clear();
    let mut saw_loop = false;
    let mut saw_splash = false;
    for _ in 0..80 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_wave_guides();
        if logic.queued_audio_events.iter().any(|e| {
            e.event_type == WAVE_LOOPING_SOUND && e.object_id == Some(wg_id) && e.is_looping
        }) {
            saw_loop = true;
        }
        if logic.queued_audio_events.iter().any(|e| {
            e.event_type == WAVE_RANDOM_SPLASH_SOUND && e.object_id == Some(wg_id) && !e.is_looping
        }) {
            saw_splash = true;
        }
    }
    assert!(
        saw_loop,
        "startMoving must queue authored DamBreakWaveLoop: {:?}",
        logic.queued_audio_events
    );
    assert!(
        saw_splash,
        "moving tick must queue WaveRandomSplash at authored zero frequency: {:?}",
        logic.queued_audio_events
    );
}

#[test]
fn authored_wave_audio_is_owner_local_at_strict_due_boundaries() {
    use crate::game_logic::host_wave_guide::HostWaveGuideData;
    fn admitted(frequency: i32, suffix: &str) -> (GameLogic, ObjectId) {
        let mut parser = crate::assets::IniParser::new();
        parser.parse_ini_content(&format!("Object WaveGuide\n KindOf = WAVEGUIDE\n Behavior = WaveGuideUpdate ModuleTag_Wave\n LoopingSound = Loop{suffix}\n RandomSplashSound = Splash{suffix}\n RandomSplashSoundFrequency = {frequency}\n End\nEnd\n"), "owned-wave-audio.ini").unwrap();
        let template = GameLogic::build_template_from_object_definition(
            "WaveGuide",
            parser.get_definition("WaveGuide").unwrap(),
            None,
        );
        let encoded = serde_json::to_vec(&template).unwrap();
        let restored: ThingTemplate = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.audio.wave_guide_audio, template.audio.wave_guide_audio);
        assert_eq!(
            restored
                .audio.wave_guide_audio
                .as_ref()
                .unwrap()
                .random_splash_sound_frequency,
            frequency
        );
        let mut logic = GameLogic::new();
        logic.definitions.templates.insert("WaveGuide".into(), restored);
        let id = logic
            .create_object("WaveGuide", Team::Neutral, glam::Vec3::new(500.0, 0.0, 0.0))
            .unwrap();
        let object = logic.objects.get_mut(&id).unwrap();
        object.status.disabled.default = false;
        object.display.collapse.wave_guide_data = Some(Box::new(HostWaveGuideData {
            active_frame: 1,
            initialized: true,
            final_destination: Some((5000.0, 0.0)),
            splash_sound_frame: 100,
            ..Default::default()
        }));
        (logic, id)
    }
    let (mut a, aid) = admitted(0, "A");
    let (mut b, bid) = admitted(100, "B");
    assert_eq!(
        aid, bid,
        "same original ID must not discover another world's definition"
    );
    for frame in [115, 116, 131, 132] {
        for (logic, id, suffix, frequency) in [(&mut a, aid, "A", 0), (&mut b, bid, "B", 100)] {
            logic.queued_audio_events.clear();
            logic.timing.frame = frame;
            let _ = logic.update_wave_guides();
            let expected_loop = format!("Loop{suffix}");
            let expected_splash = format!("Splash{suffix}");
            assert_eq!(
                logic
                    .queued_audio_events
                    .iter()
                    .filter(|event| event.event_type == expected_loop
                        && event.object_id == Some(id)
                        && event.is_looping)
                    .count(),
                usize::from(frame == 115)
            );
            assert_eq!(
                logic
                    .queued_audio_events
                    .iter()
                    .filter(|event| event.event_type == expected_splash
                        && event.object_id == Some(id)
                        && !event.is_looping)
                    .count(),
                usize::from(frequency == 0 && (frame == 116 || frame == 132))
            );
            assert!(
                logic
                    .queued_audio_events
                    .iter()
                    .all(|event| event.event_type == expected_loop
                        || event.event_type == expected_splash)
            );
            assert_eq!(
                logic.objects[&id]
                    .display.collapse.wave_guide_data
                    .as_ref()
                    .unwrap()
                    .splash_sound_frame,
                match frame {
                    115 => 100,
                    116 | 131 => 116,
                    _ => 132,
                }
            );
        }
    }
    b.reset();
    drop(b);
    a.queued_audio_events.clear();
    a.timing.frame = 148;
    let _ = a.update_wave_guides();
    assert_eq!(a.queued_audio_events.len(), 1);
    assert_eq!(a.queued_audio_events[0].event_type, "SplashA");
    assert_eq!(a.queued_audio_events[0].object_id, Some(aid));
}

#[test]
fn wave_audio_constructor_and_absent_module_do_not_invent_retail_events() {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content("Object WaveGuide\n KindOf = WAVEGUIDE\n Behavior = WaveGuideUpdate ModuleTag_Wave\n End\nEnd\nObject NamedWaveGuideOnly\n KindOf = WAVEGUIDE\nEnd\n", "empty-wave-audio.ini").unwrap();
    let module = GameLogic::build_template_from_object_definition(
        "WaveGuide",
        parser.get_definition("WaveGuide").unwrap(),
        None,
    );
    let audio = module.audio.wave_guide_audio.unwrap();
    assert_eq!(audio.random_splash_sound_frequency, 0);
    assert!(audio.looping_sound.is_empty());
    assert!(audio.random_splash_sound.is_empty());
    let named = GameLogic::build_template_from_object_definition(
        "NamedWaveGuideOnly",
        parser.get_definition("NamedWaveGuideOnly").unwrap(),
        None,
    );
    assert!(named.audio.wave_guide_audio.is_none());
}
