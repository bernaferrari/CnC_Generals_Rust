use super::*;
use crate::game_logic::audio_dispatch_impl::{
    UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
};
use crate::game_logic::{KindOf, ObjectId, Player, Team, ThingTemplate};
use glam::Vec3;

const TEST_VOICE_SELECT: &str = "AmericaRangerVoiceSelect";

fn bind_select_voice() {
    set_test_template_voice("SelectParityUnit", UnitVoiceSlot::Select, TEST_VOICE_SELECT);
}

fn queued_select_voices(logic: &GameLogic) -> Vec<&str> {
    logic
        .queued_audio_events
        .iter()
        .filter(|e| e.event_type == TEST_VOICE_SELECT)
        .map(|e| e.event_type.as_str())
        .collect()
}

fn ensure_tpl(logic: &mut GameLogic, name: &str, kinds: &[KindOf]) {
    if logic.definitions.templates.contains_key(name) {
        return;
    }
    let mut t = ThingTemplate::new(name);
    t.set_health(100.0);
    for kind in kinds {
        t.add_kind_of(*kind);
    }
    logic.definitions.templates.insert(name.to_string(), t);
}

fn two_player_logic() -> GameLogic {
    let mut logic = GameLogic::new();
    logic.clear_all_players();
    logic.add_player(Player::new(0, Team::USA, "local", true));
    logic.add_player(Player::new(1, Team::China, "other", false));
    ensure_tpl(
        &mut logic,
        "SelectParityUnit",
        &[KindOf::Infantry, KindOf::Selectable],
    );
    ensure_tpl(
        &mut logic,
        "SelectParityBuilding",
        &[KindOf::Structure, KindOf::Selectable],
    );
    logic
}

fn spawn(logic: &mut GameLogic, name: &str, owner: u32, x: f32) -> ObjectId {
    logic
        .create_object_for_player(name, owner, Vec3::new(x, 0.0, 0.0))
        .expect("spawn")
}

#[test]
fn select_objects_allows_non_owner_on_create_new() {
    // C++ GameLogic::selectObject (GameLogic.cpp:2595-2641) has no owner
    // test — playerMask is the only player predicate.
    let mut logic = two_player_logic();
    let mine = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    let theirs = spawn(&mut logic, "SelectParityUnit", 1, 20.0);

    logic.select_objects(0, vec![mine, theirs]);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![mine, theirs],
        "createNewSelection must keep enemy/neutral objects in the mask player's list"
    );
    assert!(logic.host_object(theirs).expect("theirs").status.selected);
}

#[test]
fn hidden_drawable_deselects_like_cpp_update_hidden_status() {
    let mut logic = two_player_logic();
    let unit = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    logic.select_objects(0, vec![unit]);
    assert!(logic.host_object(unit).expect("u").status.selected);
    if let Some(obj) = logic.host_object_mut(unit) {
        obj.set_drawable_hidden(true);
    }
    logic.drain_hidden_drawable_selection();
    assert!(
        !logic.host_object(unit).expect("u").status.selected,
        "C++ updateHiddenStatus deselects a hidden drawable"
    );
    assert!(
        logic.get_player(0).expect("p0").selected_objects.is_empty(),
        "TheInGameUI->deselectDrawable must drop the player list"
    );

    if let Some(obj) = logic.host_object_mut(unit) {
        obj.set_drawable_hidden(false);
        obj.select();
        obj.display.appearance.camo_stealth_look = 5;
        obj.update_drawable_hidden_status();
    }
    logic.drain_hidden_drawable_selection();
    assert!(
        !logic.host_object(unit).expect("u").status.selected,
        "STEALTHLOOK_INVISIBLE must leftover-deselect"
    );
}

#[test]
fn mask_object_deselects_like_cpp_mask_object() {
    let mut logic = two_player_logic();
    let unit = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    logic.select_objects(0, vec![unit]);
    assert!(logic.host_object(unit).expect("u").status.selected);
    if let Some(obj) = logic.host_object_mut(unit) {
        obj.set_status_masked(true);
    }
    logic.drain_masked_object_selection();
    assert!(
        logic.host_object(unit).expect("u").status.masked,
        "maskObject sets OBJECT_STATUS_MASKED"
    );
    assert!(
        !logic.host_object(unit).expect("u").status.selected,
        "C++ maskObject deselects when masking"
    );
    assert!(
        logic.get_player(0).expect("p0").selected_objects.is_empty(),
        "deselectObject must drop the player list"
    );
}

