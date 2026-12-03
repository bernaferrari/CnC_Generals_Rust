//! Admitted typed Dozer records compared to executed original C++ fields.
//! Passive serialization inputs are installed directly, not through the codec
//! under test. Original inherited AI payload/gameplay remain outside this oracle.
use super::*;
use crate::game_logic::{GameLogic, Player, Team};
use generals_sim::dozer::{DozerBuildSubTask, DozerDockPointInfo, DozerTask, PrimaryState};
use glam::Vec3;

const ORIGINAL_CPP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../GameEngine/GameLogic/src/object/update/ai_update/dozer_ai_update/snapshot/dozer_primary_original.jsonl"
));
fn decode_hex(text: &str) -> Vec<u8> {
    assert_eq!(text.len() % 2, 0);
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}
fn event(row: &serde_json::Value, label: &str) -> (usize, Option<usize>) {
    let text = row["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|value| value.as_str())
        .find(|text| text.rsplit(':').next() == Some(label))
        .unwrap_or_else(|| panic!("executed original trace lacks {label}"));
    let mut parts = text.split(':');
    let offset = parts.next().unwrap().parse().unwrap();
    let size = parts.next().unwrap().parse().ok();
    (offset, size)
}
fn passive_admitted_source(case: &str) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.frame = 31;
    world.add_player(Player::new(0, Team::USA, "Original component", true));
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "original-dozer-xfer.ini".into(),
        "Object OriginalDozer\nKindOf = VEHICLE DOZER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = DozerAIUpdate DozerTaskSource\nRepairHealthPercentPerSecond = 2\nEnd\nEnd\n".into(),
    )])
    .expect("actual authored content");
    world
        .admit_receiving_module_content(content)
        .expect("admission");
    let id = world
        .create_object_for_player("OriginalDozer", 0, Vec3::ZERO)
        .expect("actual typed factory");
    let actor = world.host_object_mut(id).unwrap();
    assert!(
        actor
            .thing()
            .template
            .receiving_client_template
            .as_ref()
            .and_then(|source| source.dozer_ai_identity())
            .is_some()
    );
    // This is a passive component fixture, deliberately not an update/command
    // test. The values match the C++ harness inputs, not its encoded output.
    let owner = &mut actor.dozer_tasks;
    (owner.primary.state, owner.current) = match case {
        "idle" => (PrimaryState::Idle, DozerTask::Invalid),
        "repair" => (PrimaryState::Repair, DozerTask::Repair),
        _ => panic!("unknown executed original fixture {case}"),
    };
    owner.primary.control.initialized = true;
    owner.primary.control.sleep_until = 77;
    owner.primary.control.default_id = 0;
    owner.primary.control.goal_object = 99;
    // Original XYZ=(11,22,33). Main uses XZ ground: literal setup swaps Y/Z.
    owner.primary.control.goal_position = Vec3::new(11.0, 33.0, 22.0);
    owner.primary.control.locked = true;
    // Core's private idle fields have serde data access. This does not call
    // an encoder or create an expected byte representation.
    let mut idle = serde_json::to_value(&owner.primary.idle).unwrap();
    idle["idle_since"] = 31.into();
    idle["player"] = 2.into();
    idle["marked"] = true.into();
    owner.primary.idle = serde_json::from_value(idle).unwrap();
    owner.build_sub_task = DozerBuildSubTask::DoBuildAtDock;
    for i in 0..3 {
        owner.requests[i].target = Some(ObjectId(if i < 2 { 42 } else { 43 }));
        owner.requests[i].order_frame = 100 + (i / 2) as u32;
        for j in 0..3 {
            let step = (i * 10 + j) as f32;
            owner.docks[i][j] = DozerDockPointInfo {
                valid: (i + j) % 2 != 0,
                // Literal sourceXYZ=(100+step,200+step,300+step), manually
                // translated to MainXYZ. Includes all invalid raw locations.
                location: Vec3::new(100.0 + step, 300.0 + step, 200.0 + step),
            };
        }
    }
    (world, id)
}
#[test]
fn admitted_main_dozer_record_preserves_original_cpp_fields() {
    let mut cases = Vec::new();
    for line in ORIGINAL_CPP.lines() {
        let row: serde_json::Value = serde_json::from_str(line).expect("executed C++ JSONL");
        let case = row["case"].as_str().unwrap();
        let (world, id) = passive_admitted_source(case);
        let component = DozerTaskObjectSnapshot::capture(world.host_object(id).unwrap())
            .expect("production admitted Main capture");
        let encoded = bincode::serde::encode_to_vec(&component, bincode::config::legacy()).unwrap();
        let saved: DozerTaskObjectSnapshot =
            crate::save_load::snapshot::world_codec::decode_exact(&encoded).unwrap();
        assert_eq!(saved.source.as_ref().unwrap().1, "DozerTaskSource");

        let original = decode_hex(row["dozer_stubbed_base_hex"].as_str().unwrap());
        let u32_at = |offset| u32::from_le_bytes(original[offset..offset + 4].try_into().unwrap());
        let position = |label: &str| event(&row, label).0;
        let i32_at = |offset| i32::from_le_bytes(original[offset..offset + 4].try_into().unwrap());
        let float_at = |offset| f32::from_bits(u32_at(offset));
        for (i, &(target, frame)) in saved.requests.iter().enumerate() {
            assert_eq!(target, u32_at(position(&format!("request{i}.target"))), "{case}");
            assert_eq!(frame, u32_at(position(&format!("request{i}.frame"))), "{case}");
        }
        let sleep = position("primary.sleep");
        let object = position("primary.goalObject");
        let control = &saved.primary.control;
        assert_eq!(control.sleep_until, u32_at(sleep));
        assert_eq!(control.default_id, u32_at(sleep + 4));
        assert_eq!(saved.primary.state.id(), u32_at(sleep + 8));
        assert_eq!(control.goal_object, u32_at(object));
        assert_eq!(
            control.goal_position,
            Vec3::new(float_at(object + 4), float_at(object + 12), float_at(object + 8))
        );
        assert_eq!(control.locked, original[object + 16] != 0);
        assert_eq!(control.initialized, original[object + 17] != 0);
        if saved.primary.state == PrimaryState::Idle {
            let idle = &saved.primary.idle;
            assert_eq!(idle.idle_since, u32_at(object - 9));
            assert_eq!(idle.player, i32_at(object - 5));
            assert_eq!(idle.marked, original[object - 1] != 0);
        } else {
            assert_eq!(saved.primary.idle.idle_since, 0);
        }
        assert_eq!(saved.current, i32_at(position("currentTask")));
        for (i, task_docks) in saved.docks.iter().enumerate() {
            for (j, &(valid, xyz)) in task_docks.iter().enumerate() {
                let dock = format!("dock{i}{j}");
                assert_eq!(valid, original[position(&format!("{dock}.valid"))] != 0);
                assert_eq!(xyz, ["x", "y", "z"].map(|axis| {
                    float_at(position(&format!("{dock}.{axis}")))
                }));
            }
        }
        assert_eq!(saved.build_sub_task, i32_at(position("buildSubTask")));
        assert_eq!(row["invalid_docks_roundtrip"], true);
        cases.push(case.to_owned());
    }
    assert_eq!(cases, ["idle", "repair"], "both original fixtures execute");
}
