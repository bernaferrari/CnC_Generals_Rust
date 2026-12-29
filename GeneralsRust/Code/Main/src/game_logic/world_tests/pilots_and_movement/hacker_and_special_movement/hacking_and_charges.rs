use super::*;

#[test]
fn internet_center_subdual_idles_occupant_hackers_and_resumes() {
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FAST_FRAMES, HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR,
    };
    use crate::game_logic::{
        ContainAdmission, ContainModuleKind, ContainModuleMetadata, HackInternetAIUpdateMetadata,
        KindOf, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);

    let mut hacker_t = ThingTemplate::new("TestHackerSubdual");
    hacker_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::MoneyHacker)
        .set_health(100.0);
    hacker_t.transport.transport_slot_count = Some(1);
    hacker_t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 0,
        pack_time_frames: 0,
        cash_update_delay_frames: HACKER_CASH_INTERVAL_FRAMES,
        cash_update_delay_fast_frames: HACKER_CASH_INTERVAL_FAST_FRAMES,
        regular_cash_amount: HACKER_CASH_REGULAR,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    logic.definitions.templates.insert("TestHackerSubdual".into(), hacker_t);

    let mut ic_t = ThingTemplate::new("TestInternetCenterSubdual");
    ic_t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSInternetCenter)
        .set_health(2000.0);
    ic_t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::InternetHack,
        slots: Some(8),
        admission: ContainAdmission::MoneyHackerOnly,
        ..Default::default()
    };
    logic
        .definitions.templates
        .insert("TestInternetCenterSubdual".into(), ic_t);

    let ic = logic
        .create_object("TestInternetCenterSubdual", Team::China, Vec3::ZERO)
        .expect("ic");
    if let Some(obj) = logic.host_object_mut(ic) {
        obj.set_status_under_construction(false);
    }
    let hacker = logic
        .create_object("TestHackerSubdual", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("hacker");
    assert!(logic.host_object_mut(ic).expect("ic").add_occupant(hacker));
    let ai_entry_frame = logic.timing.frame;
    if let Some((obj, fixture_partition_obj)) = logic.host_object_and_partition_mut(hacker) {
        obj.set_contained_by_with_partition_owner(Some(ic), true, fixture_partition_obj);
        obj.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.timing.frame = 0;
    logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(
        logic.hacker_income().is_hacking(hacker),
        "contained hacker must auto-start"
    );

    if let Some((obj, health_events)) = logic.host_object_and_health_events_mut(ic) {
        obj.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(
        !logic.hacker_income().is_hacking(hacker),
        "subdued IC must stop occupant hacking"
    );
    assert_eq!(
        logic.host_object(hacker).expect("rider").ai_state(),
        AIState::Idle,
        "occupants must go Idle"
    );

    let cash_at_stun = logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    logic.timing.frame = HACKER_CASH_INTERVAL_FAST_FRAMES + 2;
    logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(
        logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.resources.supplies)
            .unwrap_or(u32::MAX),
        cash_at_stun,
        "subdued IC must not deposit"
    );

    if let Some((obj, health_events)) = logic.host_object_and_health_events_mut(ic) {
        obj.set_disabled_subdued(
            false,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(
        logic.hacker_income().is_hacking(hacker),
        "IC un-subdual must resume HackInternet"
    );
}

#[test]
fn hacker_field_deposits_cash_on_interval() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR, HACKER_UNIT_CASH_PING_AUDIO,
    };
    use crate::game_logic::{HackInternetAIUpdateMetadata, KindOf, ThingTemplate};

    clear_test_template_voices();
    set_test_per_unit_sound(
        "TestHacker",
        HACKER_UNIT_CASH_PING_AUDIO,
        "ChinaHackerCashPing",
    );

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);

    if !game_logic.definitions.templates.contains_key("TestHacker") {
        let mut t = ThingTemplate::new("TestHacker");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
            unpack_time_frames: 219,
            pack_time_frames: 154,
            cash_update_delay_frames: HACKER_CASH_INTERVAL_FRAMES,
            cash_update_delay_fast_frames: 54,
            regular_cash_amount: HACKER_CASH_REGULAR,
            veteran_cash_amount: 6,
            elite_cash_amount: 8,
            heroic_cash_amount: 10,
            xp_per_cash_update: 1.0,
            pack_unpack_variation_factor: 0.5,
        });
        game_logic.definitions.templates.insert("TestHacker".to_string(), t);
    }

    let hacker_id = game_logic
        .create_object("TestHacker", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("hacker");

    let cash_before = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // Field residual: not auto-hacking until command.
    game_logic.timing.frame = 0;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(!game_logic.hacker_income().is_hacking(hacker_id));
    let ai_entry_frame = game_logic.timing.frame;
    game_logic.host_object_mut(hacker_id).unwrap().set_ai_state(
        crate::game_logic::AIState::Moving,
        ai_entry_frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );

    let rng_before = game_logic.timing.logic_random.seed_words();
    let expected_rng = game_engine::common::random_value::SessionRandom::from_state(
        game_logic.timing.logic_random.snapshot(),
    );
    let expected_unpack_frames = (219.0 * expected_rng.next_real(0.5, 1.5)) as u32;

    assert!(
        game_logic
            .start_hacker_internet_hack(hacker_id)
            .expect("checked hacker Idle entry"),
        "field start_hacking must succeed for living hacker"
    );
    assert_ne!(
        game_logic.timing.logic_random.seed_words(),
        rng_before,
        "unpacking with PackUnpackVariationFactor=0.5 must consume logic RNG"
    );
    assert_eq!(
        game_logic.hacker_income().peek_pack_until(hacker_id),
        Some(expected_unpack_frames),
        "unpack duration must match C++ UnpackTime * GameLogicRandomValueReal(0.5, 1.5)"
    );
    let started = game_logic.host_object(hacker_id).unwrap();
    assert_eq!(started.ai_state(), crate::game_logic::AIState::Idle);
    assert!(!started.orders.idle_mood_reset_pending);
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let mid = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before field interval");

    let first = expected_unpack_frames + HACKER_CASH_INTERVAL_FRAMES + 1;
    game_logic.timing.frame = first - 1;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.resources.supplies)
            .unwrap_or(0),
        cash_before,
        "C++ UNPACKING then field delay before first cash"
    );
    game_logic.queued_audio_events.clear();
    game_logic.timing.frame = first;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let cash_after = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(HACKER_CASH_REGULAR),
        "field hacker must deposit residual ${HACKER_CASH_REGULAR}"
    );
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.statistics.money_earned())
            .unwrap_or(0),
        HACKER_CASH_REGULAR
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "ChinaHackerCashPing" && e.object_id == Some(hacker_id) }),
        "UnitCashPing must play the authored per-unit event: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != HACKER_UNIT_CASH_PING_AUDIO),
        "must not queue the UnitCashPing slot token: {:?}",
        game_logic.queued_audio_events
    );
    assert_eq!(game_logic.hacker_deposits(), 1);
    assert_eq!(game_logic.hacker_cash_total(), HACKER_CASH_REGULAR);
    // Field path is not internet-center classified.
    assert_eq!(game_logic.hacker_income().internet_center_deposits(), 0);
    clear_test_template_voices();
}

