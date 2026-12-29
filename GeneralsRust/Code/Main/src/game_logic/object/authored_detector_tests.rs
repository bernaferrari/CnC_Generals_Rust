//! C++ StealthDetectorUpdate is selected by the authored module list, never by
//! the template name (StealthDetectorUpdate.cpp:53-120; Object.cpp module
//! construction). Real receiving admission + object creation.
use crate::game_logic::{GameLogic, ObjectId, Team};

fn admit(world: &mut GameLogic, name: &str, modules: &str) {
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "receiving-detector.ini".into(),
                format!(
                    "Object {name}\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{modules}End"
                ),
            )])
            .unwrap(),
        )
        .unwrap();
}

fn create(world: &mut GameLogic, name: &str) -> ObjectId {
    world
        .create_object(name, Team::USA, glam::Vec3::ZERO)
        .unwrap()
}

const DETECTOR: &str = "Behavior = StealthDetectorUpdate DetectorTag\n\
    DetectionRate = 900\n\
    DetectionRange = 123\n\
End\n";

#[test]
fn authored_stealth_detector_module_makes_any_template_a_detector() {
    let mut world = GameLogic::new();
    admit(&mut world, "PlainScoutCar", DETECTOR);
    let id = create(&mut world, "PlainScoutCar");
    let object = world.host_object(id).unwrap();
    assert!(object.sensors.detector.enabled);
    assert!((object.sensors.detector.range - 123.0).abs() < 1e-4);
    // 900 ms -> 27 logic frames (parseDurationUnsignedInt).
    assert_eq!(object.sensors.detector.rate_frames, 27);
}

#[test]
fn detector_named_template_without_module_does_not_detect() {
    let mut world = GameLogic::new();
    admit(&mut world, "AmericaInfantryPathfinder", "");
    let id = create(&mut world, "AmericaInfantryPathfinder");
    assert!(!world.host_object(id).unwrap().sensors.detector.enabled);
}

#[test]
fn initially_disabled_detector_does_not_scan() {
    let mut world = GameLogic::new();
    admit(
        &mut world,
        "DormantSensor",
        "Behavior = StealthDetectorUpdate DetectorTag\nDetectionRange = 50\nInitiallyDisabled = Yes\nEnd\n",
    );
    let seed = world.timing.logic_random.seed_words();
    let id = create(&mut world, "DormantSensor");
    assert!(!world.host_object(id).unwrap().sensors.detector.enabled);
    assert_eq!(world.timing.logic_random.seed_words(), seed);
}

#[test]
fn tunnel_contain_capacity_comes_from_the_session_not_a_constant() {
    let mut world = GameLogic::new();
    world.economy.infrastructure.tunnel_network.set_capacity(3);
    admit(
        &mut world,
        "PlainBurrow",
        "Behavior = TunnelContain ContainTag\nTimeForFullHeal = 5000\nEnd\n",
    );
    let id = create(&mut world, "PlainBurrow");
    let object = world.host_object(id).unwrap();
    assert!(object.is_tunnel_network_style_container());
    assert_eq!(object.garrison_capacity(), 3);
}

#[test]
fn authored_detector_constructor_consumes_one_world_logic_random_draw() {
    let mut plain = GameLogic::new();
    plain.set_logic_random_seed(0x51EA17);
    admit(&mut plain, "PlainScoutCar", "");
    create(&mut plain, "PlainScoutCar");
    let baseline_without_detector = plain.timing.logic_random.snapshot();

    let mut detector_world = GameLogic::new();
    detector_world.set_logic_random_seed(0x51EA17);
    admit(&mut detector_world, "PlainScoutCar", DETECTOR);
    create(&mut detector_world, "PlainScoutCar");

    let expected = game_engine::common::random_value::SessionRandom::from_state(
        baseline_without_detector,
    );
    expected.next_int(1, 27);
    assert_eq!(
        detector_world.timing.logic_random.seed_words(),
        expected.seed_words(),
        "StealthDetectorUpdate ctor must advance the owning world's logic stream exactly once"
    );
}

#[test]
fn authored_detector_constructor_staggers_first_scan() {
    let mut world = GameLogic::new();
    admit(&mut world, "PlainScoutCar", DETECTOR);
    let a = create(&mut world, "PlainScoutCar");
    let b = create(&mut world, "PlainScoutCar");
    for id in [a, b] {
        let object = world.host_object(id).unwrap();
        let (next, rate) = (object.sensors.detector.next_scan_frame, object.sensors.detector.rate_frames);
        assert_eq!(rate, 27);
        // StealthDetectorUpdate ctor: GameLogicRandomValue(1, DetectionRate).
        assert!(
            (1..=rate).contains(&next),
            "first scan {next} outside 1..={rate}"
        );
        assert!(!object.sensors.detector.scan_due(0));
    }
}

