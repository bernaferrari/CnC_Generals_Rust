//! Behavior suite extracted from `pilots_and_movement`.
use generals_sim::scripting::events::PlayerEventKind;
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
    hacker_t.transport_slot_count = Some(1);
    hacker_t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
    logic.templates.insert("TestHackerSubdual".into(), hacker_t);

    let mut ic_t = ThingTemplate::new("TestInternetCenterSubdual");
    ic_t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSInternetCenter)
        .set_health(2000.0);
    ic_t.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::InternetHack,
        slots: Some(8),
        admission: ContainAdmission::MoneyHackerOnly,
        ..Default::default()
    };
    logic
        .templates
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
    let ai_entry_frame = logic.frame;
    if let Some((obj, fixture_partition_obj)) = logic.host_object_and_partition_mut(hacker) {
        obj.set_contained_by_with_partition_owner(Some(ic), true, fixture_partition_obj);
        obj.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.frame = 0;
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
    logic.frame = HACKER_CASH_INTERVAL_FAST_FRAMES + 2;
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

    if !game_logic.templates.contains_key("TestHacker") {
        let mut t = ThingTemplate::new("TestHacker");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
        game_logic.templates.insert("TestHacker".to_string(), t);
    }

    let hacker_id = game_logic
        .create_object("TestHacker", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("hacker");

    let cash_before = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // Field residual: not auto-hacking until command.
    game_logic.frame = 0;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(!game_logic.hacker_income().is_hacking(hacker_id));
    let ai_entry_frame = game_logic.frame;
    game_logic.host_object_mut(hacker_id).unwrap().set_ai_state(
        crate::game_logic::AIState::Moving,
        ai_entry_frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );

    let rng_before = game_logic.logic_random.seed_words();
    let expected_rng = game_engine::common::random_value::SessionRandom::from_state(
        game_logic.logic_random.snapshot(),
    );
    let expected_unpack_frames = (219.0 * expected_rng.next_real(0.5, 1.5)) as u32;

    assert!(
        game_logic
            .start_hacker_internet_hack(hacker_id)
            .expect("checked hacker Idle entry"),
        "field start_hacking must succeed for living hacker"
    );
    assert_ne!(
        game_logic.logic_random.seed_words(),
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
    assert!(!started.idle_mood_reset_pending);
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let mid = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before field interval");

    let first = expected_unpack_frames + HACKER_CASH_INTERVAL_FRAMES + 1;
    game_logic.frame = first - 1;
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
    game_logic.frame = first;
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
    t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
        .templates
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
    game_logic.frame = HACKER_CASH_INTERVAL_FRAMES + 1;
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
    t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
        .templates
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

    game_logic.frame = 2;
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
    t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
        .templates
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

    game_logic.frame = 3;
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
        .templates
        .insert(TANK_HUNTER_TNT_OBJECT.to_string(), charge_t);
    let mut tgt_t = ThingTemplate::new("StickyVic");
    tgt_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.templates.insert("StickyVic".into(), tgt_t);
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
        .and_then(|o| o.mine_data.as_ref())
        .and_then(|md| md.next_ping_frame)
        .unwrap_or(UNIT_BOMB_PING_FRAMES);
    logic.frame = ping_at;
    logic.update_sticky_bomb_attachments();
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
    logic.frame = 30;
    logic.update_sticky_bomb_attachments();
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
    if !game_logic.templates.contains_key("TestRedGuard") {
        let mut t = ThingTemplate::new("TestRedGuard");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        game_logic.templates.insert("TestRedGuard".to_string(), t);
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
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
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
        .players
        .values()
        .find(|p| p.team == Team::China)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert!(
        attacker_cash_after > attacker_cash_before,
        "attacker must gain cash (before={attacker_cash_before}, after={attacker_cash_after})"
    );
    let victim_cash = game_logic
        .players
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
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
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
        lotus.template_mut().is_trainable = true;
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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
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
        lotus.experience.current,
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
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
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

#[test]
fn lotus_prep_aborts_when_target_stealthed() {
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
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
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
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
fn special_ability_trigger_queues_ini_trigger_sound() {
    use crate::game_logic::host_hero_abilities::LOTUS_TRIGGER_SOUND;
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    if let Some(template) = game_logic.templates.get_mut("ChinaInfantryBlackLotus") {
        template.leftover_sa_trigger_sound = Some(LOTUS_TRIGGER_SOUND.to_string());
    }
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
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
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace → Unpack → Prep; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to trigger with bounded ticks.
    game_logic.queued_audio_events.clear();
    for _ in 0..1200 {
        if game_logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == LOTUS_TRIGGER_SOUND)
        {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == LOTUS_TRIGGER_SOUND),
        "leftover_sa trigger must queue INI TriggerSound BlackLotusTrigger, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        game_logic.queued_audio_events.iter().all(|event| {
            event.event_type != "BlackLotusStealCash"
                && event.event_type != "BlackLotusDisableVehicle"
                && event.event_type != "BlackLotusCaptureBuilding"
        }),
        "leftover_sa trigger must not invent cash/disable/capture SFX names"
    );
}

#[test]
fn special_ability_hot_swap_aborts_in_flight_channel() {
    use crate::game_logic::host_hero_abilities::{SpecialAbilityKind, SpecialAbilityPhase};
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let supply_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("tank");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack {
            target_id: supply_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(supply_id);
    }
    game_logic
        .update_ai(&[lotus_id, supply_id], 1.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[lotus_id, supply_id], 1.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .map(|ch| ch.kind),
        Some(SpecialAbilityKind::StealCash)
    );
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id: tank_id },
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .is_none(),
        "new leftover SA must onExit the in-flight steal channel"
    );
    {
        let ai_entry_frame = game_logic.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(10.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.target = Some(tank_id);
    }
    game_logic
        .update_ai(&[lotus_id, tank_id], 1.0)
        .expect("receiving AI operation succeeds");
    let kind = game_logic
        .hero_abilities()
        .ability_channel(lotus_id)
        .map(|ch| ch.kind);
    assert!(
        kind != Some(SpecialAbilityKind::StealCash),
        "hot-swap must not keep the steal leftover timer, got {kind:?}"
    );
    let _ = SpecialAbilityPhase::Facing;
}

#[test]
fn burton_flips_180_after_unpack() {
    use crate::game_logic::ChargePlantAbilityMetadata;
    let mut game_logic = GameLogic::new();
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    burton
        .charge_plant_abilities
        .push(ChargePlantAbilityMetadata {
            special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
            unpack_time_ms: 200,
            pack_time_ms: 0,
            pack_unpack_variation_factor: 0.0,
            flee_range_after_completion: 0.0,
            flip_object_after_unpacking: true,
            flip_object_after_packing: false,
            ..Default::default()
        });
    // Turning to face the target is the locomotor's job (C++ AIUpdateInterface turn).
    game_logic.admit_default_locomotors_if_unadmitted();
    burton.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    game_logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = game_logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bldg");
    let facing_before = game_logic
        .host_object(burton_id)
        .expect("burton")
        .get_orientation();
    game_logic.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(burton) = game_logic.host_object_mut(burton_id) {
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; the facing slice consumes a variable
    // number of ticks at the unit's turn rate, so a total-delta assert from
    // spawn is timeline-dependent. Capture the orientation at the Unpacking
    // boundary and assert the flip residual itself (~PI across unpack end).
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    let mut unpack_start_orientation: Option<f32> = None;
    for _ in 0..600 {
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
        let phase = game_logic
            .hero_abilities()
            .ability_channel(burton_id)
            .map(|ch| ch.phase);
        if phase == Some(SpecialAbilityPhase::Unpacking) {
            if unpack_start_orientation.is_none() {
                unpack_start_orientation = Some(
                    game_logic
                        .host_object(burton_id)
                        .expect("burton")
                        .get_orientation(),
                );
            }
        } else if unpack_start_orientation.is_some() {
            break;
        }
    }
    let unpack_start = unpack_start_orientation.expect("channel must reach Unpacking");
    let facing_after = game_logic
        .host_object(burton_id)
        .expect("burton")
        .get_orientation();
    let delta = (facing_after - unpack_start).abs();
    assert!(
        (delta - std::f32::consts::PI).abs() < 0.05,
        "Burton must rotate ~PI after unpack (unpack_start={unpack_start} after={facing_after})"
    );
}

#[test]
fn plant_start_range_requires_approach_los() {
    let mut blocked = GameLogic::new();
    ensure_test_structure_template(&mut blocked);
    ensure_test_player_for_team(&mut blocked, Team::USA);
    ensure_test_player_for_team(&mut blocked, Team::GLA);
    install_test_mid_ridge(&mut blocked);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    blocked
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = blocked
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(-80.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = blocked
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("bldg");
    let ai_entry_frame = blocked.frame;
    if let Some(unit) = blocked.host_object_mut(burton_id) {
        unit.set_selection_radius(80.0);
        unit.target = Some(target_id);
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(target) = blocked.host_object_mut(target_id) {
        target.set_selection_radius(80.0);
    }
    blocked.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    blocked
        .update_ai(&[burton_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        blocked
            .hero_abilities()
            .ability_channel(burton_id)
            .is_none(),
        "blocked terrain LOS must not start Burton plant unpack"
    );

    let mut clear = GameLogic::new();
    ensure_test_structure_template(&mut clear);
    ensure_test_player_for_team(&mut clear, Team::USA);
    ensure_test_player_for_team(&mut clear, Team::GLA);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    clear
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = clear
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(-80.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = clear
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("bldg");
    let ai_entry_frame = clear.frame;
    if let Some(unit) = clear.host_object_mut(burton_id) {
        unit.set_selection_radius(80.0);
        unit.target = Some(target_id);
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(target) = clear.host_object_mut(target_id) {
        target.set_selection_radius(80.0);
    }
    clear.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    clear
        .update_ai(&[burton_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        clear.hero_abilities().ability_channel(burton_id).is_some(),
        "clear LOS in start range must begin Burton plant leftover channel"
    );
}

#[test]
fn burton_and_tnt_plant_reject_bridges() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut bridge = ThingTemplate::new("TestBridge");
    bridge
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Bridge)
        .add_kind_of(KindOf::Selectable)
        .set_health(2000.0);
    game_logic.templates.insert("TestBridge".into(), bridge);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut hunter = ThingTemplate::new("ChinaInfantryTankHunter");
    hunter
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hunter
        .special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 225,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: true,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    game_logic
        .templates
        .insert("ChinaInfantryTankHunter".into(), hunter);

    let burton_id = game_logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("burton");
    let hunter_id = game_logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(4.0, 0.0, 0.0),
        )
        .expect("hunter");
    let bridge_id = game_logic
        .create_object("TestBridge", Team::GLA, Vec3::ZERO)
        .expect("bridge");
    // C++ SpecialPowerModule ctor arms parsed modules with their authored
    // ReloadTime at creation; clear it so the click gate sees a ready power.
    game_logic
        .host_object_mut(hunter_id)
        .expect("hunter")
        .set_special_power_ready_seconds(&SpecialPowerType::TankHunterTnt, 0.0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic.pending_special_ability(burton_id).is_none(),
        "Burton command must not queue a plant on a bridge"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::TankHunterTnt,
            target: PowerTarget::Object(bridge_id),
        },
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hunter_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic.pending_special_ability(hunter_id).is_some(),
        "Tank Hunter TNT must queue a leftover-legal plant on a bridge"
    );

    game_logic.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(burton) = game_logic.host_object_mut(burton_id) {
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(bridge_id);
    }
    game_logic
        .update_ai(&[burton_id, bridge_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.pending_special_ability(burton_id).is_none(),
        "plant tick must abort a Burton charge already queued on a bridge"
    );

    game_logic.queue_pending_special_ability(
        hunter_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(hunter) = game_logic.host_object_mut(hunter_id) {
        hunter.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hunter.target = Some(bridge_id);
    }
    game_logic
        .update_ai(&[hunter_id, bridge_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.pending_special_ability(hunter_id).is_some()
            || game_logic.tank_hunter_tnt_plants() > 0,
        "Tank Hunter plant tick must not abort a leftover-legal bridge"
    );
}

#[test]
fn tank_hunter_tnt_cooldown_uses_preparation_and_accepts_script_reset() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    let mut game_logic = GameLogic::new();
    crate::fixture_content::admit_retail_remote_c4(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut hunter = game_logic.templates["ChinaInfantryTankHunter"].clone();
    hunter
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hunter
        .special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 225,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: true,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    hunter.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
        special_object: Some("TNTStickyBomb".into()),
        max_special_objects: 2,
        ..Default::default()
    });
    game_logic
        .templates
        .insert("ChinaInfantryTankHunter".into(), hunter);
    let hunter_id = game_logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("hunter");
    crate::fixture_content::attach_fixture_module(
        game_logic.host_object_mut(hunter_id).unwrap().template_mut(),
        "SpecialAbility",
        &[("SpecialPowerTemplate", "SpecialAbilityTankHunterTNTAttack")],
    );
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bldg");
    // C++ SpecialPowerModule ctor arms parsed modules with their authored
    // ReloadTime at creation, so the map legitimately holds the spawn-armed
    // countdown. Clear it to isolate the click contract: the click must not
    // consume or restart the charge (consume_at_prep fires at preparation).
    game_logic
        .host_object_mut(hunter_id)
        .expect("hunter")
        .set_special_power_ready_seconds(&SpecialPowerType::TankHunterTnt, 0.0);
    let issue_tnt = |world: &mut GameLogic, target| {
        world.queue_command(GameCommand {
            command_type: CommandType::DoSpecialPower {
                power_type: SpecialPowerType::TankHunterTnt,
                target: PowerTarget::Object(target),
            },
            player_id: 1,
            command_id: 1,
            timestamp: std::time::SystemTime::now(),
            selected_units: vec![hunter_id],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        world.process_commands();
    };
    issue_tnt(&mut game_logic, target_id);
    assert!(game_logic.pending_special_ability(hunter_id).is_some());
    assert_eq!(
        game_logic.host_object(hunter_id).unwrap()
            .special_power_countdown_seconds(&SpecialPowerType::TankHunterTnt),
        0.0,
        "TNT must not start reload at click"
    );

    let (hunter, partition) = game_logic.host_object_and_partition_mut(hunter_id).unwrap();
    hunter.set_position_with_partition_owner(
        Vec3::new(-2.0, 0.0, 0.0),
        0,
        &mut Default::default(),
        partition,
    );
    crate::fixture_content::locomote(
        hunter,
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );
    for _ in 0..200 {
        game_logic.frame += 1;
        game_logic.update_ai(&[hunter_id, target_id], LOGIC_FRAME_TIMESTEP).unwrap();
        game_logic.update_movement_for_test(&[hunter_id, target_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.tank_hunter_tnt_plants() == 1
            && game_logic.pending_special_ability(hunter_id).is_none()
        {
            break;
        }
    }
    assert_eq!(game_logic.tank_hunter_tnt_plants(), 1);
    assert!(game_logic.pending_special_ability(hunter_id).is_none());
    assert!(!game_logic.is_special_power_ready_for(hunter_id, &SpecialPowerType::TankHunterTnt));

    let second_target = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(90.0, 0.0, 0.0))
        .expect("second target");
    issue_tnt(&mut game_logic, second_target);
    assert!(game_logic.pending_special_ability(hunter_id).is_none());
    assert!(game_logic.apply_script_special_power_countdown(
        hunter_id,
        "SpecialAbilityTankHunterTNTAttack",
        generals_sim::scripting::special_power_actions::CountdownChange::Set(0),
    ));
    assert!(game_logic.is_special_power_ready_for(hunter_id, &SpecialPowerType::TankHunterTnt));
    issue_tnt(&mut game_logic, second_target);
    assert!(matches!(
        game_logic.pending_special_ability(hunter_id),
        Some(crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id })
            if target_id == second_target
    ), "the named countdown is the sole authority for a fresh TNT order");
}

#[test]
fn laser_abort_resets_primary_weapon_lock() {
    use crate::game_logic::WeaponLockType;
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut md = ThingTemplate::new("AmericaInfantryMissileDefender");
    md.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("AmericaInfantryMissileDefender".into(), md);
    let md_id = game_logic
        .create_object(
            "AmericaInfantryMissileDefender",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("md");
    let tgt_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("tgt");
    {
        let md = game_logic.host_object_mut(md_id).expect("md");
        md.weapon = Some(crate::game_logic::Weapon {
            damage: 10.0,
            range: 200.0,
            ..crate::game_logic::Weapon::default()
        });
        md.secondary_weapon = md.weapon.clone();
        let _ = md.set_weapon_lock(1, WeaponLockType::LockedTemporarily);
    }
    assert!(game_logic.activate_missile_defender_laser_guided(md_id, tgt_id));
    if let Some(tgt) = game_logic.host_object_mut(tgt_id) {
        tgt.set_status_stealthed(true);
        tgt.set_status_detected(false);
    }
    game_logic
        .update_ai(&[md_id, tgt_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let md = game_logic.host_object(md_id).expect("md");
    assert_eq!(md.weapon_lock_slot, 0, "laser abort must lock PRIMARY");
    assert_eq!(md.weapon_lock_type, WeaponLockType::LockedTemporarily);
}

#[test]
fn disable_vehicle_hack_command_disables_after_reach() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_black_lotus_template(&mut game_logic);

    // China Lotus vs GLA vehicle.
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(190.0, 0.0, 0.0),
        )
        .expect("lotus should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Confirm command was accepted (pending special ability + SpecialAbility state).
    {
        let lotus = game_logic
            .host_object(lotus_id)
            .expect("lotus should exist");
        assert_eq!(
            lotus.ai_state(),
            AIState::SpecialAbility,
            "disable hack must enter SpecialAbility on issue"
        );
        assert_eq!(lotus.target, Some(target_id));
    }
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("target")
            .is_hacked_disabled(),
        "disable hack must not apply immediately on command issue"
    );
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 0);

    // Beyond StartAbilityRange 150 — stays pending.
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("target")
            .is_hacked_disabled(),
        "disable hack stays pending out of range"
    );

    // Within StartAbilityRange 150 (not melee pad).
    {
        let ai_entry_frame = game_logic.frame;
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
        lotus.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace then Unpack 2000ms + Prep 2000ms. Facing consumes a
    // variable number of ticks at the unit's turn rate — drive the channel
    // to its trigger with bounded per-frame ticks.
    for _ in 0..1200 {
        if game_logic
            .host_object(target_id)
            .is_some_and(|t| t.is_hacked_disabled())
        {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    let target_after = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after.health.current, initial_health,
        "disable hack residual must not damage HP"
    );
    assert_eq!(
        target_after.team,
        Team::GLA,
        "disable hack must not change ownership"
    );
    assert!(
        target_after.is_hacked_disabled(),
        "vehicle must be DISABLED_HACKED"
    );
    assert!(!target_after.can_move(), "hacked vehicle cannot move");
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 1);

    // GameLogic.cpp:3783-3792 checks disabled status at end of frame;
    // Object.cpp:2317-2328 clears it at the deadline, after the AI phase.
    let until = target_after.status.disabled_hacked_until_frame;
    assert!(until > game_logic.frame);
    game_logic.frame = until - 1;
    game_logic.expire_owned_disabled_statuses();
    assert!(
        game_logic
            .host_object(target_id)
            .unwrap()
            .is_hacked_disabled()
    );
    game_logic.frame = until;
    game_logic
        .update_ai(&[target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(target_id)
            .unwrap()
            .is_hacked_disabled(),
        "AI observes the disable until the original end-of-frame expiry phase"
    );
    game_logic.expire_owned_disabled_statuses();
    let recovered = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert!(
        !recovered.is_hacked_disabled(),
        "DISABLED_HACKED must clear after EffectDuration"
    );
    assert!(recovered.can_move(), "recovered vehicle can move again");
}

#[test]
fn black_lotus_capture_building_without_upgrade() {
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    // Retail BlackLotus authors the CaptureBuilding SpecialPower module on
    // the template; the shared bare fixture omits it and the capture command
    // fails closed without it (no any-unit fallback, SpecialPower.cpp:308).
    if let Some(template) = game_logic.templates.get_mut("ChinaInfantryBlackLotus") {
        template.capture_power = crate::game_logic::CapturePowerKind::BlackLotus;
        // Retail SpecialAbilityUpdate ModuleTag_09
        // (ChinaInfantry.ini:164817-164829): StartAbilityRange 150, UnpackTime
        // 6730, PreparationTime 6000, PackTime 2800. The capture machine
        // refuses to invent a zero-duration ability from a partial parse —
        // without these the Capturing state aborts on the first in-range tick.
        template.capture_start_ability_range = Some(150.0);
        template.capture_unpack_time_ms = Some(6_730);
        template.capture_preparation_time_ms = Some(6_000);
        template.capture_pack_time_ms = Some(2_800);
    }
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    // No Capture upgrade on China team — Lotus still captures via hero residual.
    assert!(!game_logic.team_has_completed_capture_upgrade(Team::China));

    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("lotus");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");

    // The capture gate shroud-checks the LOCAL player's visibility of the
    // target; this fixture has no map FOW, so drop the local flag. The
    // tested contract is the upgrade-less capture command flow.
    assert!(game_logic.select_local_player(None));
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let lotus = game_logic.host_object(lotus_id).expect("lotus");
        assert_eq!(
            lotus.ai_state(),
            AIState::Capturing,
            "Black Lotus CaptureBuilding must enter Capturing without upgrade"
        );
        assert_eq!(lotus.target, Some(building_id));
    }
    assert_eq!(game_logic.hero_abilities().building_captures, 0);

    // Beyond StartAbilityRange 150 — still walking.
    game_logic
        .update_ai(&[lotus_id, building_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::GLA,
        "capture must not complete out of StartAbilityRange"
    );

    // Within residual range 150.
    {
        let ai_entry_frame = game_logic.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        // The out-of-range tick above installed an approach leg; the fixture
        // teleport must settle it (C++ SpecialAbilityUpdate.cpp:209-220
        // aborts unpack/prep while the capturer is still moving).
        lotus.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        lotus.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.target = Some(building_id);
    }
    // Retail ModuleTag_09 runs unpack 6730ms → preparation 6000ms → trigger →
    // pack 2800ms as one channel; drive to completion with bounded per-frame
    // ticks until the ownership transfer honesty lands AND the capturer has
    // left the Capturing state (startPacking keeps AIState::Capturing through
    // the pack timer, update.rs SpecialAbilityUpdate.cpp:1812-1836 parity).
    for _ in 0..2400 {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic
            .update_ai(&[lotus_id, building_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        let captor_done = game_logic
            .host_object(lotus_id)
            .map(|lotus| lotus.ai_state() != AIState::Capturing)
            .unwrap_or(true);
        if game_logic.hero_abilities().building_captures > 0 && captor_done {
            break;
        }
    }

    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::China,
        "Black Lotus residual capture must transfer ownership"
    );
    assert_eq!(game_logic.hero_abilities().building_captures, 1);
    {
        let lotus = game_logic.host_object(lotus_id).expect("lotus");
        assert_ne!(
            lotus.ai_state(),
            AIState::Capturing,
            "captor leaves Capturing after complete"
        );
    }
}

#[test]
fn disable_vehicle_hack_rejects_non_lotus() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let actor_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("actor");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![actor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let actor = game_logic.host_object(actor_id).expect("actor");
    assert_ne!(
        actor.ai_state(),
        AIState::SpecialAbility,
        "non-lotus must not DisableVehicleHack"
    );
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 0);
}

#[test]
fn ecm_missile_jam_scatters_in_flight_projectile() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_ecm_jam::{ECM_MISSILE_JAMMER_DELAY_FRAMES, HOST_ECM_JAM_RADIUS};

    // Weapon.cpp:1077-1127 constructs the retail Tomahawk projectile;
    // ActiveBody.cpp:471-487 and 1280-1286 route SUBDUAL_MISSILE accumulation to
    // ProjectileUpdateInterface::projectileNowJammed. MissileAIUpdate.cpp:777-809
    // then scatters the machine goal and clears the object lock. There is no
    // Tomahawk-named ECM spawn or aim array in the C++ oracle.
    let (mut logic, source, target) = world_for_with(
        "TomahawkMissileWeapon",
        "TomahawkMissile",
        "TomahawkMissileLocomotor",
        |weapon_ini, _, objects_ini| {
            weapon_ini.push_str(
                "\nWeapon ECMTankMissileJammer\n  PrimaryDamage = 100\n  PrimaryDamageRadius = 150\n  AttackRange = 15\n  MinimumAttackRange = 10\n  DamageType = SUBDUAL_MISSILE\n  DeathType = NORMAL\n  WeaponSpeed = 600\n  DelayBetweenShots = 650\n  RadiusDamageAffects = ENEMIES NEUTRALS\n  FireFX = FX_ECMTankMissileJammerPulse\nEnd\n",
            );
            objects_ini.push_str(
                "Object ChinaTankECM\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 300\nInitialHealth = 300\nEnd\nBehavior = AIUpdateInterface AI\nEnd\nBehavior = FireWeaponUpdate Jammer\n Weapon = ECMTankMissileJammer\n ExclusiveWeaponDelay = 1000\nEnd\nEnd\n",
            );
        },
    );
    logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.0),
        crate::game_logic::AttackFireResult::Continue,
        "retail PreAttackDelay = 250ms"
    );
    logic.frame += 8;
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();
    let (missile, target_before, victim_before, launch_pos) = {
        let shot = logic
            .combat_system
            .projectiles_snapshot()
            .into_iter()
            .find(|shot| shot.projectile_object_name == "TomahawkMissile")
            .expect("authored tomahawk projectile");
        (shot.id, shot.target_position, shot.target_id, shot.position)
    };
    assert_eq!(victim_before, Some(target));

    let ecm = logic
        .create_object(
            "ChinaTankECM",
            Team::China,
            Vec3::new(launch_pos.x, 0.0, launch_pos.z),
        )
        .expect("ecm");
    assert!(
        glam::Vec2::new(launch_pos.x, launch_pos.z).length() <= HOST_ECM_JAM_RADIUS + 0.01,
        "fixture places the jammer on the missile"
    );
    let hp_before = logic.objects[&missile].health.current;
    logic.logic_random.script_raw([0x8000_0000; 8]);

    // Retail TomahawkMissile: MaxHealth 200, SubdualDamageCap 400. One 100-
    // point pulse is only accumulation; the second 650ms pulse crosses the
    // ActiveBody isSubdued threshold and owns the scatter edge.
    let rng_before = logic.logic_random.seed_words();
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(logic.objects[&missile].subdual_damage, 100.0);
    assert_eq!(logic.ecm_missiles_jammed, 0);
    assert_eq!(logic.logic_random.seed_words(), rng_before);
    assert_eq!(
        logic.combat_system.projectiles_snapshot().iter().find(|shot| shot.id == missile).unwrap().target_id,
        Some(target),
        "sub-threshold accumulation must not clear the object lock"
    );

    logic.frame += ECM_MISSILE_JAMMER_DELAY_FRAMES - 1;
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(logic.objects[&missile].subdual_damage, 100.0);
    logic.frame += 1;
    let mut expected_random = logic.logic_random.clone();
    let _ = expected_random.next_int(-75, 75);
    let _ = expected_random.next_int(-75, 75);
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(
        logic.logic_random.seed_words(),
        expected_random.seed_words(),
        "the subdued edge consumes exactly the two retail scatter draws"
    );

    assert_eq!(logic.objects[&missile].subdual_damage, 200.0);
    assert!(logic.ecm_missiles_jammed > 0);
    let object = logic.objects.get(&missile).expect("missile still exists");
    assert!(object.is_alive(), "jam must not explode the missile");
    assert_ne!(
        object.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::jammed_model_bit()),
        0,
        "MissileAIUpdate.cpp:784 sets MODELCONDITION_JAMMED"
    );
    assert!(
        (object.health.current - hp_before).abs() < 1e-3,
        "SUBDUAL_MISSILE must not deal HP, before={hp_before} after={}",
        object.health.current
    );
    let shot = logic
        .combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("jammed missile remains in combat flight");
    assert_eq!(shot.target_id, None, "jam clears the object lock");
    let offset = shot.target_position - target_before;
    assert!(
        glam::Vec2::new(offset.x, offset.z).length() > 0.1,
        "jam scatters the missile machine goal"
    );

    // MissileAIUpdate.cpp:777-780 is a permanent m_isJammed latch. A second
    // subdued edge must leave the already scattered machine goal untouched
    // rather than consuming two more draws and teleporting the missile again.
    let first_scattered_goal = shot.target_position;
    logic.jam_combat_projectile_after_subdual_edge(missile);
    let after_second_edge = logic
        .combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("latched jam must not remove the missile");
    assert_eq!(after_second_edge.target_position, first_scattered_goal);
    let _ = ecm;
}

#[test]
fn authored_jam_scatter_radius_changes_observable_machine_goal() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;

    // Same accepted Tomahawk flight as the retail jam witness, with the one
    // authored MissileAIUpdate field under test overridden to the retail
    // RocketBuggyMissile value (WeaponObjects.ini: DistanceScatterWhenJammed
    // = 100). Comparing the scattered machine goal against two independent
    // [-100,100] draws proves the flight profile, not the default 75, drives
    // the observable impact goal.
    let (mut logic, source, target) = world_for_with(
        "TomahawkMissileWeapon",
        "TomahawkMissile",
        "TomahawkMissileLocomotor",
        |_, projectile_ini, _| {
            *projectile_ini = projectile_ini
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("DistanceToTargetForLock") {
                        format!("{line}\n    DistanceScatterWhenJammed = 100")
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
        },
    );
    assert_eq!(
        logic
            .projectile_definitions
            .missile_distance_scatter_when_jammed("TomahawkMissile"),
        100.0
    );
    logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.0),
        crate::game_logic::AttackFireResult::Continue
    );
    logic.frame += 8;
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();
    let missile = logic
        .combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.projectile_object_name == "TomahawkMissile")
        .expect("authored tomahawk projectile")
        .id;
    let victim_pos = logic.objects[&target].get_position();
    logic.logic_random.script_raw([0x8000_0000; 8]);
    let mut expected_random = logic.logic_random.clone();
    let expected_x = expected_random.next_int(-100, 100) as f32;
    let expected_z = expected_random.next_int(-100, 100) as f32;

    logic.jam_combat_projectile_after_subdual_edge(missile);

    let shot = logic
        .combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("jammed missile remains in flight");
    assert_eq!(shot.target_id, None);
    assert_eq!(shot.target_position.x - victim_pos.x, expected_x);
    assert_eq!(shot.target_position.z - victim_pos.z, expected_z);
}

#[test]
fn special_power_completion_die_notifies_script() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("ScudStormMissile");
    t.set_health(100.0);
    logic.templates.insert("ScudStormMissile".into(), t);
    let id = logic
        .create_object("ScudStormMissile", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.set_special_power_completion("SuperweaponScudStorm", 42);
    }
    // The authored callback is onDie; direct destroyObject does not invoke it.
    let _ = logic.apply_owned_kill(
        id,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    assert!(
        logic.special_power_completion_log.notifications >= 1,
        "SpecialPowerCompletionDie must notify on body death"
    );
    assert!(
        logic
            .script_interpreter()
            .unwrap()
            .events()
            .has_player_event(
                PlayerEventKind::PowerCompleted,
                1,
                "SuperweaponScudStorm",
                Some(42),
                false,
            ),
        "the actual receiving interpreter sees onDie before another script frame"
    );
}

#[test]
fn ocl_weapon_spawn_sets_special_power_completion_creator() {
    // C++ ObjectCreationList.cpp:386-393 + Weapon.cpp:1103-1113 setCreator.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("ScudStormMissile");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Projectile);
    logic.templates.insert("ScudStormMissile".into(), t);
    let id = logic
        .create_object("ScudStormMissile", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.bind_special_power_completion_creator(77);
    }
    let data = logic
        .objects
        .get(&id)
        .and_then(|o| o.death_effects.special_power_completion.clone())
        .expect("completion die residual");
    assert!(data.creator_set);
    assert_eq!(data.creator_id, 77);
    assert_eq!(data.special_power_name, "SuperweaponScudStorm");
}

#[test]
fn power_plant_rods_extend_upgrading_then_upgraded() {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaPowerPlant");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    t.add_kind_of(KindOf::PowerPlant);
    logic.templates.insert("AmericaPowerPlant".into(), t);
    let id = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert!(logic.begin_power_plant_rods_extend(id));
    let upgrading = model_condition_bit_name_index("POWER_PLANT_UPGRADING").unwrap();
    let upgraded = model_condition_bit_name_index("POWER_PLANT_UPGRADED").unwrap();
    let o = logic.objects.get(&id).unwrap();
    assert_ne!(o.model_condition_bits & (1u128 << upgrading), 0);
    assert_eq!(o.model_condition_bits & (1u128 << upgraded), 0);
    // Advance frames past extend time.
    logic.frame = logic
        .objects
        .power_plant_rods(id)
        .expect("extending rods continuation")
        .done_frame;
    logic.update_power_plant_rods();
    let o = logic.objects.get(&id).unwrap();
    assert_eq!(o.model_condition_bits & (1u128 << upgrading), 0);
    assert_ne!(o.model_condition_bits & (1u128 << upgraded), 0);
    assert!(logic.special_power_completion_log.rods_extend_completes >= 1);
}

#[test]
fn supply_warehouse_create_seeds_starting_boxes() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("SupplyWarehouse");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Harvestable);
    logic.templates.insert("SupplyWarehouse".into(), t);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, glam::Vec3::ZERO)
        .unwrap();
    let supplies = logic.objects.get(&id).unwrap().stored_resources.supplies;
    assert_eq!(supplies, 400 * 75, "StartingBoxes 400 × $75");
    assert!(logic.supply_create_warehouse_registers >= 1);
}