#[test]
fn hacker_move_command_stops_hacking() {
    use crate::game_logic::host_hacker_income::{HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR};
    use crate::game_logic::{HackInternetAIUpdateMetadata, KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let mut t = ThingTemplate::new("TestHackerMoveStop");
    t.add_kind_of(KindOf::Infantry).set_health(100.0);
    t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 0,
        pack_time_frames: 0,
        cash_update_delay_frames: HACKER_CASH_INTERVAL_FRAMES,
        cash_update_delay_fast_frames: 54,
        regular_cash_amount: HACKER_CASH_REGULAR,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    game_logic
        .definitions.templates
        .insert("TestHackerMoveStop".to_string(), t);

    let hacker_id = game_logic
        .create_object("TestHackerMoveStop", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("hacker");
    assert!(
        game_logic
            .start_hacker_internet_hack(hacker_id)
            .expect("checked hacker Idle entry")
    );
    assert!(game_logic.hacker_income().is_hacking(hacker_id));
    assert!(game_logic.unit_command_move_to(hacker_id, Vec3::new(40.0, 0.0, 0.0)));
    assert!(
        !game_logic.hacker_income().is_hacking(hacker_id),
        "move must PACKING-stop hack cash"
    );
    game_logic.timing.frame = HACKER_CASH_INTERVAL_FRAMES + 1;
    // ensure_test_player_for_team seeds 100_000 supplies; assert the packed
    // hacker credited nothing rather than an absolute zero balance.
    let cash_before_income = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let cash_after_income = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after_income, cash_before_income,
        "no cash after packing"
    );
}

#[test]
fn hacker_field_unpack_stamps_unpacking_then_firing_a() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_enum_table_residual::{firing_a_model_bit, unpacking_model_bit};
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR, HACKER_UNIT_UNPACK_AUDIO,
        HackerInternetPhase,
    };
    use crate::game_logic::{HackInternetAIUpdateMetadata, KindOf, ThingTemplate};

    clear_test_template_voices();
    set_test_per_unit_sound(
        "TestHackerUnpackPose",
        HACKER_UNIT_UNPACK_AUDIO,
        "ChinaHackerVoiceUnpack",
    );
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let mut t = ThingTemplate::new("TestHackerUnpackPose");
    t.add_kind_of(KindOf::Infantry).set_health(100.0);
    t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 2,
        pack_time_frames: 2,
        cash_update_delay_frames: HACKER_CASH_INTERVAL_FRAMES,
        cash_update_delay_fast_frames: 54,
        regular_cash_amount: HACKER_CASH_REGULAR,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    game_logic
        .definitions.templates
        .insert("TestHackerUnpackPose".to_string(), t);
    let hacker_id = game_logic
        .create_object("TestHackerUnpackPose", Team::China, Vec3::ZERO)
        .expect("hacker");
    assert!(
        game_logic
            .start_hacker_internet_hack(hacker_id)
            .expect("checked hacker Idle entry")
    );
    let bits = game_logic.objects[&hacker_id].model_condition_bits;
    assert_ne!(bits & (1u128 << unpacking_model_bit()), 0);
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == "ChinaHackerVoiceUnpack" && e.object_id == Some(hacker_id)
        }),
        "UnitUnpack must play the authored per-unit event: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != HACKER_UNIT_UNPACK_AUDIO),
        "must not queue the UnitUnpack slot token: {:?}",
        game_logic.queued_audio_events
    );
    assert_eq!(
        game_logic.hacker_income().pack_phase(hacker_id),
        Some(HackerInternetPhase::Unpacking)
    );

    game_logic.timing.frame = 2;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let bits = game_logic.objects[&hacker_id].model_condition_bits;
    assert_eq!(bits & (1u128 << unpacking_model_bit()), 0);
    assert_ne!(bits & (1u128 << firing_a_model_bit()), 0);
    assert_eq!(
        game_logic.hacker_income().pack_phase(hacker_id),
        Some(HackerInternetPhase::Hacking)
    );
    clear_test_template_voices();
}

