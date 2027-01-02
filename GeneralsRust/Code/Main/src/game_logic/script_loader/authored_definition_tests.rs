// Actual map decoder routes using ordinary, unmodified ScriptEngine definitions.
mod authored_definition_tests {
    use super::*;
    use game_engine::common::system::DataChunkOutput;
    use crate::game_logic::ScriptInterpreter;

    fn document(
        condition: ConditionType,
        condition_name: &str,
        parameters: &[Parameter],
        action: ScriptActionType,
        action_name: &str,
        sides: bool,
    ) -> ChunkyMap {
        let mut out = DataChunkOutput::new();
        if sides {
            out.open_data_chunk("SidesList", 2);
            out.write_int(0);
            out.write_int(0);
        }
        out.open_data_chunk("PlayerScriptsList", 1);
        out.open_data_chunk("ScriptList", 1);
        out.open_data_chunk("Script", 2);
        for text in ["authored-keys", "", "", ""] {
            out.write_ascii_string(text);
        }
        for flag in [1, 0, 1, 1, 1, 0] {
            out.write_byte(flag);
        }
        out.write_int(0);
        out.open_data_chunk("OrCondition", 1);
        out.open_data_chunk("Condition", 4);
        out.write_int(condition as i32);
        out.write_name_key(NameKeyGenerator::name_to_key(condition_name));
        out.write_int(parameters.len() as i32);
        for parameter in parameters {
            out.write_int(parameter.param_type as i32);
            out.write_int(parameter.int_value);
            out.write_real(parameter.real_value);
            out.write_ascii_string(&parameter.string_value);
        }
        out.close_data_chunk();
        out.close_data_chunk();
        for label in ["ScriptAction", "ScriptActionFalse"] {
            out.open_data_chunk(label, 2);
            out.write_int(action as i32);
            out.write_name_key(NameKeyGenerator::name_to_key(action_name));
            out.write_int(0);
            out.close_data_chunk();
        }
        for _ in 0..3 {
            out.close_data_chunk();
        }
        if sides {
            out.close_data_chunk();
        }
        let bytes = out.into_ckmp_bytes();
        let (toc, body_offset) = parse_chunk_toc(&bytes).unwrap();
        ChunkyMap {
            source: PathBuf::from("cpp-authored-keys.map"),
            bytes,
            toc,
            body_offset,
        }
    }

    fn read(engine: &ScriptInterpreter, document: &ChunkyMap) -> Box<Script> {
        // The ordinary Main initializer calls this bound production entry point.
        // No test/global slot lock or scoped engine publication is needed.
        let catalog = engine.template_lookup();
        let mut result = load_map_scripts_from_chunky_with_templates(document, &catalog)
            .unwrap()
            .unwrap();
        assert_eq!(result.total_scripts, 1);
        assert_eq!(result.script_lists.len(), 1);
        result.script_lists.remove(0).first_script.take().unwrap()
    }

    fn check_condition(name: &str, expected: ConditionType, opponent: bool) {
        let mut engine = crate::game_logic::detached_script_interpreter();
        // Ordinary reset keeps the authored definitions; it must not invent names.
        engine.reset();
        let mut parameters = vec![
            Parameter::with_string(ParameterType::Side, "PlyrAmerica".into()),
            Parameter::with_int(ParameterType::Int, 9),
        ];
        if opponent {
            parameters.push(Parameter::with_string(
                ParameterType::Side,
                "PlyrChina".into(),
            ));
        }
        for sides in [false, true] {
            let script = read(
                &engine,
                &document(
                    ConditionType::ConditionFalse,
                    name,
                    &parameters,
                    ScriptActionType::NoOp,
                    "VICTORY",
                    sides,
                ),
            );
            let condition = script.condition.unwrap().first_and.unwrap();
            assert_eq!(condition.condition_type, expected, "SidesList={sides}");
            assert_eq!(condition.num_parms, parameters.len());
            for (actual, expected) in condition.parameters.iter().flatten().zip(&parameters) {
                assert_eq!(actual.param_type, expected.param_type);
                assert_eq!(actual.int_value, expected.int_value);
                assert_eq!(actual.string_value, expected.string_value);
            }
            assert_eq!(
                script.action.unwrap().action_type,
                ScriptActionType::Victory
            );
            assert_eq!(
                script.action_false.unwrap().action_type,
                ScriptActionType::Victory
            );
        }
    }

