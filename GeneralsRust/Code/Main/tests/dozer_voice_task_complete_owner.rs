//! A completed Dozer task resolves VoiceTaskComplete from its receiving Object.
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use glam::Vec3;

fn world_with_task_voice(sound: &str) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "TaskVoice.ini".into(),
            format!(
                "Object SharedTaskDozer\n KindOf = SELECTABLE VEHICLE DOZER\n Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor\n VoiceTaskComplete = {sound}\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = DozerAIUpdate AI\n RepairHealthPercentPerSecond = 2\n End\nEnd\n\
                 Object SharedTaskSite\n KindOf = STRUCTURE SELECTABLE IMMOBILE\n BuildCost = 0\n BuildTime = 10\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\nEnd\n"
            ),
        )])
        .unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    let owner = 0;
    world.add_player(Player::new(owner, Team::USA, "Builder", true));
    assert!(world.select_local_player(Some(owner)));
    let dozer = world
        .create_object_for_player("SharedTaskDozer", owner, Vec3::ZERO)
        .expect("create receiving Dozer");
    let site = world
        .create_object_under_construction_for_player("SharedTaskSite", owner, Vec3::ZERO, 0.0)
        .unwrap()
        .expect("create receiving construction site");
    // Start just before completion so the test needs only the final build action.
    world
        .host_object_mut(site)
        .unwrap()
        .work
        .construction
        .percent = 0.999;
    // DozerAIUpdate selects orders from positive logic frames.
    world.update_with_dt(1.0 / 30.0);
    assert!(world.resume_construction(&[dozer], site).unwrap());
    (world, site)
}

fn complete_task(world: &mut GameLogic, site: ObjectId) -> Vec<String> {
    for _ in 0..300 {
        world.update_with_dt(1.0 / 30.0);
        if !world.host_object(site).unwrap().status.under_construction {
            return world
                .queued_audio_events
                .drain_requests()
                .into_iter()
                .map(|request| request.event_type)
                .filter(|event| event.ends_with("TaskVoice"))
                .collect();
        }
    }
    panic!("dozer did not finish construction");
}

#[test]
fn same_id_worlds_emit_their_own_live_dozer_task_complete_voice() {
    let (mut first, first_site) = world_with_task_voice("FirstTaskVoice");
    let (mut peer, peer_site) = world_with_task_voice("PeerTaskVoice");
    assert_eq!(first_site, peer_site);
    assert_eq!(complete_task(&mut first, first_site), ["FirstTaskVoice"]);
    assert_eq!(complete_task(&mut peer, peer_site), ["PeerTaskVoice"]);
}

#[test]
fn remote_builder_completes_without_a_local_voice() {
    let (mut world, site) = world_with_task_voice("RemoteTaskVoice");
    world.add_player(Player::new(1, Team::China, "Listener", true));
    assert!(world.select_local_player(Some(1)));
    assert!(complete_task(&mut world, site).is_empty());
}
