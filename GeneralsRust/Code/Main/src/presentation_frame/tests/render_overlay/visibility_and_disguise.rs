use super::*;

#[test]
fn viewer_relative_stealth_matches_cxx_allies_and_inactive_local_rules() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 7;
    let mut allied = Player::new(1, Team::China, "Allied", false);
    allied.alliance_team = 7;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 8;
    logic.add_player(local);
    logic.add_player(allied);
    logic.add_player(enemy);

    let mut template = ThingTemplate::new("ViewerRelativeStealthUnit");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("ViewerRelativeStealthUnit".into(), template);
    let allied_id = logic
        .create_object(
            "ViewerRelativeStealthUnit",
            Team::China,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("allied object");
    let enemy_id = logic
        .create_object(
            "ViewerRelativeStealthUnit",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("enemy object");
    for (id, owner) in [(allied_id, 1), (enemy_id, 2)] {
        let object = logic.host_object_mut(id).expect("host object");
        object.owner_player_id = Some(owner);
        object.status.stealthed = true;
        object.status.detected = false;
        object.apply_stealth_update_pulse(&crate::game_logic::object::StealthUpdateData::default());
    }

    let active = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let active_allied = active
        .objects
        .iter()
        .find(|object| object.id == allied_id)
        .expect("allied frozen object");
    let active_enemy = active
        .objects
        .iter()
        .find(|object| object.id == enemy_id)
        .expect("enemy frozen object");
    assert!(active_allied.stealth.effectively_stealthed && active_enemy.stealth.effectively_stealthed);
    assert!(
        !active.local_viewer_hides_stealthed(active_allied)
            && active.local_viewer_hides_stealthed(active_enemy),
        "C++ StealthUpdate keeps allied stealth visible and hides an undetected non-ally"
    );
    let active_inputs = active.unit_render_inputs();
    assert!(active_inputs.iter().any(|input| input.id == allied_id));
    assert!(
        !active_inputs.iter().any(|input| input.id == enemy_id),
        "the scene sync and ordinary WGPU mesh gate share the same invisible-enemy decision"
    );
    let allied_input = active_inputs
        .iter()
        .find(|input| input.id == allied_id)
        .expect("allied translucent input");
    let expected_allied = logic
        .host_object(allied_id)
        .map(|o| o.display.appearance.camo_friendly_opacity)
        .unwrap_or(1.0);
    assert!(
        (allied_input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON
            && (allied_input.presentation_opacity - expected_allied).abs() < 0.001,
        "C++ VISIBLE_FRIENDLY uses host StealthUpdate pulse opacity"
    );

    logic
        .get_object_mut(allied_id)
        .expect("allied object")
        .status
        .detected = true;
    let detected_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let detected_input = detected_frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == allied_id)
        .expect("detected friendly stealth remains renderable");
    let expected_detected = logic
        .host_object(allied_id)
        .map(|o| o.display.appearance.camo_friendly_opacity)
        .unwrap_or(1.0);
    assert!(
        (detected_input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON
            && (detected_input.presentation_opacity - expected_detected).abs() < 0.001,
        "C++ VISIBLE_FRIENDLY_DETECTED keeps the same host pulse"
    );

    let mut dead_enemy = active_enemy.clone();
    dead_enemy.vision.drawable_shroud.effectively_dead = true;
    assert!(
        !active.local_viewer_hides_stealthed(&dead_enemy),
        "C++ StealthUpdate returns StealthLook::None before evaluating relations for dead objects"
    );

    logic.get_player_mut(1).expect("allied player").is_alive = false;
    let dead_allied_owner = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let allied_object = dead_allied_owner
        .objects
        .iter()
        .find(|object| object.id == allied_id)
        .expect("allied frozen object with a dead owner");
    assert!(
        !dead_allied_owner.local_viewer_hides_stealthed(allied_object),
        "C++ Team::getRelationship does not make an allied object invisible because its owner died"
    );

    // C++ forces an inactive observer/dead local player to ALLIES for this
    // visual relationship. Do not reuse generic selection/ownership logic.
    logic.get_player_mut(0).expect("local player").is_alive = false;
    let inactive = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!inactive.local.is_alive);
    for id in [allied_id, enemy_id] {
        let object = inactive
            .objects
            .iter()
            .find(|object| object.id == id)
            .expect("inactive frozen object");
        assert!(
            !inactive.local_viewer_hides_stealthed(object),
            "an inactive local viewer must not turn any stealthed object invisible"
        );
    }
    let inactive_inputs = inactive.unit_render_inputs();
    assert!(
        [allied_id, enemy_id]
            .into_iter()
            .all(|id| inactive_inputs.iter().any(|input| input.id == id)),
        "inactive local visual relation keeps both stealth objects in the mesh roster"
    );
}

#[test]
fn friendly_stealth_opacity_pulses_across_logic_frames() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("PulseStealthUnit");
    template.set_health(100.0);
    template.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        ..Default::default()
    });
    logic.definitions.templates.insert("PulseStealthUnit".into(), template);
    let id = logic
        .create_object(
            "PulseStealthUnit",
            Team::USA,
            glam::Vec3::new(3.0, 0.0, 3.0),
        )
        .expect("unit");
    {
        let object = logic.host_object_mut(id).expect("host");
        object.owner_player_id = Some(0);
        object.status.stealthed = true;
        object.status.detected = false;
    }
    // C++ StealthUpdate advances its owned phase during update; freezing a
    // presentation alone must never synthesize another pulse from frame time.
    logic.timing.frame = 0;
    logic.update_stealth_and_detection().unwrap();
    let opacity_a = logic.host_object(id).unwrap().display.appearance.camo_friendly_opacity;
    let phase_a = logic.host_object(id).unwrap().sensors.stealth_update.pulse_phase;
    let a = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("frame 0");
    assert!((a.presentation_opacity - opacity_a).abs() < 1e-5);
    let repeated = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("repeated frame 0");
    assert_eq!(repeated.presentation_opacity, a.presentation_opacity);
    assert_eq!(
        logic.host_object(id).unwrap().sensors.stealth_update.pulse_phase,
        phase_a
    );
    for frame in 1..=8 {
        logic.timing.frame = frame;
        logic.update_stealth_and_detection().unwrap();
    }
    let opacity_b = logic.host_object(id).unwrap().display.appearance.camo_friendly_opacity;
    assert!(logic.host_object(id).unwrap().sensors.stealth_update.pulse_phase > phase_a);
    let b = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("frame 8");
    assert!((b.presentation_opacity - opacity_b).abs() < 1e-5);
    assert!(
        (a.presentation_opacity - b.presentation_opacity).abs() > 0.01,
        "friendly stealth must shimmer, not sit at a static min"
    );
    assert!(a.presentation_opacity >= 0.5 && a.presentation_opacity <= 1.0);
    assert!(b.presentation_opacity >= 0.5 && b.presentation_opacity <= 1.0);
}