    #[test]
    fn both_routes_restore_legacy_parameters() {
        use generals_sim::object::ObjectStatusMaskType;

        let engine = crate::game_logic::detached_script_interpreter();
        for sides in [false, true] {
            let script = read(
                &engine,
                &document(
                    ConditionType::UnitHasObjectStatus,
                    "UNIT_HAS_OBJECT_STATUS",
                    &[
                        Parameter::with_string(ParameterType::Unit, "hero".into()),
                        Parameter::with_string(
                            ParameterType::ObjectStatus,
                            "UNDER_CONSTRUCTION".into(),
                        ),
                    ],
                    ScriptActionType::MapRevealAll,
                    "MAP_REVEAL_ALL",
                    sides,
                ),
            );
            let condition = script.condition.unwrap().first_and.unwrap();
            assert_eq!(condition.condition_type, ConditionType::UnitHasObjectStatus);
            assert_eq!(
                condition.parameters[1].as_ref().unwrap().get_object_status(),
                ObjectStatusMaskType::UNDER_CONSTRUCTION,
                "SidesList={sides}"
            );
            for action in [script.action.unwrap(), script.action_false.unwrap()] {
                assert_eq!(action.action_type, ScriptActionType::MapRevealAll);
                assert_eq!(action.num_parms, 1);
                assert_eq!(action.parameters[0].as_ref().unwrap().param_type, ParameterType::Side);
            }
        }
    }

    fn flag_document(sides: bool) -> ChunkyMap {
        let mut out = DataChunkOutput::new();
        if sides {
            out.open_data_chunk("SidesList", 2);
            out.write_int(0);
            out.write_int(0);
        }
        out.open_data_chunk("PlayerScriptsList", 1);
        out.open_data_chunk("ScriptList", 1);
        out.open_data_chunk("Script", 2);
        for text in ["isolation", "", "", ""] {
            out.write_ascii_string(text);
        }
        for flag in [1, 0, 1, 1, 1, 0] {
            out.write_byte(flag);
        }
        out.write_int(0);
        out.open_data_chunk("ScriptAction", 2);
        // Stale ordinal forces the C++ name-key rematch.
        out.write_int(ScriptActionType::NoOp as i32);
        out.write_name_key(NameKeyGenerator::name_to_key("SET_FLAG"));
        out.write_int(2);
        for parameter in [
            Parameter::with_string(ParameterType::Flag, "same-flag".into()),
            Parameter::with_int(ParameterType::Boolean, 1),
        ] {
            out.write_int(parameter.param_type as i32);
            out.write_int(parameter.int_value);
            out.write_real(parameter.real_value);
            out.write_ascii_string(&parameter.string_value);
        }
        out.close_data_chunk();
        out.open_data_chunk("ScriptActionFalse", 2);
        out.write_int(ScriptActionType::Victory as i32);
        out.write_name_key(NameKeyGenerator::name_to_key("UNREGISTERED_SESSION_ACTION"));
        out.write_int(0);
        out.close_data_chunk();
        for _ in 0..3 {
            out.close_data_chunk();
        }
        if sides {
            out.close_data_chunk();
        }
        let bytes = out.into_ckmp_bytes();
        let (toc, body_offset) = parse_chunk_toc(&bytes).unwrap();
        ChunkyMap { source: PathBuf::from("flag-isolation.map"), bytes, toc, body_offset }
    }

    #[test]
    fn receiving_catalogs_decode_and_execute_across_threads_and_reset() {
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};
        let first = new_world_services();
        let second = new_world_services();
        {
            let mut names = second.common().name_key_namespace.lock().unwrap();
            for i in 0..1000 {
                names.name_to_key(&format!("other-session-{i}"));
            }
        }
        let mut a = crate::game_logic::new_script_interpreter(first.common());
        let mut b = crate::game_logic::new_script_interpreter(second.common());
        let a_key = a.templates().actions().get(ScriptActionType::SetFlag as usize).cloned().unwrap().base.internal_name_key;
        let b_key = b.templates().actions().get(ScriptActionType::SetFlag as usize).cloned().unwrap().base.internal_name_key;
        assert_ne!(a_key, b_key);
        let documents = with_world_services(&first, || [flag_document(false), flag_document(true)]);
        assert!(second.common().name_key_namespace.lock().unwrap()
            .key_for_name("UNREGISTERED_SESSION_ACTION").is_none());