#[test]
fn china_mines_upgrade_places_structure_minefield() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_ChinaMines", "PLAYER", 0, 1);
    let mut t = ThingTemplate::new("ChinaBarracks");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    // Retail ChinaBarracks footprint (FactionUnit.ini): BOX 36 x 44.
    t.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 30.0,
        major_radius: 36.0,
        minor_radius: 44.0,
        authored: true,
    };
    logic.templates.insert("ChinaBarracks".into(), t);
    let id = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    let before = logic.objects.registered_len();
    logic.apply_upgrade_to_object(id, "Upgrade_ChinaMines");
    let after = logic.objects.registered_len();
    // C++ SmartBorder do/while (GenerateMinefieldBehavior.cpp:366-419):
    // bounding circle of the 36x44 box = sqrt(36^2+44^2) ~= 56.85, ring at
    // +30 -> ceil(2*pi*86.85/60) = 10 mines, then the diameter expand stops.
    assert!(
        after >= before + 10,
        "SmartBorder ring should place 10 mines, before={before} after={after}"
    );
    assert!(logic.structure_minefield_placements >= 10);
    let mines = logic
        .objects
        .registered_values()
        .filter(|o| o.template_name == "ChinaStandardMine")
        .count();
    assert!(mines >= 10, "mines={mines}");
}