#[test]
fn hacker_move_while_hacking_packs_before_walking() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_enum_table_residual::packing_model_bit;
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR, HACKER_UNIT_PACK_AUDIO,
        HackerInternetPhase,
    };
    use crate::game_logic::{HackInternetAIUpdateMetadata, KindOf, ThingTemplate};

    clear_test_template_voices();
    set_test_per_unit_sound(
        "TestHackerPackHold",
        HACKER_UNIT_PACK_AUDIO,
        "ChinaHackerVoicePack",
    );
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let mut t = ThingTemplate::new("TestHackerPackHold");
    t.add_kind_of(KindOf::Infantry).set_health(100.0);
    t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 0,
        pack_time_frames: 3,
        cash_update_delay_frames: HACKER_CASH_INTERVAL_FRAMES,
        cash_update_delay_fast_frames: 54,
        regular_cash_amount: HACKER_CASH_REGULAR,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    game_logic
        .definitions.templates
        .insert("TestHackerPackHold".to_string(), t);
    let hacker_id = game_logic
        .create_object("TestHackerPackHold", Team::China, Vec3::ZERO)
        .expect("hacker");
    assert!(
        game_logic
            .start_hacker_internet_hack(hacker_id)
            .expect("checked hacker Idle entry")
    );
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.hacker_income().pack_phase(hacker_id),
        Some(HackerInternetPhase::Hacking)
    );

    game_logic.queued_audio_events.clear();
    assert!(game_logic.unit_command_move_to(hacker_id, Vec3::new(40.0, 0.0, 0.0)));
    assert!(!game_logic.hacker_income().is_hacking(hacker_id));
    assert_eq!(
        game_logic.hacker_income().pack_phase(hacker_id),
        Some(HackerInternetPhase::Packing)
    );
    assert_ne!(
        game_logic.objects[&hacker_id].model_condition_bits & (1u128 << packing_model_bit()),
        0
    );
    assert_ne!(game_logic.objects[&hacker_id].ai_state(), AIState::Moving);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "ChinaHackerVoicePack" && e.object_id == Some(hacker_id) }),
        "UnitPack must play the authored per-unit event: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != HACKER_UNIT_PACK_AUDIO),
        "must not queue the UnitPack slot token: {:?}",
        game_logic.queued_audio_events
    );

    game_logic.timing.frame = 3;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.objects[&hacker_id].ai_state(), AIState::Moving);
    clear_test_template_voices();
}