#[test]
fn is_hero_includes_contained_kindof_hero() {
    let mut logic = two_player_logic();
    ensure_tpl(
        &mut logic,
        "SelectParityHero",
        &[KindOf::Infantry, KindOf::Selectable, KindOf::Hero],
    );
    // C++ containers carry a ContainModuleInterface (Humvee = OpenContain on
    // KINDOF_VEHICLE); plain infantry have none (Object::isHero walks
    // getContain()), so the container fixture must be a vehicle — matches
    // radar_live host_radar_contained_hero_marks_container.
    ensure_tpl(
        &mut logic,
        "SelectParityTransport",
        &[KindOf::Vehicle, KindOf::Selectable],
    );
    let humvee = spawn(&mut logic, "SelectParityTransport", 0, 0.0);
    let burton = spawn(&mut logic, "SelectParityHero", 0, 10.0);
    assert!(logic.unit_is_hero(burton));
    assert!(!logic.unit_is_hero(humvee));
    if let Some(obj) = logic.host_object_mut(humvee) {
        assert!(obj.add_occupant(burton));
    }
    assert!(
        logic.unit_is_hero(humvee),
        "C++ isHero is true when a contained occupant is KINDOF_HERO"
    );
}

#[test]
fn select_object_list_loops_every_player_in_mask() {
    // C++ GameLogic.cpp:2608-2629 — getEachPlayerFromMask then
    // setCurrentlySelectedAIGroup / addAIGroupToCurrentSelection.
    let mut logic = two_player_logic();
    let unit = spawn(&mut logic, "SelectParityUnit", 0, 0.0);

    logic.select_object_list(0b11, vec![unit], true);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![unit]
    );
    assert_eq!(
        logic.get_player(1).expect("p1").selected_objects,
        vec![unit]
    );
}

#[test]
fn add_to_selection_rejects_non_mass_selectable_structure() {
    // C++ GameLogic.cpp:2602-2606 — !isMassSelectable && !createNewSelection
    // returns without adding. Object.cpp:3024: structures are not mass-selectable.
    let mut logic = two_player_logic();
    let unit = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    let building = spawn(&mut logic, "SelectParityBuilding", 0, 30.0);

    logic.select_objects(0, vec![unit]);
    logic.select_object_list(1, vec![building], false);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![unit],
        "structure must not join an existing selection"
    );
    assert!(
        !logic.host_object(building).expect("building").status.selected,
        "rejected add must not mark the structure selected"
    );
}

#[test]
fn create_new_selection_allows_non_mass_selectable_structure() {
    // C++ GameLogic.cpp:2602 — the mass-selectable gate is skipped when
    // createNewSelection is true (clicking a building replaces selection).
    let mut logic = two_player_logic();
    let unit = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    let building = spawn(&mut logic, "SelectParityBuilding", 0, 30.0);

    logic.select_objects(0, vec![unit]);
    logic.select_object_list(1, vec![building], true);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![building]
    );
    assert!(logic.host_object(building).expect("building").status.selected);
    assert!(!logic.host_object(unit).expect("unit").status.selected);
}

#[test]
fn add_to_selection_appends_mass_selectable_unit() {
    let mut logic = two_player_logic();
    let a = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    let b = spawn(&mut logic, "SelectParityUnit", 0, 10.0);

    logic.select_objects(0, vec![a]);
    logic.select_object_list(1, vec![b], false);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![a, b]
    );
}

#[test]
fn select_objects_keeps_garrisoned_and_transported_members() {
    // C++ GameLogic::selectObject has no isSelectable/contained gate;
    // SelectionXlat selectDrawable recalls getLiveObjects members in bunkers.
    let mut logic = two_player_logic();
    let walker = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
    let rider = spawn(&mut logic, "SelectParityUnit", 0, 10.0);
    let frame = logic.timing.frame;
    {
        let (o, partition) = logic.host_object_and_partition_mut(rider).expect("rider");
        o.set_contained_by_with_partition_owner(Some(ObjectId(99)), true, partition);
        // Live selectObject still gates is_selectable; clear UNSELECTABLE
        // so this test stays the contained/MASKED (no-contained-gate) check.
        o.set_status_unselectable(false);
        o.set_ai_state(
            crate::game_logic::AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.status.masked = true;
    }
    logic.select_objects(0, vec![walker, rider]);
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![walker, rider],
        "control-group recall must keep garrisoned/transported members"
    );
    assert!(logic.host_object(rider).expect("rider").status.selected);
}