#[test]
fn sub_objects_upgrade_bomb_truck_bio_load() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckBioBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLAVehicleBombTruck")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureBioBomb\n TriggeredBy = Upgrade_GLABombTruckBioBomb\n ShowSubObjects = Bombload02\n HideSubObjects = Bombload01\nEnd",
            )
            .module(
                "Behavior = SubObjectsUpgrade FixtureHEBomb\n TriggeredBy = Upgrade_GLABombTruckHighExplosiveBomb\n ShowSubObjects = Bombload04\n HideSubObjects = Bombload01\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLAVehicleBombTruck", 2, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckBioBomb");
    let o = logic.objects.get(&id).unwrap();
    assert!(
        o.sub_object_visibility.is_shown("Bombload02"),
        "bio bomb must show Bombload02"
    );
    assert_eq!(logic.sub_objects_upgrades.applications, 1);
}

#[test]
fn sub_objects_upgrade_helix_bomb_wing() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_HelixNapalmBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("ChinaVehicleHelix")
            .kind_of("AIRCRAFT")
            .health(500.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureNapalmBomb\n TriggeredBy = Upgrade_HelixNapalmBomb\n ShowSubObjects = BombWing\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::China);
    let id = logic
        .create_object_for_player("ChinaVehicleHelix", 1, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_HelixNapalmBomb");
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .sub_object_visibility
            .is_shown("BombWing")
    );
}