#[test]
fn ocl_fade_in_multiplies_presentation_opacity() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.timing.frame = 10;
    let mut template = ThingTemplate::new("FadeSpawn");
    template.set_health(10.0);
    logic.definitions.templates.insert("FadeSpawn".into(), template);
    let id = logic
        .create_object("FadeSpawn", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("spawn");
    logic
        .host_object_mut(id)
        .expect("obj")
        .start_drawable_fade_in(10, 10);
    let input = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("fade input");
    assert!(
        input.presentation_opacity < 0.01,
        "C++ fadeIn starts at explicit opacity 0"
    );
}

#[test]
fn bomb_truck_prehalfpoint_disguise_stays_visible_and_opaque() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::GLA, "Enemy", false));

    let mut template = ThingTemplate::new("GLAVehicleBombTruck");
    template.set_health(100.0);
    // Authored StealthUpdate `DisguisesAsTeam = Yes` (canDisguise).
    template.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        disguises_as_team: true,
        innate_stealth: false,
        disguise_transition_frames: 60,
        disguise_reveal_transition_frames: 30,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("GLAVehicleBombTruck".into(), template);
    let id = logic
        .create_object(
            "GLAVehicleBombTruck",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("Bomb Truck object");
    {
        let object = logic.host_object_mut(id).expect("host Bomb Truck");
        object.owner_player_id = Some(1);
        // Presentation's mutable Object template bookkeeping must not affect
        // this source capability; C++ reads the immutable ThingTemplate's
        // StealthUpdate data instead.
        object.identity.template_name = "PoisonedRuntimeName".into();
        object.apply_disguise("TestTank", Team::USA, Some(1));
    }

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter()
        .find(|object| object.id == id)
        .expect("receiving Bomb Truck");
    assert_eq!(object.template_name, "PoisonedRuntimeName");
    assert!(object.stealth.effectively_stealthed);
    assert!(object.stealth.can_disguise_as_team);
    assert!(
        !frame.local_viewer_hides_stealthed(object),
        "C++ canDisguise returns StealthLook::None before the visual disguise halfpoint"
    );
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("pre-halfpoint Bomb Truck remains renderable");
    assert!(
        (input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON,
        "StealthLook::None stays opaque; it is not the friendly-stealth alpha path"
    );
}

#[test]
fn completed_allied_disguise_uses_the_direct_visual_template() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 9;
    let mut allied_truck_owner = Player::new(1, Team::GLA, "Allied Truck", false);
    allied_truck_owner.alliance_team = 9;
    logic.add_player(local);
    logic.add_player(allied_truck_owner);

    let mut truck_template = ThingTemplate::new("GLAVehicleBombTruck");
    truck_template.set_health(100.0);
    truck_template.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        disguises_as_team: true,
        disguise_transition_frames: 60,
        disguise_reveal_transition_frames: 30,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("GLAVehicleBombTruck".into(), truck_template);
    let mut disguise_template = ThingTemplate::new("FriendlyDisguiseAppearance");
    disguise_template.set_asset_scale(0.7);
    logic
        .definitions.templates
        .insert("FriendlyDisguiseAppearance".into(), disguise_template);
    // Real logic ticks derive player life from surviving objects. Keep the
    // allied viewer active while the truck reaches its visual halfpoint.
    logic
        .create_object_for_player("FriendlyDisguiseAppearance", 0, glam::Vec3::ZERO)
        .expect("live local disguise viewer");
    let id = logic
        .create_object(
            "GLAVehicleBombTruck",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("Bomb Truck object");
    {
        let object = logic.host_object_mut(id).expect("host Bomb Truck");
        object.owner_player_id = Some(1);
        object.apply_disguise("FriendlyDisguiseAppearance", Team::USA, Some(1));
    }
    for _ in 0..30 {
        logic.update_with_dt(1.0 / 30.0);
    }
    assert!(
        logic.host_object(id).unwrap().status.disguised,
        "reached visual disguise halfpoint"
    );
    assert!(logic.get_player(0).unwrap().is_alive);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter()
        .find(|object| object.id == id)
        .expect("receiving Bomb Truck");
    assert!(frame.is_allied_with_local(object));
    let direct = frame
        .poses.direct_host_drawables
        .iter()
        .find(|direct| direct.object.id == id)
        .expect("resident direct drawable");
    assert_eq!(direct.visual_template_name, "FriendlyDisguiseAppearance");
    assert!(
        (direct.visual_mesh_scale - 0.7).abs() < f32::EPSILON,
        "C++ visual replacement must carry the disguise template's asset scale"
    );
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("allied disguised mesh input");
    assert_eq!(
        input.template_name, "FriendlyDisguiseAppearance",
        "direct Drawable visual identity is independent of the viewer relationship"
    );
    assert!(
        (input.mesh_scale - 0.7).abs() < f32::EPSILON,
        "direct visual overlay must replace source scale before frustum/world-matrix use"
    );
    assert!(
        (input.world_matrix().x_axis.truncate().length() - 0.7).abs() < f32::EPSILON,
        "the replacement scale must reach the final world matrix, not just metadata"
    );
}

#[test]
fn drawable_shroud_facts_stay_frozen_until_next_receiving_frame() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;

    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("fixture-objects.ini".into(), "Object DrawableShroudFreezeUnit\nEnd\n".into())]).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &golden_skirmish_config("DrawableShroudFreeze"))
        .expect("config");
    let mut template = ThingTemplate::new("DrawableShroudFreezeUnit");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("DrawableShroudFreezeUnit".into(), template);
    let id = logic
        .create_object(
            "DrawableShroudFreezeUnit",
            Team::USA,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("object");
    {
        let obj = logic.host_object_mut(id).expect("host object");
        // C++ own-force/no-partition source is Clear; effective death remains
        // a separate exact fact for the client-owned grace limit.
        obj.owner_player_id = Some(0);
        obj.status.effectively_dead = true;
    }

    let frozen = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let frozen_object = frozen
        .objects
        .iter()
        .find(|object| object.id == id)
        .unwrap();
    assert_eq!(
        frozen_object.vision.drawable_shroud.lifetime,
        PresentationDrawableLifetime::DirectHostObject
    );
    assert_eq!(
        frozen_object.vision.drawable_shroud.raw_status,
        PresentationObjectShroudStatus::Clear
    );
    assert!(frozen_object.vision.drawable_shroud.effectively_dead);
    assert_eq!(
        frozen_object.vision.drawable_shroud.direct_game_client_status(),
        Some((generals_sim::object::ObjectShroudStatus::Clear, true))
    );

    logic
        .host_object_mut(id)
        .expect("host object")
        .status
        .effectively_dead = false;
    assert!(
        frozen
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .vision.drawable_shroud
            .effectively_dead,
        "an installed presentation frame must not reread live GameLogic"
    );
    let fresh = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !fresh
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .vision.drawable_shroud
            .effectively_dead,
        "the next frame captures the new host value"
    );
    let mut changed_status = frozen.clone();
    changed_status
        .objects
        .iter_mut()
        .find(|object| object.id == id)
        .unwrap()
        .vision.drawable_shroud
        .raw_status = PresentationObjectShroudStatus::Fogged;
    assert_ne!(
        frozen.presentation_hash(),
        changed_status.presentation_hash(),
        "raw shroud facts are part of deterministic presentation identity"
    );

    let direct = fresh
        .poses.direct_host_drawables
        .iter()
        .find(|row| row.object.id == id)
        .unwrap();
    assert_eq!(
        direct.object.vision.drawable_shroud.direct_game_client_status(),
        Some((generals_sim::object::ObjectShroudStatus::Clear, false))
    );
}

