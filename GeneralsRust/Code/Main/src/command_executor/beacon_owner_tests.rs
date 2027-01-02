//! Actual command admission with reused ObjectIds in independent matches.
use super::*;
use crate::command_system::ModifierKeys;
use crate::game_logic::Player;
use std::time::SystemTime;

fn world() -> GameLogic {
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 1;
    let mut enemy = Player::new(1, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    logic.get_players_mut().insert(0, local);
    logic.get_players_mut().insert(1, enemy);
    // C++ PlayerList::setLocalPlayer runs at game start; MSG_PLACE_BEACON
    // hides a beacon from a local player that is not allied with its placer.
    assert!(logic.select_local_player(Some(0)));
    logic
}
fn place(logic: &mut GameLogic, player: u32, text: &str) -> ObjectId {
    let command = GameCommand {
        command_type: CommandType::PlaceBeacon {
            location: Vec3::new(11., 0., 12.),
            text: text.into(),
        },
        player_id: player,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: vec![],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(CommandExecutor::new(logic, player)
            .execute_command(command)
            .unwrap() == CommandResult::Success);
    *logic.host_objects().registered_keys().next().unwrap()
}

fn authored_beacon_world(beacon_name: &str, maximum: i32) -> GameLogic {
    use crate::game_logic::PlayerTemplateIdentity;
    use game_engine::common::ini::INILoadType;
    use game_engine::common::rts::player_template::PlayerTemplateStore;

    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "Same ID", true));
    let mut definitions = PlayerTemplateStore::new_owned();
    definitions
        .apply_source(
            &format!(
                "PlayerTemplate BeaconOwner\n Side = America\n BeaconName = {beacon_name}\nEnd\n"
            ),
            INILoadType::Overwrite,
        )
        .unwrap();
    logic
        .admit_player_template_definitions(definitions)
        .unwrap();
    assert!(logic.bind_player_template_identity(
        0,
        PlayerTemplateIdentity {
            template_name: "BeaconOwner".into(),
            template_index: None,
        },
    ));
    logic.admit_max_beacons_per_player(maximum);
    logic
}

fn place_result(logic: &mut GameLogic, player: u32, x: f32, text: &str) -> CommandResult {
    CommandExecutor::new(logic, player)
        .execute_command(GameCommand {
            command_type: CommandType::PlaceBeacon {
                location: Vec3::new(x, 0., 12.),
                text: text.into(),
            },
            player_id: player,
            command_id: 1,
            timestamp: SystemTime::now(),
            selected_units: vec![],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap()
}

#[test]
fn authored_beacon_settings_and_templates_are_owned_by_each_world() {
    let mut one = authored_beacon_world("SignalGlyph", 1);
    let mut two = authored_beacon_world("RallyMarker", 2);

    let one_id = match place_result(&mut one, 0, 11., "one") {
        CommandResult::Success => *one.host_objects().registered_keys().next().unwrap(),
        result => panic!("first world rejected its beacon: {result:?}"),
    };
    let two_id = match place_result(&mut two, 0, 11., "two") {
        CommandResult::Success => *two.host_objects().registered_keys().next().unwrap(),
        result => panic!("second world rejected its beacon: {result:?}"),
    };
    assert_eq!(one_id, two_id,
        "sessions deliberately reuse the same object ID"
    );
    assert_eq!(
        one.host_object(one_id).unwrap().identity.template_name,
        "SignalGlyph"
    );
    assert_eq!(
        two.host_object(two_id).unwrap().identity.template_name,
        "RallyMarker"
    );
    assert!(host_object_is_beacon(&one, one_id));
    assert!(host_object_is_beacon(&two, two_id));

    assert!(
        place_result(&mut one, 0, 21., "overflow") == CommandResult::InvalidCommand);
    assert!(place_result(&mut two, 0, 21., "second") == CommandResult::Success);
    let two_second = *two
        .host_objects()
        .registered_keys()
        .find(|&&id| id != two_id)
        .expect("second world's second beacon");
    assert!(host_object_is_beacon(&two, two_second));
    assert!(
        !host_object_is_beacon(&one, two_second),
        "the refused overflow beacon never exists in the first world"
    );
    assert_eq!(host_beacon_caption(&one, one_id).as_deref(), Some("one"));
    assert_eq!(host_beacon_caption(&two, two_id).as_deref(), Some("two"));

    // Snapshot restoration preserves the receiving session's admitted content
    // rule, rather than copying a mutable cap from another world's save.
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&two).unwrap();
    let mut restored = authored_beacon_world("RallyMarker", 1);
    assert!(
        place_result(&mut restored, 0, 31., "prototype") == CommandResult::Success);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.rules.combat_rules.max_beacons_per_player, 1);

    one.reset();
    two.reset();
    assert_eq!(one.rules.combat_rules.max_beacons_per_player, 1);
    assert_eq!(two.rules.combat_rules.max_beacons_per_player, 2);
    assert!(!host_object_is_beacon(&one, one_id));
    assert!(!host_object_is_beacon(&two, two_id));
}