#[test]
fn sticky_bomb_plays_authored_created_and_ping_sounds() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_mines::{
        HostMineKind, STICKY_BOMB_CREATED_AUDIO, TANK_HUNTER_TNT_OBJECT, UNIT_BOMB_PING_AUDIO,
        UNIT_BOMB_PING_FRAMES,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    clear_test_template_voices();
    set_test_per_unit_sound(
        TANK_HUNTER_TNT_OBJECT,
        STICKY_BOMB_CREATED_AUDIO,
        "TNTStickyBombCreated",
    );
    set_test_per_unit_sound(
        TANK_HUNTER_TNT_OBJECT,
        UNIT_BOMB_PING_AUDIO,
        "TNTStickyBombPing",
    );
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut charge_t = ThingTemplate::new(TANK_HUNTER_TNT_OBJECT);
    charge_t.add_kind_of(KindOf::Mine).set_health(1.0);
    logic
        .definitions.templates
        .insert(TANK_HUNTER_TNT_OBJECT.to_string(), charge_t);
    let mut tgt_t = ThingTemplate::new("StickyVic");
    tgt_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("StickyVic".into(), tgt_t);
    let target = logic
        .create_object("StickyVic", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("target");
    let charge = logic
        .place_mine_kind(
            HostMineKind::TimedDemoCharge,
            TANK_HUNTER_TNT_OBJECT,
            Team::GLA,
            Vec3::new(10.0, 0.0, 10.0),
            None,
            Some(target),
            Some(300),
        )
        .expect("charge");
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "TNTStickyBombCreated" && e.position.is_some() }),
        "StickyBombCreated must play the authored event at bomb pos: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != STICKY_BOMB_CREATED_AUDIO),
        "must not queue the StickyBombCreated slot token: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    let ping_at = logic
        .objects
        .get(&charge)
        .and_then(|o| o.effects.mine_data.as_ref())
        .and_then(|md| md.next_ping_frame)
        .unwrap_or(UNIT_BOMB_PING_FRAMES);
    logic.timing.frame = ping_at;
    logic
        .update_sticky_bomb_attachments_with_effects(&mut Default::default())
        .unwrap();
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "TNTStickyBombPing" && e.object_id == Some(charge) }),
        "UnitBombPing must play the authored event on the charge: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != UNIT_BOMB_PING_AUDIO),
        "must not queue the UnitBombPing slot token: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn sticky_bomb_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::host_mines::{
        HostMineKind, STICKY_BOMB_CREATED_AUDIO, UNIT_BOMB_PING_AUDIO,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    clear_test_template_voices();
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([(
        "silent-sticky.ini".into(),
        "Object SilentSticky\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\nEnd\n".into(),
    )]).expect("authored silent sticky charge");
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let charge = logic
        .place_mine_kind(
            HostMineKind::RemoteDemoCharge,
            "SilentSticky",
            Team::GLA,
            Vec3::ZERO,
            None,
            None,
            None,
        )
        .expect("charge");
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != STICKY_BOMB_CREATED_AUDIO
                && e.event_type != "SilentStickyStickyBombCreated"
        }),
        "missing StickyBombCreated must stay silent: {:?}",
        logic.queued_audio_events
    );
    logic.queued_audio_events.clear();
    logic.timing.frame = 30;
    logic
        .update_sticky_bomb_attachments_with_effects(&mut Default::default())
        .unwrap();
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != UNIT_BOMB_PING_AUDIO),
        "missing UnitBombPing must stay silent: {:?}",
        logic.queued_audio_events
    );
    let _ = charge;
}