#[test]
fn sub_objects_upgrade_bomb_truck_both_loads() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckBioBomb", "OBJECT", 0, 1);
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckHighExplosiveBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLAVehicleBombTruck")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureBioBomb\n TriggeredBy = Upgrade_GLABombTruckBioBomb\n ShowSubObjects = Bombload02\n HideSubObjects = Bombload01\nEnd",
            )
            .module(
                "Behavior = SubObjectsUpgrade FixtureHEBomb\n TriggeredBy = Upgrade_GLABombTruckHighExplosiveBomb\n ShowSubObjects = Bombload04\n HideSubObjects = Bombload01\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLAVehicleBombTruck", 2, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckBioBomb");
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckHighExplosiveBomb");
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .sub_object_visibility
            .is_shown("Bombload04")
    );
}

#[test]
fn replace_object_upgrade_fake_gla_becomes_real() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_BecomeRealGLABarracks", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[
            FixtureObject::new("FakeGLABarracks")
                .kind_of("STRUCTURE")
                .health(500.0)
                .module(
                    "Behavior = ReplaceObjectUpgrade FixtureBecomeReal\n TriggeredBy = Upgrade_BecomeRealGLABarracks\n ReplaceObject = GLABarracks\nEnd",
                ),
            FixtureObject::new("GLABarracks")
                .kind_of("STRUCTURE")
                .health(1000.0),
        ],
    );

    let id = logic
        .create_object(
            "FakeGLABarracks",
            Team::GLA,
            glam::Vec3::new(10.0, 0.0, 20.0),
        )
        .unwrap();
    logic.set_fixture_object_orientation(id, 0.75);
    let original_transform = logic.objects[&id].get_transform_matrix();
    let original_team = logic.objects[&id].team_instance_id;
    logic
        .apply_upgrade_to_object_with_effects_checked(
            id,
            "Upgrade_BecomeRealGLABarracks",
            &mut Default::default(),
        )
        .unwrap();
    assert!(
        logic.objects[&id].status.destroyed,
        "old fake is queued, not physically erased"
    );
    assert!(logic.has_pending_destroy_work());
    let real = logic
        .objects
        .registered_values()
        .find(|object| object.template_name == "GLABarracks")
        .unwrap();
    assert_eq!(real.get_transform_matrix(), original_transform);
    assert_eq!(real.team_instance_id, original_team);
    logic.process_destroy_list();
    assert!(
        logic.objects.get(&id).is_none(),
        "physical flush removes the old fake"
    );
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.template_name == "GLABarracks" && o.is_alive()),
        "real barracks must spawn"
    );
    assert!(logic.replace_grant_command_upgrades.replace_count >= 1);
}

