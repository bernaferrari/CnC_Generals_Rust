// C++ DataChunk.cpp:869 and Scripts.cpp:1663/2425: file name ids are not engine keys.
mod map_name_key_tests {
    use super::*;
    use game_engine::common::system::DataChunkOutput;
    use crate::game_logic::ScriptInterpreter;
    use generals_sim::scripting::program::ScriptTemplateLookup;

    #[derive(Clone, Copy)]
    struct Record {
        condition: ConditionType,
        condition_key: u32,
        condition_version: u16,
        action: ScriptActionType,
        action_key: u32,
        action_version: u16,
    }
    impl Record {
        fn valid(engine: &ScriptInterpreter) -> Self {
            Self {
                condition: ConditionType::ConditionTrue,
                condition_key: engine
                    .get_condition_template(ConditionType::ConditionTrue as usize)
                    .unwrap()
                    .base
                    .internal_name_key,
                condition_version: 4,
                action: ScriptActionType::Victory,
                action_key: engine
                    .get_action_template(ScriptActionType::Victory as usize)
                    .unwrap()
                    .base
                    .internal_name_key,
                action_version: 2,
            }
        }
    }
    fn write_document(
        out: &mut DataChunkOutput<'_>,
        record: Record,
        sides: bool,
        padding: usize,
    ) {
        // Extra labels move file-local name ids without changing engine keys.
        for i in 0..padding {
            out.open_data_chunk(&format!("Unused{i}"), 1);
            out.close_data_chunk();
        }
        if sides {
            out.open_data_chunk("SidesList", 2);
            out.write_int(0);
            out.write_int(0);
        }
        out.open_data_chunk("PlayerScriptsList", 1);
        out.open_data_chunk("ScriptList", 1);
        out.open_data_chunk("ScriptGroup", 2);
        out.write_ascii_string("key-group");
        out.write_byte(1);
        out.write_byte(0);
        out.open_data_chunk("Script", 2);
        for text in ["key-script", "comment", "condition", "actions"] {
            out.write_ascii_string(text);
        }
        for flag in [1, 0, 1, 1, 1, 0] {
            out.write_byte(flag);
        }
        out.write_int(7);
        out.open_data_chunk("OrCondition", 1);
        out.open_data_chunk("Condition", record.condition_version);
        out.write_int(record.condition as i32);
        if record.condition_version >= 4 {
            out.write_name_key(record.condition_key);
        }
        out.write_int(0);
        out.close_data_chunk();
        out.close_data_chunk();
        for label in ["ScriptAction", "ScriptActionFalse"] {
            out.open_data_chunk(label, record.action_version);
            out.write_int(record.action as i32);
            if record.action_version >= 2 {
                out.write_name_key(record.action_key);
            }
            out.write_int(0);
            out.close_data_chunk();
        }
        for _ in 0..4 {
            out.close_data_chunk();
        }
        if sides {
            out.close_data_chunk();
        }
    }

    fn finish_document(out: DataChunkOutput<'_>) -> ChunkyMap {
        let bytes = out.into_ckmp_bytes();
        let (toc, body_offset) = parse_chunk_toc(&bytes).unwrap();
        ChunkyMap {
            source: PathBuf::from("cpp-name-key.map"),
            bytes,
            toc,
            body_offset,
        }
    }

    fn document(record: Record, sides: bool, padding: usize) -> ChunkyMap {
        let mut out = DataChunkOutput::new();
        write_document(&mut out, record, sides, padding);
        finish_document(out)
    }