#[test]
fn hacker_rejects_non_hacker() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if !game_logic.definitions.templates.contains_key("TestRedGuard") {
        let mut t = ThingTemplate::new("TestRedGuard");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        game_logic.definitions.templates.insert("TestRedGuard".to_string(), t);
    }
    let id = game_logic
        .create_object("TestRedGuard", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("red guard");
    assert!(
        !game_logic
            .start_hacker_internet_hack(id)
            .expect("checked hacker Idle entry")
    );
    assert!(!game_logic.hacker_income().is_hacking(id));
}

#[test]
fn steal_cash_hack_command_transfers_cash_after_reach() {
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::China, Team::GLA);

    // Seed victim cash so steal is observable on both sides.
    {
        let victim = game_logic
            .get_player_mut_by_team(Team::GLA)
            .expect("GLA player");
        victim.resources.supplies = 5_000;
    }
    let attacker_cash_before = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);

    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("lotus should be created");
    // TestBuilding is residual cash-generator template name.
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.hero_abilities().cash_steals,
        0,
        "cash hack must not resolve at issue range"
    );
    {
        let lotus = game_logic
            .host_object(lotus_id)
            .expect("lotus should exist");
        assert_eq!(
            lotus.ai_state(),
            AIState::SpecialAbility,
            "steal cash must enter SpecialAbility on issue"
        );
    }

    // StartAbilityRange 150: mid-range should still complete.
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus should exist");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace precedes Unpack 6730ms + Prep 6000ms before trigger.
    // The facing slice consumes a variable number of ticks at the unit's
    // turn rate, so drive the channel to its trigger with bounded per-frame
    // ticks instead of a fixed big-dt budget.
    for _ in 0..1200 {
        if game_logic.hero_abilities().cash_steals > 0 {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    assert!(
        game_logic.hero_abilities().cash_steals >= 1,
        "steal cash counter must increment"
    );
    assert_eq!(
        game_logic.hero_abilities().cash_stolen_total,
        crate::game_logic::host_hero_abilities::STEAL_CASH_DEFAULT_AMOUNT
    );
    let attacker_cash_after = game_logic
        .roster.players
        .values()
        .find(|p| p.team == Team::China)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert!(
        attacker_cash_after > attacker_cash_before,
        "attacker must gain cash (before={attacker_cash_before}, after={attacker_cash_after})"
    );
    let victim_cash = game_logic
        .roster.players
        .values()
        .find(|p| p.team == Team::GLA)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert!(
        victim_cash < 5_000,
        "victim must lose cash (remaining={victim_cash})"
    );
}

#[test]
fn steal_cash_hack_awards_lotus_award_xp_for_triggering() {
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::China, Team::GLA);
    {
        let victim = game_logic
            .get_player_mut_by_team(Team::GLA)
            .expect("GLA player");
        victim.resources.supplies = 5_000;
    }

    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    {
        let lotus = game_logic.host_object_mut(lotus_id).expect("lotus");
        lotus.template_mut().veterancy.is_trainable = true;
    }
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ leftover SpecialAbilityUpdate: NeedToFace, Unpack 6730ms, Prep
    // 6000ms. Facing consumes a variable number of ticks at the unit's turn
    // rate; drive the channel to its trigger with bounded per-frame ticks.
    for _ in 0..1200 {
        if game_logic.hero_abilities().cash_stolen_total > 0 {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    let lotus = game_logic.host_object(lotus_id).expect("lotus after steal");
    assert_eq!(
        lotus.veterancy.experience.current,
        crate::game_logic::host_hero_abilities::LOTUS_STEAL_AWARD_XP as f32,
        "StealCashHack must grant AwardXPForTriggering=20"
    );
    assert!(
        game_logic.hero_abilities().cash_stolen_total > 0,
        "steal trigger that awards XP must also steal cash"
    );
}

#[test]
fn steal_cash_hack_rejects_non_lotus_and_non_cash_targets() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::China, Team::GLA);

    let tank_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("tank");
    let supply_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("barracks");

    // Non-lotus unit cannot steal.
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack {
            target_id: supply_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let tank = game_logic.host_object(tank_id).expect("tank");
        assert_ne!(
            tank.ai_state(),
            AIState::SpecialAbility,
            "non-lotus must not enter StealCashHack"
        );
    }

    // Lotus cannot steal from non-cash-generator barracks.
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("lotus");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack {
            target_id: barracks_id,
        },
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let lotus = game_logic.host_object(lotus_id).expect("lotus");
        assert_ne!(
            lotus.ai_state(),
            AIState::SpecialAbility,
            "steal cash rejects non-cash-generator structure"
        );
    }
    assert_eq!(game_logic.hero_abilities().cash_steals, 0);
}