#[test]
fn grant_science_upgrade_moab() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaMOAB", "PLAYER", 0, 1);
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaCommandCenter")
            .kind_of("STRUCTURE")
            .health(1000.0)
            .module(
                "Behavior = GrantScienceUpgrade FixtureMOAB\n TriggeredBy = Upgrade_AmericaMOAB\n GrantScience = SCIENCE_MOAB\nEnd",
            )],
    );
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaMOAB");
    let p = logic
        .players
        .values()
        .find(|p| p.team == Team::USA)
        .unwrap();
    assert!(
        p.has_unlocked_science("SCIENCE_MOAB"),
        "MOAB science must be granted"
    );
}

#[test]
fn command_set_upgrade_emp_mines_on_cc() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_ChinaEMPMines", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("ChinaCommandCenter")
            .kind_of("STRUCTURE")
            .health(1000.0)
            .module(
                "Behavior = CommandSetUpgrade FixtureEMPMines\n TriggeredBy = Upgrade_ChinaEMPMines\n CommandSet = ChinaCommandCenterCommandSetUpgrade\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::China);
    let id = logic
        .create_object_for_player("ChinaCommandCenter", 1, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_ChinaEMPMines");
    let cs = logic
        .objects
        .get(&id)
        .and_then(|o| o.command_set_override.clone());
    assert_eq!(cs.as_deref(), Some("ChinaCommandCenterCommandSetUpgrade"));
}

#[test]
fn weapon_set_upgrade_sets_player_upgrade_flag() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaRangerFlashBangGrenade", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaInfantryRanger")
            .kind_of("INFANTRY")
            .health(100.0)
            .module(
                "Behavior = WeaponSetUpgrade FixtureFlashBang\n TriggeredBy = Upgrade_AmericaRangerFlashBangGrenade\nEnd",
            )],
    );
    // C++ updateUpgradeModules runs against the Object's controlling Player.
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    assert!(!logic.objects.get(&id).unwrap().test_weapon_condition(3));
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaRangerFlashBangGrenade");
    assert!(logic.objects.get(&id).unwrap().test_weapon_condition(3));
    assert!(logic.upgrade_module_log.weapon_set_applications > 0);
}

