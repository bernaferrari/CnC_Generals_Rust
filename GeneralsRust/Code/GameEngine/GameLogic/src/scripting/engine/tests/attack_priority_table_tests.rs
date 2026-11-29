//! ScriptEngine.cpp:6483-6639,8923-8941 table behavior through production callers.
use super::*;
use game_engine::common::system::xfer_load::XferLoad;
use game_engine::common::system::xfer_save::XferSave;
use std::io::Cursor;

fn priority(engine: &ScriptEngine, name: &str) -> i32 {
    engine.get_attack_info(name).unwrap().default_priority
}

fn script_default(engine: &ScriptEngine, name: &str, value: i32) {
    let mut action = ScriptAction::new(ScriptActionType::SetDefaultAttackPriority);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::AttackPrioritySet,
            name.into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, value))
        .unwrap();
    engine.with_active(|| {
        let dispatch_state = std::cell::RefCell::new(ScriptContext::at_frame(0));
        let mut dispatch = ScriptActionDispatcher::new(&engine, &dispatch_state);
        assert_eq!(
            dispatch.execute_action(&action).unwrap(),
            ScriptActionResult::Success
        );
    });
}

#[test]
fn default_missing_and_named_lookup_keep_cpp_row_order() {
    let _serial = crate::test_sync::lock();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    assert_eq!(priority(&engine, ""), 1);
    assert_eq!(engine.get_attack_info("Missing").unwrap().get_name(), "");
    assert!(engine.set_priority_default("Zulu", 7));
    assert!(engine.set_priority_default("Alpha", 9));
    assert_eq!(priority(&engine, "Zulu"), 7);
    assert_eq!(priority(&engine, "Missing"), 1);
    let rows = engine.snapshot_xfer_tail().attack_priorities;
    assert_eq!(
        rows.iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(),
        vec![("", 1), ("Zulu", 7), ("Alpha", 9)]
    );
}

#[test]
fn empty_named_row_is_distinct_from_canonical_default() {
    let _serial = crate::test_sync::lock();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    // C++ findAttackInfo searches from1 even for an empty input name.
    assert!(engine.set_priority_default("", 77));
    assert_eq!(priority(&engine, ""), 77);
    assert_eq!(priority(&engine, "Missing"), 1);
    assert_eq!(
        engine
            .snapshot_xfer_tail()
            .attack_priorities
            .iter()
            .map(|r| r.1)
            .collect::<Vec<_>>(),
        vec![1, 77]
    );
}

#[test]
fn capacity_rejects_new_rows_but_updates_existing_rows() {
    let _serial = crate::test_sync::lock();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    for i in 1..MAX_ATTACK_PRIORITIES {
        assert!(engine.set_priority_default(&format!("Row{i}"), i as i32));
    }
    assert!(!engine.set_priority_default("Overflow", 999));
    assert_eq!(priority(&engine, "Overflow"), 1);
    assert!(engine.set_priority_default("Row1", -5));
    assert_eq!(priority(&engine, "Row1"), -5);
    assert_eq!(
        engine.snapshot_xfer_tail().attack_priorities.len(),
        MAX_ATTACK_PRIORITIES
    );
}

#[test]
fn live_script_edits_update_existing_definition_without_new_row() {
    let _serial = crate::test_sync::lock();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    script_default(&engine, "Live", 4);
    let old_snapshot = engine.get_attack_info("Live").unwrap();
    script_default(&engine, "Live", 13);
    assert_eq!(priority(&engine, "Live"), 13);
    assert_eq!(
        old_snapshot.default_priority, 4,
        "public getter still returns an owned snapshot"
    );
    assert_eq!(engine.snapshot_xfer_tail().attack_priorities.len(), 2);
}

#[test]
fn independent_engine_construction_does_not_publish_or_replace_definitions() {
    let _serial = crate::test_sync::lock();
    let first = ScriptEngine::new_in_published_world().unwrap();
    script_default(&first, "SharedName", 4);
    first.with_active(|| {
        let second = ScriptEngine::new_in_published_world().unwrap();
        assert_eq!(
            with_active_script_engine_ref(|e| priority(e, "SharedName")),
            Some(4)
        );
        script_default(&second, "SharedName", 19);
        assert_eq!(priority(&second, "SharedName"), 19);
        assert_eq!(
            with_active_script_engine_ref(|e| priority(e, "SharedName")),
            Some(4)
        );
    });
    assert_eq!(priority(&first, "SharedName"), 4);
}