#[test]
fn steal_cash_hack_uses_controlling_players_not_faction_slot() {
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut china_bystander = Player::new(11, Team::China, "ChinaBystander", true);
    china_bystander.resources.supplies = 9_000;
    game_logic.add_player(china_bystander);
    let mut gla_victim = Player::new(12, Team::GLA, "GlaVictim", true);
    gla_victim.resources.supplies = 5_000;
    game_logic.add_player(gla_victim);
    game_logic
        .get_player_mut(1)
        .unwrap()
        .set_map_relationship(12, game_engine::common::game_common::Relationship::Enemies);
    if let Some(slot) = game_logic.get_player_mut(2) {
        slot.resources.supplies = 1;
    }

    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    if let Some(lotus) = game_logic.host_object_mut(lotus_id) {
        lotus.owner_player_id = Some(1);
    }
    if let Some(target) = game_logic.host_object_mut(target_id) {
        target.owner_player_id = Some(12);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace → Unpack → Prep; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to trigger with bounded ticks.
    for _ in 0..1200 {
        if game_logic.hero_abilities().cash_stolen_total > 0 {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    let china_caster = game_logic
        .get_player(1)
        .expect("china caster")
        .resources
        .supplies;
    let china_other = game_logic
        .get_player(11)
        .expect("china other")
        .resources
        .supplies;
    let gla_slot = game_logic
        .get_player(2)
        .expect("gla slot")
        .resources
        .supplies;
    let gla_owner = game_logic
        .get_player(12)
        .expect("gla owner")
        .resources
        .supplies;
    assert_eq!(
        china_other, 9_000,
        "same-faction bystander must not bank Lotus steal"
    );
    assert_eq!(gla_slot, 1, "first GLA slot must not be the victim");
    assert_eq!(gla_owner, 4_000, "building owner must lose 1000");
    assert!(
        china_caster >= 1_000,
        "Lotus controller must receive the steal (have {china_caster})"
    );
}

fn lotus_preparing_cash_hack() -> (GameLogic, ObjectId, ObjectId) {
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::China, Team::GLA);
    {
        let victim = game_logic.get_player_mut_by_team(Team::GLA).expect("gla");
        victim.resources.supplies = 5_000;
    }
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
    }
    // C++ NeedToFace → Unpack → Prep; facing consumes a variable number of
    // ticks at the unit's turn rate — reach mid-prep with bounded ticks.
    for _ in 0..1200 {
        if game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .map(|ch| ch.phase)
            == Some(SpecialAbilityPhase::Preparing)
        {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let phase = game_logic
        .hero_abilities()
        .ability_channel(lotus_id)
        .map(|ch| ch.phase);
    assert_eq!(phase, Some(SpecialAbilityPhase::Preparing), "must be mid-prep");
    (game_logic, lotus_id, target_id)
}

#[test]
fn ability_diplomacy_cash_hack_stops_when_target_becomes_neutral_during_prep() {
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    use game_engine::common::game_common::Relationship;

    let (mut world, lotus, target) = lotus_preparing_cash_hack();
    world
        .get_player_mut(1)
        .unwrap()
        .set_map_relationship(2, Relationship::Neutral);
    world
        .update_ai(&[lotus, target], LOGIC_FRAME_TIMESTEP)
        .unwrap();
    assert_ne!(
        world
            .hero_abilities()
            .ability_channel(lotus)
            .map(|channel| channel.phase),
        Some(SpecialAbilityPhase::Preparing)
    );
    assert_eq!(world.hero_abilities().cash_stolen_total, 0);
    assert_eq!(world.get_player(2).unwrap().resources.supplies, 5_000);
}

#[test]
fn lotus_prep_aborts_when_target_stealthed() {
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    let (mut game_logic, lotus_id, target_id) = lotus_preparing_cash_hack();
    if let Some(target) = game_logic.host_object_mut(target_id) {
        target.set_status_stealthed(true);
        target.set_status_detected(false);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 0.2)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.hero_abilities().cash_stolen_total,
        0,
        "stealthed target must abort Lotus steal"
    );
    let phase = game_logic
        .hero_abilities()
        .ability_channel(lotus_id)
        .map(|ch| ch.phase);
    assert!(
        phase != Some(SpecialAbilityPhase::Preparing),
        "prep must pack or end after stealth abort, got {phase:?}"
    );
}

#[test]
fn lotus_unpack_sets_model_and_unpack_sound() {
    use crate::game_logic::host_enum_table_residual::unpacking_model_bit;
    use crate::game_logic::host_hero_abilities::{LOTUS_UNPACK_SOUND, SpecialAbilityPhase};
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::China, Team::GLA);
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
        // Already facing the target (C++ NeedToFace is satisfied), so the AI-only
        // frames below reach Unpack without needing locomotor turning.
        lotus.set_orientation_with_partition_owner(
            std::f32::consts::PI,
            fixture_partition_lotus,
        );
    }
    game_logic.queued_audio_events.clear();
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0)
        .expect("receiving AI operation succeeds");
    let lotus = game_logic.host_object(lotus_id).expect("lotus");
    assert_ne!(
        lotus.model_condition_bits & (1u128 << unpacking_model_bit()),
        0,
        "Lotus unpack must set MODELCONDITION_UNPACKING"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == LOTUS_UNPACK_SOUND),
        "Lotus unpack must queue BlackLotusUnpack"
    );
    assert_eq!(
        game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .map(|ch| ch.phase),
        Some(SpecialAbilityPhase::Unpacking)
    );
}