#[test]
fn armor_upgrade_sets_armor_set_and_chemsuit_decal() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaChemicalSuits", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaInfantryRanger")
            .kind_of("INFANTRY")
            .health(100.0)
            .module(
                "Behavior = ArmorUpgrade FixtureChemSuits\n TriggeredBy = Upgrade_AmericaChemicalSuits\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaChemicalSuits");
    let o = logic.objects.get(&id).unwrap();
    assert!(o.armor_set_player_upgrade);
    assert_eq!(
        o.get_terrain_decal_type(),
        crate::game_logic::host_battlemaster::TERRAIN_DECAL_CHEMSUIT,
    );
}

#[test]
fn locomotor_set_upgrade_worker_shoes_speed() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLAWorkerShoes", "PLAYER", 0, 1);
    let mut t = ThingTemplate::new("GLAInfantryWorker");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    logic.templates.insert("GLAInfantryWorker".into(), t);
    let id = logic
        .create_object("GLAInfantryWorker", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLAWorkerShoes");
    let o = logic.objects.get(&id).unwrap();
    assert!(o.locomotor_upgrade);
    assert!(
        o.movement.max_speed >= 30.0,
        "WorkerShoes speed residual, got {}",
        o.movement.max_speed
    );
}

#[test]
fn cost_modifier_upgrade_name_alone_does_not_change_vehicle_cost() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let pid = 1u32;
    let mut b = ThingTemplate::new("CostPad");
    b.set_health(500.0);
    b.add_kind_of(KindOf::Structure);
    logic.templates.insert("CostPad".into(), b);
    let mut tank_t = ThingTemplate::new("TestTank");
    tank_t.set_health(200.0);
    tank_t.add_kind_of(KindOf::Vehicle);
    tank_t.build_cost.supplies = 1000;
    logic.templates.insert("TestTank".into(), tank_t);

    let pad = logic
        .create_object("CostPad", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(
        logic.modified_build_cost_supplies(pid, "TestTank", 1000),
        1000
    );
    logic.apply_upgrade_to_object(pad, "Upgrade_CostReduction");
    assert_eq!(
        logic.modified_build_cost_supplies(pid, "TestTank", 1000),
        1000
    );
}

