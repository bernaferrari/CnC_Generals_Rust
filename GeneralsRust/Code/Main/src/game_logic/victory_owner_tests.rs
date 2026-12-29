//! CPP VictoryConditions::cachePlayerPtrs (284-315) classifies the driving roster.
//! These exercise real Main admission and victory/presentation, not a census fixture.
use super::*;
use crate::game_logic::{GameLogic, ThingTemplate, VictoryType};
use crate::presentation_frame::PresentationFrame;
use glam::Vec3;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, RwLock};

fn isolated(name: &str) -> bool {
    const MARKER: &str = "GENERALS_VICTORY_OBSERVATION_TEST";
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::{name}");
    if std::env::var(MARKER).as_deref() == Ok(name.as_str()) {
        return false;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([&name, "--exact", "--test-threads=1", "--nocapture"])
        .env(MARKER, &name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).unwrap();
            bytes
        })
    });
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let output =
        readers.map(|reader| String::from_utf8_lossy(&reader.join().unwrap()).into_owned());
    assert!(!timed_out, "{name} exceeded deadline: {output:?}");
    assert!(status.success(), "{name}: {output:?}");
    assert!(
        output[0].contains("1 passed; 0 failed"),
        "exact child ran no regression: {output:?}"
    );
    true
}

struct ForeignRoster {
    previous: Option<gamelogic::player::PlayerList>,
}

impl ForeignRoster {
    fn install(observer: bool, civilian: bool) -> Self {
        let mut player = gamelogic::player::Player::new(0);
        if civilian {
            player.init(Arc::new(gamelogic::player::PlayerTemplate::new(
                "FactionCivilian".into(),
            )));
        }
        player.set_display_name("player0");
        player.set_observer(observer);
        let mut foreign = gamelogic::player::PlayerList::new();
        foreign.add_player(Arc::new(RwLock::new(player)));
        let previous = std::mem::replace(
            &mut *gamelogic::player::ThePlayerList().write().unwrap(),
            foreign,
        );
        Self {
            previous: Some(previous),
        }
    }
}

impl Drop for ForeignRoster {
    fn drop(&mut self) {
        *gamelogic::player::ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner()) = match self.previous.take() {
                Some(prev) => prev,
                None => return,
            };
    }
}

fn admitted_match() -> (GameLogic, [ObjectId; 2]) {
    let mut world = GameLogic::new();
    world.rules.match_rules.game_mode = GameMode::Skirmish;
    world.timing.frame = 30;
    for (id, team) in [(0, Team::USA), (1, Team::China)] {
        let mut player = Player::new(id, team, &format!("owner{id}"), id == 0);
        player.alliance_team = id as i32;
        player.resources.supplies = 1234 + id;
        world.add_player(player);
    }
    let mut template = ThingTemplate::new("VictoryRosterOwnedUnit");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let ids = [
        world
            .create_object("VictoryRosterOwnedUnit", Team::USA, Vec3::ZERO)
            .unwrap(),
        world
            .create_object(
                "VictoryRosterOwnedUnit",
                Team::China,
                Vec3::new(20.0, 0.0, 0.0),
            )
            .unwrap(),
    ];
    for (index, id) in ids.iter().enumerate() {
        assert_eq!(
            world.host_object(*id).unwrap().owner_player_id,
            Some(index as u32)
        );
    }
    // GameStateMap.cpp:396-415 always serializes SkirmishGameInfo for a
    // skirmish save. Keep this synthetic skirmish match well-formed at that
    // boundary instead of saving a mode with no initial admission record.
    let mut config = crate::skirmish_config::golden_skirmish_config("VictoryRosterAdmission.map");
    config.slots[0].player_name = "owner0".into();
    config.slots[0].team = 0;
    config.slots[1].player_template =
        crate::skirmish_config::SkirmishPlayerTemplateSelection::exact_template_name("FactionChina");
    config.slots[1].faction = "China".into();
    config.slots[1].player_name = "owner1".into();
    config.slots[1].team = 1;
    world.definitions.player_setup.initial_skirmish_admission = Some(Box::new(
        crate::skirmish_config::saved_admission::SavedSkirmishAdmission {
            config,
            source: None,
            local_slot: Some(0),
            local_slot_from_client: false,
        },
    ));
    (world, ids)
}