#[test]
fn reset_recreates_default_and_removes_named_rows() {
    let _serial = crate::test_sync::lock();
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    assert!(engine.set_priority_default("BeforeReset", 23));
    let before = engine.get_attack_info("BeforeReset").unwrap();
    engine.reset();
    assert_eq!(priority(&engine, "BeforeReset"), 1);
    assert_eq!(engine.snapshot_xfer_tail().attack_priorities.len(), 1);
    assert_eq!(before.default_priority, 23);
    assert!(engine.set_priority_default("AfterReset", 31));
    assert_eq!(priority(&engine, "AfterReset"), 31);
}

#[test]
fn host_tail_preserves_row_order_overrides_and_empty_restore_default() {
    let _serial = crate::test_sync::lock();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let mut tail = engine.snapshot_xfer_tail();
    tail.attack_priorities = vec![
        ("".into(), 1, vec![]),
        (
            "Zulu".into(),
            7,
            vec![("Tank".into(), 100), ("Worker".into(), -4)],
        ),
        ("Alpha".into(), 9, vec![]),
    ];
    engine.restore_xfer_tail(&tail);
    assert_eq!(
        engine.get_attack_info("Zulu").unwrap().get_priority("Tank"),
        100
    );
    assert_eq!(
        engine
            .get_attack_info("Zulu")
            .unwrap()
            .get_priority("Worker"),
        -4
    );
    assert_eq!(
        engine
            .get_attack_info("Zulu")
            .unwrap()
            .get_priority("Other"),
        7
    );
    assert_eq!(
        engine.snapshot_xfer_tail().attack_priorities,
        tail.attack_priorities
    );
    tail.attack_priorities.clear();
    engine.restore_xfer_tail(&tail);
    assert_eq!(
        engine.snapshot_xfer_tail().attack_priorities,
        vec![(String::new(), 1, vec![])]
    );
}

#[test]
fn base_xfer_round_trip_keeps_priority_wire_and_rng() {
    let _serial = crate::test_sync::lock();
    get_named_object_tracker().clear().unwrap();
    let before = game_engine::common::random_value::get_game_logic_random_seed_state();
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    // C++ load intentionally starts a fade when saved fade is None; use the
    // actual new-map phase so full-wire resave remains a valid invariant.
    engine.interpreter_mut().new_map();
    assert!(engine.set_priority_default("Zulu", 7));
    assert!(engine.set_priority_default("Alpha", -9));
    let mut saved = Cursor::new(Vec::new());
    engine.xfer(&mut XferSave::new(&mut saved, 1)).unwrap();
    let saved = saved.into_inner();
    let mut restored = ScriptEngine::new_in_published_world().unwrap();
    restored
        .xfer(&mut XferLoad::new(Cursor::new(saved.clone()), 1))
        .unwrap();
    assert_eq!(priority(&restored, "Zulu"), 7);
    assert_eq!(priority(&restored, "Alpha"), -9);
    assert_eq!(
        restored.snapshot_xfer_tail().attack_priorities,
        engine.snapshot_xfer_tail().attack_priorities
    );
    let mut resaved = Cursor::new(Vec::new());
    restored.xfer(&mut XferSave::new(&mut resaved, 1)).unwrap();
    assert_eq!(resaved.into_inner(), saved);
    assert_eq!(
        game_engine::common::random_value::get_game_logic_random_seed_state(),
        before
    );
    println!("priority_table_wire={saved:02x?}");
}

fn saved_table(names: &[&str]) -> (AttackPriorityTable, Vec<u8>) {
    let mut table = AttackPriorityTable::new();
    table.ensure_default();
    for (i, name) in names.iter().enumerate() {
        table.with_mut(name, true, |info| info.default_priority = i as i32 + 5);
    }
    let mut out = Cursor::new(Vec::new());
    xfer_attack_priorities(&mut table, &mut XferSave::new(&mut out, 1)).unwrap();
    (table, out.into_inner())
}