        fn run(engine: &mut ScriptInterpreter, world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>, documents: &[ChunkyMap]) {
            let catalog = engine.template_lookup();
            for document in documents {
                let mut names = world.common().name_key_namespace.lock().unwrap();
                let world = world.clone();
                let mut loaded = load_map_scripts_from_chunky_with_catalog(
                    document, catalog.clone(), &mut names, move || world.allocate_script_group(),
                )
                    .unwrap().unwrap();
                assert!(names.key_for_name("UNREGISTERED_SESSION_ACTION").is_some());
                drop(names);
                let action = loaded.script_lists.remove(0).first_script.take().unwrap().action.unwrap();
                assert_eq!(action.action_type, ScriptActionType::SetFlag);
                crate::game_logic::GameLogic::new().execute_checked_factory_actions_for_test(engine, &action).unwrap();
                assert!(engine.frame().variables.flag("same-flag").unwrap().value);
                engine.reset();
                assert!(!engine.frame().variables.flag("same-flag").is_some_and(|flag| flag.value));
            }
        }
        run(&mut a, &first, &documents);
        std::thread::scope(|scope| {
            scope.spawn(|| run(&mut b, &second, &documents)).join().unwrap();
        });
        assert!(second.common().name_key_namespace.lock().unwrap()
            .key_for_name("UNREGISTERED_SESSION_ACTION").is_some());
        run(&mut a, &first, &documents);
    }

    #[test]
    fn both_routes_resolve_cpp_n_or_fewer_buildings() {
        check_condition(
            "PLAYER_HAS_N_OR_FEWER_BUILDINGS",
            ConditionType::PlayerHasNOrFewerBuildings,
            false,
        );
    }
    #[test]
    fn both_routes_resolve_cpp_n_or_fewer_faction_buildings() {
        check_condition(
            "PLAYER_HAS_N_OR_FEWER_FACTION_BUILDINGS",
            ConditionType::PlayerHasNOrFewerFactionBuildings,
            false,
        );
    }
    #[test]
    fn both_routes_resolve_cpp_destroyed_n_buildings() {
        check_condition(
            "PLAYER_DESTROYED_N_BUILDINGS_PLAYER",
            ConditionType::PlayerDestroyedNBuildingsPlayer,
            true,
        );
    }
    #[test]
    fn both_routes_reject_a_name_cpp_never_authored() {
        let engine = crate::game_logic::detached_script_interpreter();
        for sides in [false, true] {
            let script = read(
                &engine,
                &document(
                    ConditionType::ConditionTrue,
                    "CONDITION_TRUE",
                    &[],
                    ScriptActionType::NamedReceiveUpgrade,
                    "NAMED_RECEIVE_UPGRADE",
                    sides,
                ),
            );
            assert_eq!(script.action.unwrap().action_type, ScriptActionType::NoOp);
            assert_eq!(
                script.action_false.unwrap().action_type,
                ScriptActionType::NoOp
            );
        }
    }
    #[test]
    fn empty_names_preserve_stored_slots_then_rematch_first_empty_slot() {
        let engine = crate::game_logic::detached_script_interpreter();
        for sides in [false, true] {
            for (stored, expected) in [
                (
                    ConditionType::ObsoleteScript2,
                    ConditionType::ObsoleteScript2,
                ),
                (
                    ConditionType::ConditionFalse,
                    ConditionType::ObsoleteScript1,
                ),
            ] {
                let script = read(
                    &engine,
                    &document(
                        stored,
                        "",
                        &[],
                        ScriptActionType::NamedReceiveUpgrade,
                        "",
                        sides,
                    ),
                );
                assert_eq!(
                    script.condition.unwrap().first_and.unwrap().condition_type,
                    expected
                );
                assert_eq!(
                    script.action.unwrap().action_type,
                    ScriptActionType::NamedReceiveUpgrade
                );
                assert_eq!(
                    script.action_false.unwrap().action_type,
                    ScriptActionType::NamedReceiveUpgrade
                );
            }
        }
    }
}