    fn document_in_namespace(
        record: Record,
        sides: bool,
        padding: usize,
        names: &mut NameKeyNamespace,
    ) -> ChunkyMap {
        let mut out = DataChunkOutput::with_namespace(names);
        write_document(&mut out, record, sides, padding);
        finish_document(out)
    }
    struct Templates(ScriptTemplateLookup);
    impl Templates {
        fn new(engine: &ScriptInterpreter) -> Self {
            Self(engine.script_template_lookup())
        }
        fn read(&self, document: &ChunkyMap) -> MapScriptLoadResult {
            load_map_scripts_from_chunky_with_templates(document, &self.0)
                .unwrap()
                .unwrap()
        }
    }
    fn read(
        engine: &ScriptInterpreter,
        document: &ChunkyMap,
    ) -> (ConditionType, ScriptActionType, ScriptActionType) {
        decoded(Templates::new(engine).read(document))
    }
    fn decoded(result: MapScriptLoadResult) -> (ConditionType, ScriptActionType, ScriptActionType) {
        assert_eq!(result.total_scripts, 1);
        assert_eq!(result.script_lists.len(), 1);
        let group = result.script_lists[0].first_group.as_ref().unwrap();
        assert_eq!(group.group_name, "key-group");
        let script = group.first_script.as_ref().unwrap();
        assert_eq!(script.script_name, "key-script");
        assert_eq!(script.delay_evaluation_seconds, 7);
        let condition = script
            .condition
            .as_ref()
            .unwrap()
            .first_and
            .as_ref()
            .unwrap();
        let action = script.action.as_ref().unwrap();
        let otherwise = script.action_false.as_ref().unwrap();
        assert_eq!(
            (condition.num_parms, action.num_parms, otherwise.num_parms),
            (0, 0, 0)
        );
        (
            condition.condition_type,
            action.action_type,
            otherwise.action_type,
        )
    }
    #[test]
    fn dropping_earlier_templates_cannot_erase_later_decode_definitions() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        let earlier = Templates::new(&engine);
        let later = Templates::new(&engine);
        drop(earlier);
        for sides in [false, true] {
            assert_eq!(
                decoded(later.read(&document(record, sides, 9))),
                (
                    ConditionType::ConditionTrue,
                    ScriptActionType::Victory,
                    ScriptActionType::Victory
                )
            );
        }
    }
    #[test]
    fn conflicting_catalogs_stay_explicit_across_interleaved_decode_routes() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        let authored = engine.script_template_lookup();
        let empty = ScriptTemplateLookup::default();
        for sides in [false, true] {
            let map = document(record, sides, 9);
            for (catalog, expected) in [
                (
                    &authored,
                    (
                        ConditionType::ConditionTrue,
                        ScriptActionType::Victory,
                        ScriptActionType::Victory,
                    ),
                ),
                (
                    &empty,
                    (
                        ConditionType::ConditionFalse,
                        ScriptActionType::NoOp,
                        ScriptActionType::NoOp,
                    ),
                ),
                (
                    &authored,
                    (
                        ConditionType::ConditionTrue,
                        ScriptActionType::Victory,
                        ScriptActionType::Victory,
                    ),
                ),
            ] {
                assert_eq!(
                    decoded(
                        load_map_scripts_from_chunky_with_templates(&map, catalog)
                            .unwrap()
                            .unwrap()
                    ),
                    expected
                );
            }
        }
    }

    #[test]
    fn same_named_records_stay_instance_isolated_across_thread_admission_and_writing() {
        use gamelogic::system::engine_stores::new_world_services;

        let first = new_world_services();
        let second = new_world_services();
        first
            .common()
            .name_key_namespace
            .lock()
            .unwrap()
            .name_to_key("first-owner-admission");
        {
            let mut names = second.common().name_key_namespace.lock().unwrap();
            for index in 0..64 {
                names.name_to_key(&format!("second-owner-admission-{index}"));
            }
        }

        let first_engine = crate::game_logic::new_script_interpreter(first.common());
        let second_engine = crate::game_logic::new_script_interpreter(second.common());
        let first_record = Record::valid(&first_engine);
        let second_record = Record::valid(&second_engine);
        assert_ne!(first_record.condition_key, second_record.condition_key);
        assert_ne!(first_record.action_key, second_record.action_key);

        let (first_document, second_document) = std::thread::scope(|scope| {
            let first_write = scope.spawn(|| {
                let mut names = first.common().name_key_namespace.lock().unwrap();
                document_in_namespace(first_record, false, 9, &mut names)
            });
            let second_write = scope.spawn(|| {
                let mut names = second.common().name_key_namespace.lock().unwrap();
                document_in_namespace(second_record, true, 9, &mut names)
            });
            (first_write.join().unwrap(), second_write.join().unwrap())
        });

        for document in [&first_document, &second_document] {
            assert!(document.toc.values().any(|name| name == "CONDITION_TRUE"));
            assert!(document.toc.values().any(|name| name == "VICTORY"));
            assert!(!document.toc.values().any(|name| name.is_empty()));
        }

        let expected = (
            ConditionType::ConditionTrue,
            ScriptActionType::Victory,
            ScriptActionType::Victory,
        );
        let decode = |
            world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
            catalog: ScriptTemplateLookup,
            document: &ChunkyMap,
        | {
            let owner = world.clone();
            let mut names = world.common().name_key_namespace.lock().unwrap();
            decoded(
                load_map_scripts_from_chunky_with_catalog(
                    document,
                    catalog,
                    &mut names,
                    move || owner.allocate_script_group(),
                )
                .unwrap()
                .unwrap(),
            )
        };
        let first_catalog = first_engine.script_template_lookup();
        let second_catalog = second_engine.script_template_lookup();
        assert_eq!(decode(&first, first_catalog.clone(), &first_document), expected);
        let second_result = std::thread::scope(|scope| {
            scope
                .spawn(|| decode(&second, second_catalog, &second_document))
                .join()
                .unwrap()
        });
        assert_eq!(second_result, expected);
        assert_eq!(decode(&first, first_catalog, &first_document), expected);
    }

    #[test]
    fn standalone_public_adapter_preserves_ordinal_only_records() {
        // Exercise the real adapter without publishing a fixture. These older
        // records contain no template keys. Named-record owner selection and
        // cross-thread key namespaces remain separate migration obligations.
        let engine = crate::game_logic::detached_script_interpreter();
        let mut ordinal = Record::valid(&engine);
        ordinal.condition_version = 3;
        ordinal.action_version = 1;
        for sides in [false, true] {
            assert_eq!(
                decoded(
                    load_map_scripts_from_chunky_with_templates(
                        &document(ordinal, sides, 9),
                        &ScriptTemplateLookup::default(),
                    )
                        .unwrap()
                        .unwrap()
                ),
                (
                    ConditionType::ConditionTrue,
                    ScriptActionType::Victory,
                    ScriptActionType::Victory
                )
            );
        }
    }
    #[test]
    fn direct_condition_matches_ordinal_by_decoded_name() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        assert_eq!(
            read(&engine, &document(record, false, 0)).0,
            ConditionType::ConditionTrue
        );
    }
    #[test]
    fn direct_condition_rematches_stale_ordinal_by_decoded_name() {
        let engine = crate::game_logic::detached_script_interpreter();
        let mut record = Record::valid(&engine);
        record.condition = ConditionType::ConditionFalse;
        assert_eq!(
            read(&engine, &document(record, false, 0)).0,
            ConditionType::ConditionTrue
        );
    }
    #[test]
    fn direct_action_matches_ordinal_by_decoded_name() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        let (_, yes, no) = read(&engine, &document(record, false, 0));
        assert_eq!(yes, ScriptActionType::Victory);
        assert_eq!(no, ScriptActionType::Victory);
    }
    #[test]
    fn direct_action_rematches_stale_ordinal_in_both_branches() {
        let engine = crate::game_logic::detached_script_interpreter();
        let mut record = Record::valid(&engine);
        record.action = ScriptActionType::NoOp;
        let (_, yes, no) = read(&engine, &document(record, false, 0));
        assert_eq!(yes, ScriptActionType::Victory);
        assert_eq!(no, ScriptActionType::Victory);
    }
    #[test]
    fn direct_and_sides_decode_identical_named_records_after_file_id_changes() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        for padding in [0, 9] {
            assert_eq!(
                read(&engine, &document(record, false, padding)),
                read(&engine, &document(record, true, padding))
            );
        }
    }
    #[test]
    fn unknown_names_keep_false_noop_in_both_paths() {
        let engine = crate::game_logic::detached_script_interpreter();
        let mut record = Record::valid(&engine);
        record.condition_key = NameKeyGenerator::name_to_key("UNKNOWN_MAP_CONDITION");
        record.action_key = NameKeyGenerator::name_to_key("UNKNOWN_MAP_ACTION");
        for sides in [false, true] {
            assert_eq!(
                read(&engine, &document(record, sides, 0)),
                (
                    ConditionType::ConditionFalse,
                    ScriptActionType::NoOp,
                    ScriptActionType::NoOp
                )
            );
        }
    }
    #[test]
    fn older_versions_do_not_consume_a_name_key_word() {
        let engine = crate::game_logic::detached_script_interpreter();
        let mut record = Record::valid(&engine);
        record.condition_version = 3;
        record.action_version = 1;
        for sides in [false, true] {
            assert_eq!(
                read(&engine, &document(record, sides, 0)),
                (
                    ConditionType::ConditionTrue,
                    ScriptActionType::Victory,
                    ScriptActionType::Victory
                )
            );
        }
    }

    fn record_payload_offset(document: &ChunkyMap, label: &str, version: u16) -> usize {
        let id = *document.toc.iter().find(|(_, name)| *name == label).unwrap().0;
        let mut header = id.to_le_bytes().to_vec();
        header.extend_from_slice(&version.to_le_bytes());
        header.extend_from_slice(&12u32.to_le_bytes());
        let mut matches = document.bytes[document.body_offset..].windows(header.len())
            .enumerate().filter(|(_, bytes)| *bytes == header);
        let (start, _) = matches.next().expect("fixture record exists");
        assert!(matches.next().is_none(), "one fixture chunk for {label}");
        document.body_offset + start + header.len()
    }

    fn replace_packed_words(document: &mut ChunkyMap, condition_word: u32, action_word: u32) {
        for (label, version, word) in [
            ("Condition", 4u16, condition_word),
            ("ScriptAction", 2, action_word),
            ("ScriptActionFalse", 2, action_word),
        ] {
            let key_offset = record_payload_offset(document, label, version) + 4;
            document.bytes[key_offset..key_offset + 4].copy_from_slice(&word.to_le_bytes());
        }
    }

    #[test]
    fn out_of_range_ordinals_rematch_valid_names_or_become_false_and_noop() {
        let engine = crate::game_logic::detached_script_interpreter();
        let mut unknown = Record::valid(&engine);
        unknown.condition_key = NameKeyGenerator::name_to_key("UNMATCHED_CONDITION");
        unknown.action_key = NameKeyGenerator::name_to_key("UNMATCHED_ACTION");
        for sides in [false, true] {
            for (record, expected) in [
                (Record::valid(&engine), (ConditionType::ConditionTrue, ScriptActionType::Victory, ScriptActionType::Victory)),
                (unknown, (ConditionType::ConditionFalse, ScriptActionType::NoOp, ScriptActionType::NoOp)),
            ] {
                let mut map = document(record, sides, 0);
                for (label, version) in [("Condition", 4), ("ScriptAction", 2), ("ScriptActionFalse", 2)] {
                    let offset = record_payload_offset(&map, label, version);
                    map.bytes[offset..offset + 4].copy_from_slice(&999u32.to_le_bytes());
                }
                assert_eq!(read(&engine, &map), expected, "SidesList={sides}");
            }
        }
    }

    #[test]
    fn both_routes_reject_invalid_or_truncated_parameter_lists() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        let catalog = engine.script_template_lookup();
        for sides in [false, true] {
            for (label, version) in [("Condition", 4), ("ScriptAction", 2), ("ScriptActionFalse", 2)] {
                for invalid_count in [-1i32, i32::MAX, 1] {
                    let mut map = document(record, sides, 0);
                    let offset = record_payload_offset(&map, label, version) + 8;
                    // Each record ends after its parameter count, so even 1 is invalid.
                    map.bytes[offset..offset + 4].copy_from_slice(&invalid_count.to_le_bytes());
                    assert!(
                        matches!(load_map_scripts_from_chunky_with_templates(&map, &catalog), Err(GameLogicError::Configuration(_))),
                        "SidesList={sides}, {label}, count={invalid_count}",
                    );
                }
            }
        }
    }
    fn rebuild_file_toc(document: &mut ChunkyMap) {
        let body = document.bytes[document.body_offset..].to_vec();
        let mut bytes = b"CkMp".to_vec();
        bytes.extend_from_slice(&(document.toc.len() as i32).to_le_bytes());
        let mut rows: Vec<_> = document.toc.iter().collect();
        rows.sort_by_key(|(id, _)| **id);
        for (id, name) in rows {
            bytes.push(name.len() as u8);
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(&id.to_le_bytes());
        }
        document.body_offset = bytes.len();
        bytes.extend_from_slice(&body);
        document.bytes = bytes;
        let (toc, offset) = parse_chunk_toc(&document.bytes).unwrap();
        assert_eq!(toc, document.toc);
        assert_eq!(offset, document.body_offset);
    }
    #[test]
    fn absent_file_name_ids_rematch_the_cpp_empty_template_slots() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        for sides in [false, true] {
            let mut document = document(record, sides, 0);
            replace_packed_words(&mut document, 0x7fff_ee03, 0x7fff_ed03);
            // C++ getName misses return ""; unused templates also have that key.
            assert_eq!(
                read(&engine, &document),
                (
                    ConditionType::ObsoleteScript1,
                    ScriptActionType::NamedReceiveUpgrade,
                    ScriptActionType::NamedReceiveUpgrade
                )
            );
        }
    }
    #[test]
    fn signed_packed_ids_do_not_alias_positive_toc_ids() {
        let engine = crate::game_logic::detached_script_interpreter();
        let record = Record::valid(&engine);
        for sides in [false, true] {
            let mut document = document(record, sides, 0);
            // C++ Int >>8 gives a negative id; logical u32 >>8 would match these
            // positive aliases and incorrectly turn invalid records into live ones.
            document.toc.insert(
                0x0080_0010,
                NameKeyGenerator::key_to_name(record.condition_key).unwrap(),
            );
            document.toc.insert(
                0x0080_0020,
                NameKeyGenerator::key_to_name(record.action_key).unwrap(),
            );
            rebuild_file_toc(&mut document);
            replace_packed_words(&mut document, 0x8000_1003, 0x8000_2003);
            assert_eq!(
                read(&engine, &document),
                (
                    ConditionType::ObsoleteScript1,
                    ScriptActionType::NamedReceiveUpgrade,
                    ScriptActionType::NamedReceiveUpgrade
                )
            );
        }
    }
}