fn table_rows(table: &AttackPriorityTable) -> Vec<(String, i32)> {
    table
        .entries()
        .iter()
        .map(|r| (r.name.clone(), r.default_priority))
        .collect()
}

/// ScriptEngine.cpp:8923-8941: the int live count must agree with the ushort
/// row prefix (1..=MAX_ATTACK_PRIORITIES); malformed loads leave the table intact.
#[test]
fn malformed_attack_priority_count_load_rejects_and_preserves_table() {
    let _serial = crate::test_sync::lock();
    let (_, wire) = saved_table(&["Zulu", "Alpha"]);
    let mut cases: Vec<(&str, Vec<u8>)> = Vec::new();
    for (label, count) in [
        ("negative", -1i32),
        ("zero", 0),
        ("over_max", MAX_ATTACK_PRIORITIES as i32 + 1),
        ("mismatch_high", 4),
        ("mismatch_low", 2),
    ] {
        let mut bad = wire.clone();
        let n = bad.len();
        bad[n - 4..].copy_from_slice(&count.to_le_bytes());
        cases.push((label, bad));
    }
    cases.push(("truncated", wire[..wire.len() - 2].to_vec()));
    for (label, bad) in cases {
        let (mut target, _) = saved_table(&["Keep"]);
        let before = table_rows(&target);
        let result = xfer_attack_priorities(&mut target, &mut XferLoad::new(Cursor::new(bad), 1));
        assert!(result.is_err(), "{label}: malformed count accepted");
        if label != "truncated" {
            assert_eq!(result.err(), Some(XferStatus::InvalidData), "{label}");
        }
        assert_eq!(table_rows(&target), before, "{label}: table not preserved");
    }
    let (mut ok, _) = saved_table(&["Keep"]);
    xfer_attack_priorities(&mut ok, &mut XferLoad::new(Cursor::new(wire), 1)).unwrap();
    assert_eq!(table_rows(&ok).len(), 3);
}

#[test]
fn excessive_row_prefix_is_invalid_data_and_preserves_table() {
    let _serial = crate::test_sync::lock();
    let (mut table, _) = saved_table(&["Keep"]);
    let before = table_rows(&table);
    let wire = ((MAX_ATTACK_PRIORITIES + 1) as u16).to_le_bytes();
    let result = xfer_attack_priorities(&mut table, &mut XferLoad::new(Cursor::new(wire), 1));
    assert_eq!(result.err(), Some(XferStatus::InvalidData));
    assert_eq!(table_rows(&table), before);
}

#[test]
fn oversized_host_restore_cannot_be_serialized_even_after_u16_wrap() {
    let _serial = crate::test_sync::lock();
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    let mut tail = engine.snapshot_xfer_tail();
    tail.attack_priorities = (0..=MAX_ATTACK_PRIORITIES)
        .map(|i| (format!("Row{i}"), i as i32, vec![]))
        .collect();
    engine.restore_xfer_tail(&tail);
    assert_eq!(
        priority(&engine, &format!("Row{MAX_ATTACK_PRIORITIES}")),
        MAX_ATTACK_PRIORITIES as i32
    );
    let mut engine_out = Cursor::new(Vec::new());
    assert_eq!(
        engine.xfer(&mut XferSave::new(&mut engine_out, 1)).err(),
        Some(XferStatus::InvalidData)
    );
    let mut out = Cursor::new(Vec::new());
    let mut table = AttackPriorityTable::new();
    table.restore(vec![AttackPriorityInfo::new(); MAX_ATTACK_PRIORITIES + 1]);
    assert_eq!(
        xfer_attack_priorities(&mut table, &mut XferSave::new(&mut out, 1)).err(),
        Some(XferStatus::InvalidData)
    );
    assert!(out.into_inner().is_empty());

    table.restore(vec![AttackPriorityInfo::new(); u16::MAX as usize + 1]);
    let mut out = Cursor::new(Vec::new());
    assert_eq!(
        xfer_attack_priorities(&mut table, &mut XferSave::new(&mut out, 1)).err(),
        Some(XferStatus::InvalidData)
    );
    assert!(out.into_inner().is_empty());
}