#[test]
fn direct_host_shroud_facts_use_raw_membership_not_visibility_alpha() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    use gamelogic::system::shroud_manager::get_shroud_manager;

    let _shroud_test_guard = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("fixture-objects.ini".into(), "Object DirectShroudMembershipUnit\nEnd\n".into())]).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(
        &mut logic,
        &golden_skirmish_config("DirectShroudMembership"),
    )
    .expect("config");
    let mut template = ThingTemplate::new("DirectShroudMembershipUnit");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("DirectShroudMembershipUnit".into(), template);
    let id = logic
        .create_object(
            "DirectShroudMembershipUnit",
            Team::GLA,
            glam::Vec3::new(3.0, 0.0, 3.0),
        )
        .expect("object");
    logic
        .host_object_mut(id)
        .expect("host object")
        .owner_player_id = Some(1);

    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, id.0);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .vision.drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Clear
    );

    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, id.0);
        // Explored membership persists while current visible membership drops:
        // this is the raw Fogged branch, not a visibility-alpha threshold.
        shroud.clear_host_object_visibility(0);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .vision.drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Fogged
    );

    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        // Keep the FOW runtime active for the viewer but leave this object
        // absent from both raw membership sets.
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, 0x00ff_0001);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .vision.drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Shrouded
    );

    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}