#[test]
fn inspect_enemy_select_is_silent() {
    // The template-voice test registry is process-wide; run in a
    // child so a parallel test's clear cannot race this binding.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "inspect_enemy_select_is_silent",
        || {
            // C++ CommandXlat.cpp:3502-3516 weeds to isLocallyControlled.
            bind_select_voice();
            let mut logic = two_player_logic();
            let theirs = spawn(&mut logic, "SelectParityUnit", 1, 20.0);
            logic.queued_audio_events.clear();
            logic.select_objects(0, vec![theirs]);
            assert_eq!(
                logic.get_player(0).expect("p0").selected_objects,
                vec![theirs]
            );
            assert!(
                queued_select_voices(&logic).is_empty(),
                "inspect-select enemy must not VoiceSelect: {:?}",
                logic.queued_audio_events
            );
            clear_test_template_voices();
        },
    );
}

#[test]
fn local_select_plays_voice_select() {
    // The template-voice test registry is process-wide; run in a
    // child so a parallel test's clear cannot race this binding.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "local_select_plays_voice_select",
        || {
            bind_select_voice();
            let mut logic = two_player_logic();
            let mine = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
            logic.queued_audio_events.clear();
            logic.select_objects(0, vec![mine]);
            assert_eq!(queued_select_voices(&logic), vec![TEST_VOICE_SELECT]);
            clear_test_template_voices();
        },
    );
}

#[test]
fn mixed_select_weeds_to_local_voice() {
    // The template-voice test registry is process-wide; run in a
    // child so a parallel test's clear cannot race this binding.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mixed_select_weeds_to_local_voice",
        || {
            bind_select_voice();
            let mut logic = two_player_logic();
            let mine = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
            let theirs = spawn(&mut logic, "SelectParityUnit", 1, 20.0);
            logic.queued_audio_events.clear();
            logic.select_objects(0, vec![theirs, mine]);
            let voices: Vec<_> = logic
                .queued_audio_events
                .iter()
                .filter(|e| e.event_type == TEST_VOICE_SELECT)
                .map(|e| e.object_id)
                .collect();
            assert_eq!(voices, vec![Some(mine)]);
            clear_test_template_voices();
        },
    );
}

#[test]
fn select_objects_no_sound_is_silent() {
    // The template-voice test registry is process-wide; run in a
    // child so a parallel test's clear cannot race this binding.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "select_objects_no_sound_is_silent",
        || {
            // C++ MSG_CREATE_SELECTED_GROUP_NO_SOUND / ADD_TEAM / REMOVE_FROM_SELECTED_GROUP.
            bind_select_voice();
            let mut logic = two_player_logic();
            let mine = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
            logic.queued_audio_events.clear();
            logic.select_objects_no_sound(0, vec![mine]);
            assert_eq!(
                logic.get_player(0).expect("p0").selected_objects,
                vec![mine]
            );
            assert!(
                queued_select_voices(&logic).is_empty(),
                "NO_SOUND / ADD_TEAM / deselect must not VoiceSelect: {:?}",
                logic.queued_audio_events
            );
            clear_test_template_voices();
        },
    );
}

#[test]
fn reclick_create_selected_group_replays_voice() {
    // The template-voice test registry is process-wide; run in a
    // child so a parallel test's clear cannot race this binding.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "reclick_create_selected_group_replays_voice",
        || {
            // C++ always posts MSG_CREATE_SELECTED_GROUP on re-click.
            bind_select_voice();
            let mut logic = two_player_logic();
            let mine = spawn(&mut logic, "SelectParityUnit", 0, 0.0);
            logic.select_objects(0, vec![mine]);
            logic.queued_audio_events.clear();
            logic.queue_create_selected_group_voice(&[mine]);
            assert_eq!(queued_select_voices(&logic), vec![TEST_VOICE_SELECT]);
            logic.queued_audio_events.clear();
            logic.queue_create_selected_group_voice(&[mine]);
            assert_eq!(
                queued_select_voices(&logic),
                vec![TEST_VOICE_SELECT],
                "re-click already-selected must replay VoiceSelect"
            );
            clear_test_template_voices();
        },
    );
}