fn destroy_armies(world: &mut GameLogic, ids: [ObjectId; 2]) {
    for id in ids {
        let (object, health_events) = world.host_object_and_health_events_mut(id).unwrap();
        assert!(object.take_damage_from_immediate(1_000_000.0, None, 0, health_events));
        assert!(world.host_object(id).unwrap().status.destroyed);
    }
}

#[derive(Debug, PartialEq)]
struct GameplayObservation {
    objects: Vec<(ObjectId, f32, bool)>,
    players: Vec<(u32, bool, u32)>,
    removal_queue: Vec<ObjectId>,
    defeats: Vec<u32>,
    alliances: Vec<AllianceNotification>,
    rng: [u32; 6],
}

fn gameplay_observation(world: &GameLogic) -> GameplayObservation {
    let mut objects: Vec<_> = world
        .host_objects()
        .registered_values()
        .map(|o| (o.id, o.active_body_ledger.health.current, o.status.destroyed))
        .collect();
    objects.sort_by_key(|o| o.0);
    let mut players: Vec<_> = world
        .roster.players
        .values()
        .map(|p| (p.id, p.is_alive, p.resources.supplies))
        .collect();
    players.sort_by_key(|p| p.0);
    GameplayObservation {
        objects,
        players,
        removal_queue: world.objects_to_destroy.iter().map(|e| e.id).collect(),
        defeats: world.peek_defeat_events().to_vec(),
        alliances: world.peek_alliance_events().to_vec(),
        rng: world.timing.logic_random.seed_words(),
    }
}

fn observation_match() -> (GameLogic, [ObjectId; 2]) {
    let (mut world, ids) = admitted_match();
    world
        .scenario.victory.victory_conditions
        .set_victory_conditions(VictoryType::NO_BUILDINGS);
    let mut command_center = ThingTemplate::new("VictoryObservationCommandCenter");
    command_center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::MpCountForVictory)
        .set_health(100.0);
    world
        .definitions.templates
        .insert(command_center.name.clone(), command_center);
    world
        .create_object("VictoryObservationCommandCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    (world, ids)
}

fn assert_observers(
    world: &mut GameLogic,
    expected: Option<VictoryCondition>,
) {
    let before = gameplay_observation(world);
    for _ in 0..3 {
        let probe = crate::authoritative_world::AuthorityProbe::capture_with_victory(world, 0);
        assert_eq!(probe.match_over, expected.is_some());
        assert_eq!(probe.victory_label, expected.map(|v| format!("{v:?}")));
        let frame =
            PresentationFrame::try_publish(world, 0, None, true)
                .unwrap();
        assert_eq!(frame.match_info.match_over, expected.is_some());
        assert_eq!(frame.match_info.victory_label, expected.map(|v| format!("{v:?}")));
        assert_eq!(
            gameplay_observation(world),
            before,
            "observation advanced gameplay"
        );
    }
}