#[test]
fn hacker_pack_unpack_variation_factor_varies_durations_and_consumes_logic_rng() {
    use crate::game_logic::host_hacker_income::{HackerInternetPhase, PendingHackerCommand};
    use crate::game_logic::thing::HackInternetAIUpdateMetadata;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut tpl = ThingTemplate::new("VariedHacker");
    tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tpl.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 219,
        pack_time_frames: 154,
        cash_update_delay_frames: 60,
        cash_update_delay_fast_frames: 54,
        regular_cash_amount: 5,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.5,
    });
    logic.definitions.templates.insert("VariedHacker".to_string(), tpl);

    let mut zero_tpl = ThingTemplate::new("DeterministicHacker");
    zero_tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    zero_tpl.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 219,
        pack_time_frames: 154,
        cash_update_delay_frames: 60,
        cash_update_delay_fast_frames: 54,
        regular_cash_amount: 5,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    logic
        .definitions.templates
        .insert("DeterministicHacker".to_string(), zero_tpl);

    let hacker = logic
        .create_object("VariedHacker", Team::China, Vec3::ZERO)
        .unwrap();
    let deterministic = logic
        .create_object("DeterministicHacker", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();

    logic.timing.logic_random.seed_random(0x1357_2468);
    let expected = game_engine::common::random_value::SessionRandom::from_state(
        logic.timing.logic_random.snapshot(),
    );
    let expected_unpack = (219.0 * expected.next_real(0.5, 1.5)) as u32;

    logic.timing.frame = 10;
    assert!(logic.start_hacker_internet_hack(hacker).unwrap());
    assert_eq!(logic.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        logic.hacker_income().peek_pack_until(hacker),
        Some(10 + expected_unpack)
    );
    assert_eq!(
        logic.hacker_income().pack_phase(hacker),
        Some(HackerInternetPhase::Unpacking)
    );

    // Finish unpacking into HACK_INTERNET.
    logic.timing.frame = 10 + expected_unpack;
    logic.update_hacker_income().unwrap();
    assert_eq!(
        logic.hacker_income().pack_phase(hacker),
        Some(HackerInternetPhase::Hacking)
    );

    // Issuing a move while HACK_INTERNET enters PACKING with 1 RNG draw.
    let expected_pack = (154.0 * expected.next_real(0.5, 1.5)) as u32;
    let pack_start_frame = 20 + expected_unpack;
    logic.timing.frame = pack_start_frame;
    let first_goal = Vec3::new(40.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(hacker, first_goal);
    assert_eq!(logic.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        logic.hacker_income().pack_phase(hacker),
        Some(HackerInternetPhase::Packing)
    );
    assert_eq!(
        logic.hacker_income().peek_pack_until(hacker),
        Some(pack_start_frame + expected_pack)
    );
    assert_eq!(
        logic.hacker_income().peek_pending_command(hacker),
        Some(PendingHackerCommand::MoveTo(first_goal))
    );

    // Issuing another move while already PACKING replaces the pending command
    // without restarting the timer or consuming another RNG draw (C++
    // HackInternetAIUpdate.cpp:113-125).
    logic.timing.frame = pack_start_frame + 5;
    let second_goal = Vec3::new(80.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(hacker, second_goal);
    assert_eq!(logic.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        logic.hacker_income().peek_pack_until(hacker),
        Some(pack_start_frame + expected_pack)
    );
    assert_eq!(
        logic.hacker_income().peek_pending_command(hacker),
        Some(PendingHackerCommand::MoveTo(second_goal))
    );

    // PackUnpackVariationFactor = 0.0 consumes zero RNG draws for both unpack and pack.
    let rng_before_zero = logic.timing.logic_random.seed_words();
    logic.timing.frame = 500;
    assert!(logic.start_hacker_internet_hack(deterministic).unwrap());
    assert_eq!(logic.timing.logic_random.seed_words(), rng_before_zero);
    assert_eq!(
        logic.hacker_income().peek_pack_until(deterministic),
        Some(500 + 219)
    );
    logic.timing.frame = 500 + 219;
    logic.update_hacker_income().unwrap();
    let _ = logic.unit_command_move_to(deterministic, Vec3::new(30.0, 0.0, 0.0));
    assert_eq!(logic.timing.logic_random.seed_words(), rng_before_zero);
    assert_eq!(
        logic.hacker_income().peek_pack_until(deterministic),
        Some(500 + 219 + 154)
    );
}