#[test]
fn first_local_select_voice_slot_preserves_authored_silence() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "first_local_select_voice_slot_preserves_authored_silence",
        || {
            bind_select_voice();
            let mut logic = two_player_logic();
            let silent = spawn(&mut logic, "SelectParityBuilding", 0, 0.0);
            let voiced = spawn(&mut logic, "SelectParityUnit", 0, 10.0);
            logic.queued_audio_events.clear();
            logic.queue_create_selected_group_voice(&[silent, voiced]);
            assert!(
                queued_select_voices(&logic).is_empty(),
                "C++ binds the first unit's VoiceSelect slot before validity; its silence suppresses later voices: {:?}",
                logic.queued_audio_events
            );
            clear_test_template_voices();
        },
    );
}

#[test]
fn select_overlord_flashes_portable_addon() {
    use crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES;

    let mut logic = two_player_logic();
    ensure_tpl(
        &mut logic,
        "ChinaTankOverlord",
        &[KindOf::Vehicle, KindOf::Selectable],
    );
    {
        let contain = &mut logic.definitions.templates.get_mut("ChinaTankOverlord").unwrap().transport.contain_module;
        contain.kind = ContainModuleKind::Transport;
        contain.is_overlord_contain = true;
        contain.slots = Some(1);
    }
    ensure_tpl(&mut logic, "SelectionPortableRider", &[KindOf::PortableStructure]);
    let overlord = spawn(&mut logic, "ChinaTankOverlord", 0, 0.0);
    let addon = spawn(&mut logic, "SelectionPortableRider", 0, 0.0);
    logic.attach_overlord_portable_occupant(overlord, addon);

    logic.select_objects(0, vec![overlord]);
    assert_eq!(
        logic
            .host_object(overlord)
            .expect("hull")
            .display.appearance.selection_flash.remaining,
        SABOTEUR_FLASH_DECAY_FRAMES
    );
    assert_eq!(
        logic
            .host_object(addon)
            .expect("addon")
            .display.appearance.selection_flash.remaining,
        SABOTEUR_FLASH_DECAY_FRAMES,
        "portable addon must flash with the hull"
    );
    assert!(
        !logic.host_object(addon).expect("addon").status.selected,
        "addon is flashed, not added to the selection list"
    );
    assert_eq!(
        logic.get_player(0).expect("p0").selected_objects,
        vec![overlord]
    );
}

#[test]
fn select_helix_flashes_portable_addon_not_infantry() {
    use crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES;

    let mut logic = two_player_logic();
    ensure_tpl(
        &mut logic,
        "ChinaVehicleHelix",
        &[KindOf::Vehicle, KindOf::Aircraft, KindOf::Selectable],
    );
    {
        let contain = &mut logic.definitions.templates.get_mut("ChinaVehicleHelix").unwrap().transport.contain_module;
        contain.kind = ContainModuleKind::Transport;
        contain.is_helix_contain = true;
        contain.slots = Some(5);
    }
    ensure_tpl(&mut logic, "SelectionPortableRider", &[KindOf::PortableStructure]);
    let helix = spawn(&mut logic, "ChinaVehicleHelix", 0, 0.0);
    let addon = spawn(&mut logic, "SelectionPortableRider", 0, 0.0);
    logic.attach_overlord_portable_occupant(helix, addon);
    let infantry = spawn(&mut logic, "SelectParityUnit", 0, 10.0);
    {
        let h = logic.host_object_mut(helix).expect("helix");
        if !h.transit.occupants.contains(&infantry) {
            h.transit.occupants.push(infantry);
        }
    }
    {
        let (i, partition) = logic
            .host_object_and_partition_mut(infantry)
            .expect("infantry");
        i.set_contained_by_with_partition_owner(Some(helix), true, partition);
    }

    logic.select_objects(0, vec![helix]);
    assert_eq!(
        logic
            .host_object(helix)
            .expect("hull")
            .display.appearance.selection_flash.remaining,
        SABOTEUR_FLASH_DECAY_FRAMES
    );
    assert_eq!(
        logic
            .host_object(addon)
            .expect("addon")
            .display.appearance.selection_flash.remaining,
        SABOTEUR_FLASH_DECAY_FRAMES,
        "Helix portable addon must flash with the hull"
    );
    assert_eq!(
        logic
            .host_object(infantry)
            .expect("infantry")
            .display.appearance.selection_flash.remaining,
        0,
        "Helix infantry occupants must not flash"
    );
}