fn observation_scenario(complete_receipts: bool) {
    let (mut owner, ids) = observation_match();
    let (other, other_ids) = admitted_match();
    assert_eq!(ids, other_ids, "allocator-local IDs intentionally alias");
    let other_before = gameplay_observation(&other);
    // China has a live unit but no victory-counting building. Observers must
    // not defeat it before C++'s Phase 15, even with an interleaved other owner.
    assert_observers(&mut owner, None);
    assert!(owner.host_object(ids[1]).unwrap().is_alive());
    assert!(owner.peek_defeat_events().is_empty());
    assert_eq!(gameplay_observation(&other), other_before);

    let phase_frame = owner.get_frame();
    owner.update();
    if complete_receipts {
        owner.complete_presentation_observations();
    }
    assert_eq!(
        owner.get_frame(),
        phase_frame + 1,
        "ordinary logic tick actually ran"
    );
    assert_eq!(
        owner.current_victory_condition(),
        Some(VictoryCondition::Winner(0))
    );
    assert!(!owner.host_object(ids[1]).unwrap().is_alive());
    assert_eq!(owner.get_player(1).unwrap().resources.supplies, 0);
    assert_eq!(owner.peek_defeat_events(), &[1]);
    assert_eq!(owner.scenario.victory.victory_conditions.end_frame(), Some(phase_frame));
    let event = owner.player_elimination(1).unwrap();
    assert_eq!(event.frame, phase_frame);
    assert_eq!(event.victory_buildings, 0);
    assert_eq!(
        event.cause,
        crate::game_logic::EliminationSource::Victory { rules: VictoryType::NO_BUILDINGS }
    );
    assert!(other.player_elimination(1).is_none());
    assert_observers(&mut owner, Some(VictoryCondition::Winner(0)));
    assert_eq!(owner.take_defeat_events(), vec![1]);
    let alliances = owner.take_alliance_events();
    assert!(!alliances.is_empty());
    assert_observers(&mut owner, Some(VictoryCondition::Winner(0)));
    assert!(
        owner.peek_defeat_events().is_empty(),
        "observers must not replay drained defeat events"
    );
    assert!(
        owner.peek_alliance_events().is_empty(),
        "observers must not replay drained alliance events"
    );
    assert_eq!(gameplay_observation(&other), other_before);
    drop(other);
    assert_observers(&mut owner, Some(VictoryCondition::Winner(0)));
    owner.reset();
    assert!(owner.player_elimination(1).is_none());
    assert_observers(&mut owner, None);
}

#[test]
fn probe_and_presentation_observe_victory_without_running_the_logic_phase() {
    if isolated("probe_and_presentation_observe_victory_without_running_the_logic_phase") {
        return;
    }
    observation_scenario(false);
}

#[test]
fn completed_receipts_and_presentation_observe_completed_victory() {
    if isolated("completed_receipts_and_presentation_observe_completed_victory") {
        return;
    }
    observation_scenario(true);
}

#[test]
fn completed_observation_tracks_each_evaluation_and_game_mode() {
    if isolated("completed_observation_tracks_each_evaluation_and_game_mode") {
        return;
    }
    let (mut world, _) = admitted_match();
    assert_eq!(world.evaluate_victory_condition().unwrap(), None);
    world.roster.players.get_mut(&1).unwrap().alliance_team = 0;
    assert_eq!(
        world.evaluate_victory_condition().unwrap(),
        Some(VictoryCondition::Winner(0))
    );
    assert_eq!(
        world.current_victory_condition(),
        Some(VictoryCondition::Winner(0))
    );
    world.rules.match_rules.game_mode = GameMode::Shell;
    assert_eq!(world.current_victory_condition(), None);
    world.rules.match_rules.game_mode = GameMode::Skirmish;
    world.roster.players.get_mut(&1).unwrap().alliance_team = 1;
    // The C++ alliance scan is latched: a later alliance break neither clears
    // end_frame nor revokes the already-decided winner projection.
    assert_eq!(
        world.evaluate_victory_condition().unwrap(),
        Some(VictoryCondition::Winner(0))
    );
    assert!(world.scenario.victory.victory_conditions.end_frame().is_some());
    assert_eq!(
        world.current_victory_condition(),
        Some(VictoryCondition::Winner(0))
    );
    assert!(
        crate::authoritative_world::AuthorityProbe::capture_with_victory(&world, 0).match_over,
        "CPP singleAlliance/endFrame remains latched after the alliance break"
    );
    let before = gameplay_observation(&world);
    let frame =
        PresentationFrame::try_publish(&mut world, 0, None, true)
            .unwrap();
    assert!(frame.match_info.match_over);
    assert_eq!(
        frame.match_info.victory_label,
        Some(format!("{:?}", VictoryCondition::Winner(0))),
        "the latched winner projection survives later relationship changes"
    );
    assert_eq!(gameplay_observation(&world), before);
    let ids: Vec<_> = world.host_objects().registered_keys().copied().collect();
    for id in ids {
        let (object, health_events) = world.host_object_and_health_events_mut(id).unwrap();
        object.take_damage_from_immediate(1_000_000.0, None, 0, health_events);
    }
    assert_eq!(
        world.evaluate_victory_condition().unwrap(),
        Some(VictoryCondition::Winner(0)),
        "once the match is decided, C++ does not reopen the alliance scan even if the winner later dies"
    );
    assert_eq!(
        world.current_victory_condition(),
        Some(VictoryCondition::Winner(0))
    );
}