#[test]
fn weapon_bonus_upgrade_sets_player_upgrade_condition() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLAAPRockets", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLATankScorpion")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = WeaponBonusUpgrade FixtureAPRockets\n TriggeredBy = Upgrade_GLAAPRockets\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLATankScorpion", 2, glam::Vec3::ZERO)
        .unwrap();
    assert!(!logic.objects.get(&id).unwrap().weapon_bonus_player_upgrade);
    logic.apply_upgrade_to_object(id, "Upgrade_GLAAPRockets");
    assert!(logic.objects.get(&id).unwrap().weapon_bonus_player_upgrade);
}

#[test]
fn inactive_special_ability_update_preserves_other_module_packing_flag() {
    use crate::game_logic::host_enum_table_residual::packing_model_bit;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("OrdinaryPackingUnit");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("OrdinaryPackingUnit".into(), template);
    let id = logic
        .create_object("OrdinaryPackingUnit", Team::USA, Vec3::ZERO)
        .expect("ordinary unit");
    let packing = 1u128 << packing_model_bit();
    logic.objects.get_mut(&id).unwrap().model_condition_bits |= packing;
    assert!(logic.hero_abilities().ability_channel(id).is_none());
    assert!(!logic.pending_special_abilities.contains_key(&id));

    let _ = logic.update_support_states(&[id], 1.0 / 30.0);

    assert_ne!(
        logic.objects[&id].model_condition_bits & packing,
        0,
        "inactive SpecialAbilityUpdate must not clear another module's PACKING bit"
    );
}

#[test]
fn active_special_ability_channel_still_cancels_on_replacement_order() {
    use crate::game_logic::host_enum_table_residual::unpacking_model_bit;
    use crate::game_logic::host_hero_abilities::{
        SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("ActiveSpecialAbilityUnit");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("ActiveSpecialAbilityUnit".into(), template);
    let id = logic
        .create_object("ActiveSpecialAbilityUnit", Team::China, Vec3::ZERO)
        .expect("active unit");
    let unpacking = 1u128 << unpacking_model_bit();
    {
        let ai_entry_frame = logic.frame;
        let object = logic.objects.get_mut(&id).unwrap();
        object.model_condition_bits |= unpacking;
        object.set_ai_state(
            AIState::Moving,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_status_using_ability(true);
    }
    logic.hero_abilities_mut().set_ability_channel(
        id,
        SpecialAbilityChannel::new(
            SpecialAbilityKind::StealCash,
            id,
            SpecialAbilityPhase::Unpacking,
            1000,
        ),
    );

    let _ = logic.update_support_states(&[id], 1.0 / 30.0);

    assert!(logic.hero_abilities().ability_channel(id).is_none());
    assert_eq!(logic.objects[&id].model_condition_bits & unpacking, 0);
    assert!(!logic.objects[&id].status.using_ability);
}

#[test]
fn emp_mines_wait_for_a_generated_field_and_replace_its_recorded_mines_after_load() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::host_upgrade_rules::register_test_upgrade;
    use crate::game_logic::{Player, PlayerSideRole};
    use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};

    const MINES: &str = "Upgrade_ChinaMines";
    const EMP: &str = "Upgrade_ChinaEMPMines";
    let objects = [
        FixtureObject::new("ChinaBarracks")
            .kind_of("STRUCTURE SELECTABLE")
            .health(1000.0)
            .field("Geometry = Box")
            .field("GeometryMajorRadius = 36.0")
            .field("GeometryMinorRadius = 44.0")
            .module(
                "Behavior = GenerateMinefieldBehavior ModuleTag_TestMines\n\
                 MineName = ChinaStandardMine\nUpgradedMineName = ChinaEMPMine\n\
                 Upgradable = Yes\nTriggeredBy = Upgrade_ChinaMines\nAlwaysCircular = Yes\nEnd",
            ),
        FixtureObject::new("ChinaStandardMine")
            .kind_of("MINE IMMOBILE")
            .health(100.0)
            .field("Geometry = Cylinder")
            .field("GeometryMajorRadius = 10.0")
            .module("Behavior = MinefieldBehavior Mine\nNumVirtualMines = 2\nEnd"),
        FixtureObject::new("ChinaEMPMine")
            .kind_of("MINE IMMOBILE")
            .health(100.0)
            .field("Geometry = Cylinder")
            .field("GeometryMajorRadius = 10.0")
            .module("Behavior = MinefieldBehavior Mine\nNumVirtualMines = 2\nEnd"),
    ];
    let admit = |world: &mut GameLogic| {
        admit_fixture_content(world, &objects, &[] as &[FixtureWeapon]);
        register_test_upgrade(world, MINES, "OBJECT", 0, 0);
        register_test_upgrade(world, EMP, "OBJECT", 0, 0);
        let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        world.add_player(neutral);
        world.add_player(Player::new(1, Team::China, "owner", true));
    };
    let mut world = GameLogic::new();
    admit(&mut world);
    let barracks = world
        .create_object_for_player("ChinaBarracks", 1, glam::Vec3::new(100.0, 0.0, 100.0))
        .expect("receiving barracks with authored minefield behavior");

    world.apply_upgrade_to_object(barracks, EMP);
    world.update();
    assert!(world.host_object(barracks).unwrap().has_object_upgrade_complete(EMP));
    assert!(world.objects.generated_minefield(barracks).is_none());
    assert!(
        world.objects.registered_values().all(|object| object.mine_data.is_none()),
        "EMP Mines can only replace a generated field",
    );

    world.apply_upgrade_to_object(barracks, MINES);
    let initial = world.objects.generated_minefield(barracks).unwrap().clone();
    assert!(!initial.upgraded && !initial.mines.is_empty());
    assert!(initial.mines.iter().all(|id| {
        world.host_object(*id).is_some_and(|object| object.template_name == "ChinaStandardMine")
    }));
    let unrelated = world.place_land_mine_named(
        "ChinaStandardMine",
        Team::China,
        glam::Vec3::new(200.0, 0.0, 200.0),
        Some(barracks),
    ).unwrap();
    assert!(!initial.mines.contains(&unrelated));

    let snapshot = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    admit(&mut restored);
    SnapshotBuilder::new().restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert_eq!(restored.objects.generated_minefield(barracks), Some(&initial));

    restored.update();
    let replacement = restored.objects.generated_minefield(barracks).unwrap().clone();
    assert!(replacement.upgraded && !replacement.mines.is_empty());
    assert!(initial.mines.iter().all(|id| restored.host_object(*id).is_none_or(|object| !object.is_alive())));
    assert!(replacement.mines.iter().all(|id| {
        restored.host_object(*id).is_some_and(|object| object.template_name == "ChinaEMPMine")
    }));
    assert!(restored.host_object(unrelated).unwrap().is_alive());

    restored.apply_upgrade_to_object(barracks, EMP);
    restored.update();
    assert_eq!(restored.objects.generated_minefield(barracks), Some(&replacement));
    assert!(restored.host_object(unrelated).unwrap().is_alive());
}