#[test]
fn beacon_commands_keep_same_id_caption_and_hidden_state_in_the_receiving_world() {
    let mut owner = world();
    let id = place(&mut owner, 1, "owner enemy");
    assert!(host_beacon_is_hidden(&owner, id));
    let mut peer = world();
    let peer_id = place(&mut peer, 0, "peer local");
    assert_eq!(id, peer_id);
    assert_eq!(
        host_beacon_caption(&owner, id).as_deref(),
        Some("owner enemy")
    );
    assert_eq!(
        host_beacon_caption(&peer, id).as_deref(),
        Some("peer local")
    );
    assert!(!host_beacon_is_hidden(&peer, id));
    assert!(host_beacon_position_is_hidden(
        &owner,
        Vec3::new(11., 0., 12.)
    ));
    assert!(!host_beacon_position_is_hidden(
        &peer,
        Vec3::new(11., 0., 12.)
    ));
    owner.reset();
    assert_eq!(host_beacon_caption(&owner, id), None);
    assert!(!host_beacon_is_hidden(&owner, id));
    assert_eq!(
        host_beacon_caption(&peer, id).as_deref(),
        Some("peer local")
    );
    drop(owner);
    assert!(!host_beacon_is_hidden(&peer, id));
}

#[test]
fn presentation_freezes_live_and_recent_beacons_with_original_visibility_order() {
    use crate::presentation_frame::PresentationFrame;

    let mut owner = world();
    let enemy = place(&mut owner, 1, "hidden");
    assert!(host_beacon_is_hidden(&owner, enemy));
    let edge = Vec3::new(14., 0., 12.);
    let outside = Vec3::new(11., 0., 15.125);
    let fallback = Vec3::new(35., 0., 22.);
    for position in [edge, outside, fallback] {
        owner.note_replay_beacon(position);
    }

    let hidden_living = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(hidden_living.messages.beacons.is_empty());
    assert_eq!(hidden_living.messages.new_beacons, vec![outside, fallback]);

    owner.host_object_mut(enemy).unwrap().active_body_ledger.health.current = 0.0;
    let hidden_dead = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert_eq!(hidden_dead.messages.beacons, vec![outside, fallback]);
    assert_eq!(hidden_dead.messages.new_beacons, vec![outside, fallback]);

    assert_eq!(place_result(&mut owner, 0, 25., "first"), CommandResult::Success);
    assert_eq!(place_result(&mut owner, 0, 41., "second"), CommandResult::Success);
    let active = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    let first = Vec3::new(25., 0., 12.);
    let second = Vec3::new(41., 0., 12.);
    assert_eq!(active.messages.beacons, vec![second, first]);
    assert_eq!(active.messages.new_beacons, vec![outside, fallback, first, second]);
}

#[test]
fn beacon_removal_discards_only_its_session_entry_and_reused_ids_start_clean() {
    let mut owner = world();
    let id = place(&mut owner, 0, "remove me");
    let mut peer = world();
    assert_eq!(place(&mut peer, 0, "keep me"), id);
    owner.destroy_object(id).unwrap();
    owner.process_destroy_list();
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(frame.messages.beacons.is_empty(), "a destroyed beacon cannot reappear");
    assert_eq!(host_beacon_caption(&owner, id), None);
    assert_eq!(host_beacon_caption(&peer, id).as_deref(), Some("keep me"));
    owner.reset();
    // Reset clears the roster and its client bookkeeping, without a global clear.
    assert_eq!(host_beacon_caption(&owner, id), None);
    assert_eq!(host_beacon_caption(&peer, id).as_deref(), Some("keep me"));
}

#[test]
fn beacon_pulse_deadline_is_strict_and_wraps_like_cpp_unsigned_int() {
    let mut owner = world();
    owner.timing.frame = u32::MAX - 10;
    let id = place(&mut owner, 0, "pulse");
    assert!(!owner.mission.beacons.beacon_client.pulse_due(id, 19, 30));
    assert!(owner.mission.beacons.beacon_client.pulse_due(id, 20, 30));
    assert!(!owner.mission.beacons.beacon_client.pulse_due(id, 50, 30));
    assert!(owner.mission.beacons.beacon_client.pulse_due(id, 51, 30));
    let mut peer = world();
    assert_eq!(place(&mut peer, 0, "peer"), id);
    assert_eq!(host_beacon_caption(&owner, id).as_deref(), Some("pulse"));
    assert!(!peer.mission.beacons.beacon_client.pulse_due(id, 30, 30));
    assert!(peer.mission.beacons.beacon_client.pulse_due(id, 31, 30));
}