#[test]
fn successful_restore_resets_runtime_victory_state() {
    if isolated("successful_restore_resets_runtime_victory_state") {
        return;
    }
    let (source, _) = admitted_match();
    let (mut receiver, _) = admitted_match();
    receiver.roster.players.get_mut(&1).unwrap().alliance_team = 0;
    assert_eq!(
        receiver.evaluate_victory_condition().unwrap(),
        Some(VictoryCondition::Winner(0))
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let before = gameplay_observation(&receiver);
    let saved_sound = snapshot.audio_policy.policy.volumes.sound;
    snapshot.audio_policy.policy.volumes.sound = f32::NAN;
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .is_err()
    );
    assert_eq!(gameplay_observation(&receiver), before);
    assert_eq!(
        receiver.current_victory_condition(),
        Some(VictoryCondition::Winner(0))
    );
    snapshot.audio_policy.policy.volumes.sound = saved_sound;
    builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap();
    assert_eq!(receiver.current_victory_condition(), None);
    assert_eq!(
        receiver.scenario.victory.victory_conditions.end_frame(),
        None,
        "VictoryConditions has no C++ Xfer block, so restore must not carry the outgoing world's latch"
    );
    assert_observers(&mut receiver, None);
    assert_eq!(source.current_victory_condition(), None);
    receiver.roster.players.get_mut(&1).unwrap().alliance_team = 0;
    assert_eq!(
        receiver.evaluate_victory_condition().unwrap(),
        Some(VictoryCondition::Winner(0))
    );
    let before_rejection = gameplay_observation(&receiver);
    snapshot.objects.values_mut().next().unwrap().id = ObjectId(0);
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .is_err()
    );
    assert_eq!(
        receiver.current_victory_condition(),
        Some(VictoryCondition::Winner(0)),
        "detached validation must leave the running world's observation intact"
    );
    assert_eq!(gameplay_observation(&receiver), before_rejection);
    // Restore invalidates only the runtime latch/observation. The loaded world
    // is evaluated anew on its own objects and relationships, matching the
    // original subsystem's lack of a save-game Xfer block.
}

#[test]
fn foreign_observer_cannot_exempt_the_owners_dead_player_from_defeat() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, ids) = admitted_match();
    let (mut other, other_ids) = admitted_match();
    assert_eq!(ids, other_ids);
    other.get_player_mut(0).unwrap().is_observer = true;
    let _foreign = ForeignRoster::install(true, false);
    destroy_armies(&mut owner, ids);
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    let frame =
        PresentationFrame::try_publish(&mut owner, 0, None, true)
            .unwrap();
    assert!(frame.match_info.match_over);
    assert_eq!(
        owner.get_player(0).unwrap().resources.supplies,
        0,
        "the receiver's ordinary player must run killPlayer despite a foreign observer at the same index"
    );
    assert_eq!(owner.get_player(1).unwrap().resources.supplies, 0);
    assert_eq!(frame.local.supplies, 0);
    assert!(
        crate::game_logic::victory_conditions::host_local_alliance_result(
            &owner.scenario.victory.victory_conditions,
            &owner.roster.players,
            owner.local_player_id(),
        ).1
    );
    assert_eq!(other.get_player(0).unwrap().resources.supplies, 1234);
    assert!(other.host_object(other_ids[0]).unwrap().is_alive());
}

#[test]
fn foreign_civilian_cannot_exempt_the_owners_dead_player_from_defeat() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, ids) = admitted_match();
    let _foreign = ForeignRoster::install(false, true);
    destroy_armies(&mut owner, ids);
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    let frame =
        PresentationFrame::try_publish(&mut owner, 0, None, true)
            .unwrap();
    assert!(frame.match_info.match_over);
    assert_eq!(owner.get_player(0).unwrap().resources.supplies, 0);
    assert_eq!(frame.local.supplies, 0);
}