/// hq-2qedt.112 (closes .63/.29 on the Main host path): C++
/// GenerateMinefieldBehavior::update (GenerateMinefieldBehavior.cpp:437-466)
/// removes the old mines with TheGameLogic->destroyObject (DESTROYED latch, no
/// onDie / Die modules) in the same frame the EMP upgrade completes, then
/// places new mines. Drive the live tick: queued Upgrade_ChinaEMPMines
/// completes inside GameLogic::update().
#[test]
fn emp_mines_upgrade_destroys_old_mines_via_destroy_object_mid_update() {
    use crate::game_logic::buildings::{BuildingData, BuildingType};
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use crate::game_logic::host_upgrade_rules::register_test_upgrade;
    use crate::game_logic::{KindOf, Player, Resources, ThingTemplate};
    const EMP: &str = "Upgrade_ChinaEMPMines";
    const DIE_MARKER: &str = "OldMineDieMarker";
    let mut logic = GameLogic::new();
    register_test_upgrade(&mut logic, "Upgrade_ChinaMines", "OBJECT", 0, 0);
    register_test_upgrade(&mut logic, EMP, "OBJECT", 0, 0);
    let mut owner = Player::new(0, Team::China, "owner", true);
    owner.resources.supplies = 5000;
    logic.add_player(owner);
    let mut marker = ThingTemplate::new(DIE_MARKER);
    marker.set_health(10.0);
    logic.templates.insert(DIE_MARKER.into(), marker);
    let mut t = ThingTemplate::new("ChinaBarracks");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    t.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: false,
        height: 30.0,
        major_radius: 36.0,
        minor_radius: 44.0,
        authored: true,
    };
    logic.templates.insert("ChinaBarracks".into(), t);
    let producer = logic
        .create_object_for_player(
            "ChinaBarracks",
            0,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    logic.apply_upgrade_to_object(producer, "Upgrade_ChinaMines");
    let old: Vec<ObjectId> = logic
        .objects
        .registered()
        .filter(|(_, o)| o.template_name == "ChinaStandardMine")
        .map(|(id, _)| *id)
        .collect();
    assert!(!old.is_empty(), "standard mines placed first");
    // A Die module on each old mine: onDie (kill) would spawn the marker;
    // destroyObject must not run Die modules.
    for id in &old {
        logic.objects.get_mut(id).unwrap().create_object_die =
            Some(Box::new(HostCreateObjectDieData {
                ocl_name: "OCL_OldMineDieMarker".into(),
                spawn_templates: vec![DIE_MARKER.into()],
                transfer_previous_health: false,
                fired: false,
            }));
    }

    let mut building = BuildingData::new(BuildingType::Barracks);
    assert!(building.add_upgrade_to_queue(EMP.into(), 0.0, Resources::default()));
    logic.host_object_mut(producer).unwrap().building_data = Some(Box::new(building));
    logic.update();

    assert!(
        logic
            .host_object(producer)
            .unwrap()
            .building_data
            .as_ref()
            .unwrap()
            .production_queue
            .is_empty(),
        "EMP upgrade completed inside update()"
    );
    let markers = logic
        .objects
        .registered_values()
        .filter(|o| o.template_name == DIE_MARKER)
        .count();
    assert_eq!(
        markers, 0,
        "old mines must be destroyObject'd, not killed (onDie ran)"
    );
    for id in &old {
        assert!(
            logic.objects.get(id).is_none_or(|o| o.status.destroyed),
            "old mine {id:?} removed in the upgrade frame"
        );
    }
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.template_name == "ChinaEMPMine" && !o.status.destroyed),
        "replacement EMP mines placed"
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
    tpl.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
    logic.templates.insert("VariedHacker".to_string(), tpl);

    let mut zero_tpl = ThingTemplate::new("DeterministicHacker");
    zero_tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    zero_tpl.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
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
        .templates
        .insert("DeterministicHacker".to_string(), zero_tpl);

    let hacker = logic
        .create_object("VariedHacker", Team::China, Vec3::ZERO)
        .unwrap();
    let deterministic = logic
        .create_object("DeterministicHacker", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();

    logic.logic_random.seed_random(0x1357_2468);
    let expected = game_engine::common::random_value::SessionRandom::from_state(
        logic.logic_random.snapshot(),
    );
    let expected_unpack = (219.0 * expected.next_real(0.5, 1.5)) as u32;

    logic.frame = 10;
    assert!(logic.start_hacker_internet_hack(hacker).unwrap());
    assert_eq!(logic.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        logic.hacker_income().peek_pack_until(hacker),
        Some(10 + expected_unpack)
    );
    assert_eq!(
        logic.hacker_income().pack_phase(hacker),
        Some(HackerInternetPhase::Unpacking)
    );

    // Finish unpacking into HACK_INTERNET.
    logic.frame = 10 + expected_unpack;
    logic.update_hacker_income().unwrap();
    assert_eq!(
        logic.hacker_income().pack_phase(hacker),
        Some(HackerInternetPhase::Hacking)
    );

    // Issuing a move while HACK_INTERNET enters PACKING with 1 RNG draw.
    let expected_pack = (154.0 * expected.next_real(0.5, 1.5)) as u32;
    let pack_start_frame = 20 + expected_unpack;
    logic.frame = pack_start_frame;
    let first_goal = Vec3::new(40.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(hacker, first_goal);
    assert_eq!(logic.logic_random.seed_words(), expected.seed_words());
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
    logic.frame = pack_start_frame + 5;
    let second_goal = Vec3::new(80.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(hacker, second_goal);
    assert_eq!(logic.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        logic.hacker_income().peek_pack_until(hacker),
        Some(pack_start_frame + expected_pack)
    );
    assert_eq!(
        logic.hacker_income().peek_pending_command(hacker),
        Some(PendingHackerCommand::MoveTo(second_goal))
    );

    // PackUnpackVariationFactor = 0.0 consumes zero RNG draws for both unpack and pack.
    let rng_before_zero = logic.logic_random.seed_words();
    logic.frame = 500;
    assert!(logic.start_hacker_internet_hack(deterministic).unwrap());
    assert_eq!(logic.logic_random.seed_words(), rng_before_zero);
    assert_eq!(
        logic.hacker_income().peek_pack_until(deterministic),
        Some(500 + 219)
    );
    logic.frame = 500 + 219;
    logic.update_hacker_income().unwrap();
    let _ = logic.unit_command_move_to(deterministic, Vec3::new(30.0, 0.0, 0.0));
    assert_eq!(logic.logic_random.seed_words(), rng_before_zero);
    assert_eq!(
        logic.hacker_income().peek_pack_until(deterministic),
        Some(500 + 219 + 154)
    );
}