#[test]
fn authored_can_detect_while_contained_controls_transport_scanning() {
    fn run(can_detect: bool) -> bool {
        let mut world = GameLogic::new();
        let detector_module = format!(
            "Behavior = StealthDetectorUpdate DetectorTag\nDetectionRate = 500\nDetectionRange = 200\nCanDetectWhileContained = {}\nEnd\n",
            if can_detect { "Yes" } else { "No" }
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-contained-detector.ini".into(),
                    format!(
                        "Object CarryVehicle\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject ContainedDetector\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{detector_module}End\nObject HiddenInfantry\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = StealthUpdate StealthTag\nStealthDelay = 0\nInnateStealth = Yes\nEnd\nEnd"
                    ),
                )])
                .unwrap(),
            )
            .unwrap();
        let carrier = world
            .create_object("CarryVehicle", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let detector = world
            .create_object("ContainedDetector", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let target = world
            .create_object("HiddenInfantry", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        world.host_object_mut(detector).unwrap().transit.contained_by = Some(carrier);
        world
            .host_object_mut(detector)
            .unwrap()
            .sensors.detector
            .next_scan_frame = 0;
        world
            .host_object_mut(target)
            .unwrap()
            .set_status_stealthed(true);
        // C++ markAsDetected only arms m_detectionExpiresFrame; the DETECTED
        // status bit is applied by the object's own StealthUpdate on its next
        // pass (StealthUpdate.cpp:783-811), so the second scan frame is the
        // observable visibility state.
        world.update_stealth_and_detection().unwrap();
        assert!(!world.host_object(target).unwrap().status.detected);
        world.update_stealth_and_detection().unwrap();
        world.host_object(target).unwrap().status.detected
    }

    assert!(
        run(true),
        "CanDetectWhileContained = Yes must scan from a transport"
    );
    assert!(
        !run(false),
        "CanDetectWhileContained = No must sleep in a transport"
    );
}

#[test]
fn authored_detector_creation_draws_once_from_the_receiving_world() {
    let mut first = GameLogic::new();
    let mut peer = GameLogic::new();
    admit(&mut first, "PlainScoutCar", DETECTOR);
    admit(&mut peer, "PlainScoutCar", DETECTOR);
    first.timing.logic_random.seed_random(73);
    peer.timing.logic_random.seed_random(149);
    let mut expected_first = first.timing.logic_random.snapshot();
    let mut expected_peer = peer.timing.logic_random.snapshot();
    let first_wake = expected_first.next_int(1, 27) as u32;
    let peer_wake = expected_peer.next_int(1, 27) as u32;
    let peer_before = peer.timing.logic_random.seed_words();

    // Publish the peer stream in the receiving Common scope. Constructor
    // jitter must still follow the world doing the actual Object creation.
    let common = first.services.world_services.common().clone();
    let first_id = common.with_logic_rng_owner(peer.timing.logic_random.clone(), || {
        create(&mut first, "PlainScoutCar")
    });
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
    assert_eq!(first.timing.logic_random.seed_words(), expected_first.seed_words());
    assert_eq!(
        first
            .host_object(first_id)
            .unwrap()
            .sensors.detector
            .next_scan_frame,
        first_wake
    );

    let peer_id = create(&mut peer, "PlainScoutCar");
    assert_eq!(first_id, peer_id);
    assert_eq!(peer.timing.logic_random.seed_words(), expected_peer.seed_words());
    assert_eq!(
        peer.host_object(peer_id).unwrap().sensors.detector.next_scan_frame,
        peer_wake
    );
}

#[test]
fn authored_detector_settings_and_saved_wake_belong_to_the_receiving_world() {
    use crate::save_load::snapshot::SnapshotBuilder;
    use game_engine::common::system::kind_of::KindOfMask;

    const NAME: &str = "SharedDetector";
    const ACTIVE: &str = "Behavior = StealthDetectorUpdate DetectorTag\n\
        DetectionRange = 450\nDetectionRate = 500\nExtraRequiredKindOf = INFANTRY\n\
        ExtraForbiddenKindOf = AIRCRAFT\nCanDetectWhileContained = Yes\nEnd\n";
    const DORMANT: &str = "Behavior = StealthDetectorUpdate DetectorTag\n\
        DetectionRange = 125\nDetectionRate = 1000\nExtraRequiredKindOf = VEHICLE\n\
        ExtraForbiddenKindOf = INFANTRY\nInitiallyDisabled = Yes\nEnd\n";

    let mut first = GameLogic::new();
    let mut peer = GameLogic::new();
    admit(&mut first, NAME, ACTIVE);
    admit(&mut peer, NAME, DORMANT);
    let id = create(&mut first, NAME);
    assert_eq!(id, create(&mut peer, NAME));

    let object = first.host_object_mut(id).unwrap();
    assert!(object.sensors.detector.enabled);
    assert_eq!(object.sensors.detector.range, 450.0);
    assert_eq!(object.sensors.detector.rate_frames, 15);
    assert_eq!(object.sensors.detector.required_kinds, KindOfMask::INFANTRY.bits());
    assert_eq!(object.sensors.detector.forbidden_kinds, KindOfMask::AIRCRAFT.bits());
    assert!((1..=15).contains(&object.sensors.detector.next_scan_frame));
    object.sensors.detector.next_scan_frame = 42;
    let active_state = *object.sensors.detector;

    let object = peer.host_object(id).unwrap();
    let peer_state = *object.sensors.detector;
    assert!(!peer_state.enabled);
    assert_eq!(peer_state.range, 125.0);
    assert_eq!(peer_state.rate_frames, 30);
    assert_eq!(peer_state.next_scan_frame, 0);
    assert_eq!(peer_state.required_kinds, KindOfMask::VEHICLE.bits());
    assert_eq!(peer_state.forbidden_kinds, KindOfMask::INFANTRY.bits());
    assert!(!object.authored_stealth_detector().unwrap().can_detect_while_transported);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let bytes = generals_save::encode(&snapshot).unwrap();
    let snapshot = generals_save::decode(&bytes).unwrap();
    let mut restored = GameLogic::new();
    admit(&mut restored, NAME, ACTIVE);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();

    let object = restored.host_object(id).unwrap();
    assert_eq!(*object.sensors.detector, active_state);
    assert!(object.authored_stealth_detector().unwrap().can_detect_while_transported);
    assert_eq!(*peer.host_object(id).unwrap().sensors.detector, peer_state);
}