#[test]
fn foreign_observer_cannot_remove_a_living_owner_army_from_the_match() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, ids) = admitted_match();
    let _foreign = ForeignRoster::install(true, false);
    assert!(owner.evaluate_victory_condition().unwrap().is_none());
    assert!(owner.host_object(ids[0]).unwrap().is_alive());
    assert_eq!(owner.get_player(0).unwrap().resources.supplies, 1234);
}

#[test]
fn owned_observer_remains_exempt_with_an_ordinary_foreign_slot() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, ids) = admitted_match();
    owner.get_player_mut(0).unwrap().is_observer = true;
    let _foreign = ForeignRoster::install(false, false);
    destroy_armies(&mut owner, ids);
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    let frame =
        PresentationFrame::try_publish(&mut owner, 0, None, true)
            .unwrap();
    assert!(frame.match_info.match_over);
    assert_eq!(owner.get_player(0).unwrap().resources.supplies, 1234);
    // CPP isLocalAlliedDefeat returns m_singleAllianceRemaining for observers.
    assert!(
        crate::game_logic::victory_conditions::host_local_alliance_result(
            &owner.scenario.victory.victory_conditions,
            &owner.roster.players,
            owner.local_player_id(),
        ).1
    );
    assert_eq!(owner.get_player(1).unwrap().resources.supplies, 0);
}

#[test]
fn unresolved_owned_template_remains_excluded_without_foreign_fallback() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, ids) = admitted_match();
    owner.definitions.player_setup.player_template_bindings.insert(
        0,
        PlayerTemplateIdentity {
            template_name: "VictoryRosterMissingTemplate".into(),
            template_index: None,
        },
    );
    let _foreign = ForeignRoster::install(false, false);
    destroy_armies(&mut owner, ids);
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    assert_eq!(owner.get_player(0).unwrap().resources.supplies, 1234);
    assert_eq!(owner.get_player(1).unwrap().resources.supplies, 0);
}

#[test]
fn defeat_reveal_belongs_to_victory_owner_without_loaded_scripts() {
    if isolated("defeat_reveal_belongs_to_victory_owner_without_loaded_scripts") {
        return;
    }
    let (mut owner, _) = observation_match();
    let (mut peer, _) = observation_match();
    assert!(!owner.partition_manager.has_revealed_map(1));
    assert!(!peer.partition_manager.has_revealed_map(1));
    owner.evaluate_victory_condition().unwrap();
    assert!(owner.partition_manager.has_revealed_map(1));
    assert!(!peer.partition_manager.has_revealed_map(1));
    // Same player IDs, same thread: updating the peer cannot consume an event
    // from the owner, and its own defeat gets its own permanent reveal.
    peer.evaluate_victory_condition().unwrap();
    assert!(peer.partition_manager.has_revealed_map(1));
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    assert!(saved.shroud.pending_permanent_reveal_players.contains(&1));
    let (mut restored, _) = admitted_match();
    restored.definitions.templates = owner.definitions.templates.clone();
    builder
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert_eq!(
        restored
            .services.world_services
            .shroud()
            .lock()
            .unwrap()
            .snapshot_state(),
        saved.shroud,
        "the defeat reveal must travel with this saved world's shroud"
    );
    owner.reset();
    assert!(!owner.partition_manager.has_revealed_map(1));
    assert!(peer.partition_manager.has_revealed_map(1));
}

#[test]
fn initial_defeat_frames_do_not_publish_a_late_reveal() {
    if isolated("initial_defeat_frames_do_not_publish_a_late_reveal") {
        return;
    }
    for frame in [0, 1] {
        let (mut world, _) = observation_match();
        world.timing.frame = frame;
        world.evaluate_victory_condition().unwrap();
        assert!(!world.partition_manager.has_revealed_map(1));
        world.timing.frame = 2;
        world.evaluate_victory_condition().unwrap();
        assert!(!world.partition_manager.has_revealed_map(1));
    }
}