#[test]
fn encoded_roster_replacement_cannot_reuse_the_previous_beacon_entry() {
    use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
    let mut owner = world();
    let id = place(&mut owner, 1, "old hidden caption");
    let mut peer = world();
    assert_eq!(place(&mut peer, 0, "peer caption"), id);
    let builder = SnapshotBuilder::new();
    // Restore validates loaded team prototypes before clearing any roster.
    // Admit the same authored Enemy prototype, then save its empty roster.
    let mut source = world();
    let source_id = place(&mut source, 1, "source prototype");
    source.destroy_object(source_id).unwrap();
    source.process_destroy_list();
    // Preserve the admitted prototype but exercise a valid empty roster whose
    // saved allocator restarts at one, as the replacement boundary permits.
    source.set_next_object_id_for_restore(id);
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut owner).unwrap();
    assert!(owner.host_objects().registered_is_empty());
    assert_eq!(host_beacon_caption(&owner, id), None);
    assert!(!host_beacon_is_hidden(&owner, id));
    assert_eq!(place(&mut owner, 0, "new visible caption"), id);
    assert!(!host_beacon_is_hidden(&owner, id));
    assert_eq!(
        host_beacon_caption(&owner, id).as_deref(),
        Some("new visible caption")
    );
    assert_eq!(
        host_beacon_caption(&peer, id).as_deref(),
        Some("peer caption")
    );
    assert!(!host_beacon_is_hidden(&peer, id));
}

#[test]
fn actual_host_beacon_update_observes_strict_pulse_boundary_in_its_own_radar() {
    use game_engine::common::system::radar::RadarEventType;
    let mut owner = world();
    let id = place(&mut owner, 0, "owner");
    let mut peer = world();
    assert_eq!(place(&mut peer, 0, "peer"), id);
    let pulses = |world: &GameLogic| {
        world
            .radar()
            .get_active_events()
            .iter()
            .filter(|event| event.event_type == RadarEventType::BeaconPulse)
            .count()
    };
    let created = owner.timing.frame;
    tick_live_beacon_client_updates(&mut owner);
    assert_eq!(pulses(&owner), 0);
    owner.timing.frame = created + 30;
    tick_live_beacon_client_updates(&mut owner);
    assert_eq!(pulses(&owner), 0);
    owner.timing.frame = created + 31;
    tick_live_beacon_client_updates(&mut owner);
    assert_eq!(pulses(&owner), 1);
    assert_eq!(pulses(&peer), 0);
    peer.timing.frame = created + 31;
    tick_live_beacon_client_updates(&mut peer);
    assert_eq!(pulses(&peer), 1);
    assert_eq!(pulses(&owner), 1);
}

#[cfg(feature = "game_client")]
#[test]
fn beacon_smoke_tints_only_the_system_created_for_this_beacon() {
    use crate::game_logic::{NativeViewEffects, ScriptPresentationEffects};
    use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};

    const WHITE: &str = "BeaconSmokeFFFFFF";
    fn manager() -> ParticleSystemManager {
        let mut manager = ParticleSystemManager::new();
        let mut template = ParticleSystemTemplate::new(WHITE.into());
        template.info_mut().color_keys[1].frame = 10;
        template.info_mut().color_keys[1].color = [1.; 3];
        manager.register_template(std::sync::Arc::new(template));
        manager.finish_definition_admission();
        manager
    }

    struct View {
        receiving: ParticleSystemManager,
        peer: ParticleSystemManager,
        loans: usize,
    }
    impl NativeViewEffects for View {
        fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
            // A third loan after lookup and creation would resolve the same
            // numeric system ID in another match.
            self.loans += 1;
            Some(if self.loans < 3 {
                &mut self.receiving
            } else {
                &mut self.peer
            })
        }
        fn local_player_id(&self) -> u32 {
            0
        }
        fn host_epoch(&self) -> u64 {
            1
        }
        fn sample_slave(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: &str,
        ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
            unreachable!()
        }
        fn retire_physical_object_drawable(
            &mut self,
            _: &crate::game_logic::NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            unreachable!()
        }
        fn admit_factory_drawable(
            &mut self,
            _: crate::game_logic::NativeFactoryDrawableSource,
            _: game_client::core::game_client::NativeDrawableBirthContext,
            _: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            unreachable!()
        }
        fn body_visual_changed(
            &mut self,
            _: &crate::game_logic::NativeBodyVisualChange,
            _: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        ) -> Result<bool, String> {
            unreachable!()
        }
    }

    let mut logic = world();
    logic.get_player_mut(0).unwrap().color_rgb = (255, 0, 0);
    let beacon = place(&mut logic, 0, "red");
    let mut view = View {
        receiving: manager(),
        peer: manager(),
        loans: 0,
    };
    let id = view.peer.create_particle_system_at(WHITE, Vec3::ZERO).unwrap();
    tick_live_beacon_client_updates_with_effects(
        &mut logic,
        &mut ScriptPresentationEffects {
            view: Some(&mut view),
            ..Default::default()
        },
    );
    let smoke = view.receiving.find_particle_system(id).unwrap();
    assert_eq!(smoke.attached_object_id(), beacon.0);
    let peer = view.peer.find_particle_system(id).unwrap();
    assert_eq!(peer.info().color_keys[1].color, [1.; 3]);
    assert_eq!(smoke.info().color_keys[1].color, [1., 0., 0.]);
}
