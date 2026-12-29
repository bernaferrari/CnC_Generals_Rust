#[cfg(test)]
mod body_inheritance_tests {
    use super::super::*;
    #[test]
    fn inherited_initial_body_health_binds_before_receiving_construction() {
        let mut parser = IniParser::new();
        let body_source = "Object BodyParent\nBody = ActiveBody BodyTag\nMaxHealth = 260\nInitialHealth = 90\nEnd\nEnd\nChildObject BodyChild BodyParent\nEnd";
        parser
            .parse_ini_content(body_source, "inherited-body.ini")
            .unwrap();
        let parent = parser.get_definition("BodyParent").unwrap().clone();
        let child = parser.get_definition("BodyChild").unwrap().clone();
        let effective = WW3DAssetManager::merge_definition_inheritance(parent, child);
        let template = crate::game_logic::GameLogic::build_template_from_object_definition(
            "BodyChild",
            &effective,
            None,
        );
        assert_eq!(template.body.body_initial_health, Some(90.0));
        let mut world = crate::game_logic::GameLogic::new();
        world.definitions.templates.insert("BodyChild".into(), template);
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "inherited-body.ini".into(),
                    body_source.to_owned(),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world
            .create_object("BodyChild", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let owner = world.host_object(id).unwrap();
        assert_eq!(owner.active_body_ledger.health.current, 90.0);
        assert_eq!(owner.active_body_ledger.health.maximum, 260.0);
        assert_eq!(owner.active_body_ledger.initial_health, 90.0);
    }
}

#[cfg(test)]
mod client_module_inheritance_tests {
    use super::super::*;

    #[test]
    fn effective_client_modules_retain_parent_data_and_child_replacement_bodies() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nDraw = W3DModelDraw OldDraw\nDefaultConditionState\nModel = Parent\nEnd\nEnd\nClientUpdate = SwayClientUpdate SharedUpdate\nMaxAngle = 4\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate RetainedUpdate\nMaxAngle = 2\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nDraw = W3DModelDraw NewDraw\nDefaultConditionState\nModel = Child\nEnd\nEnd\nReplaceModule SharedUpdate\nClientUpdate = SwayClientUpdate ReplacedUpdate\nMaxAngle = 9\nEnd\nEnd\nEnd", "inherit-client.ini").unwrap();
        let parent = parser.get_definition("ParentClient").unwrap().clone();
        let child = parser.get_definition("ChildClient").unwrap().clone();
        let effective = WW3DAssetManager::merge_definition_inheritance(parent.clone(), child);
        assert_eq!(
            effective
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["RetainedUpdate", "NewDraw", "ReplacedUpdate"]
        );
        assert!(effective.client_modules[2].body.contains("MaxAngle = 9"));
        assert!(effective.client_modules[0].body.contains("MaxAngle = 2"));
        assert!(effective.client_modules[1].body.contains("Model = Child"));
        assert!(parent.client_modules[0].body.contains("Model = Parent"));
        assert!(parent.client_modules[1].body.contains("MaxAngle = 4"));
    }
    fn resolve(parent: &str, child: &str) -> ObjectDefinition {
        let mut parser = IniParser::new();
        parser.parse_ini_content(&format!("Object ParentClient\n{parent}\nEnd\nChildObject ChildClient ParentClient\n{child}\nEnd"), "client-policy.ini").unwrap();
        WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        )
    }

    #[test]
    fn copied_client_policy_observes_kindof_at_declaration_not_final_value() {
        let parent = "KindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nDust = D\nEnd\nEnd";
        let before = resolve(parent, "KindOf = STRUCTURE\nDraw = W3DModelDraw New\nEnd");
        let after = resolve(parent, "Draw = W3DModelDraw New\nEnd\nKindOf = STRUCTURE");
        assert_eq!(
            before
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["New"]
        );
        assert_eq!(
            after
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "New"]
        );
    }

    #[test]
    fn copied_client_policy_observes_trainability_and_preserves_inheritable_order() {
        let parent = "IsTrainable = No\nInheritableModule\nClientUpdate = SwayClientUpdate ModuleTag_DefaultAutoHealBehavior\nMaxAngle = 3\nEnd\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate AlwaysKept\nMaxAngle = 4\nEnd\nEnd";
        let before = resolve(
            parent,
            "IsTrainable = Yes\nClientUpdate = SwayClientUpdate New\nMaxAngle = 5\nEnd",
        );
        let after = resolve(
            parent,
            "ClientUpdate = SwayClientUpdate New\nMaxAngle = 5\nEnd\nIsTrainable = Yes",
        );
        assert_eq!(
            before
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["ModuleTag_DefaultAutoHealBehavior", "AlwaysKept", "New"]
        );
        assert_eq!(
            after
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["AlwaysKept", "New"]
        );
    }
    #[test]
    fn default_client_modules_use_copied_policy_and_incremental_kindof_context() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object DefaultThingTemplate\nKindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nClientUpdate = SwayClientUpdate DefaultUpdate\nMaxAngle = 2\nEnd\nEnd\nObject PlainClient\nKindOf = +STRUCTURE\nDraw = W3DModelDraw New\nEnd\nEnd", "default-client.ini").unwrap();
        let effective = WW3DAssetManager::merge_default_thing_template(
            parser
                .get_definition("DefaultThingTemplate")
                .unwrap()
                .clone(),
            parser.get_definition("PlainClient").unwrap().clone(),
        );
        assert_eq!(
            effective
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["DefaultUpdate", "New"]
        );
    }
    #[test]
    fn copied_client_clearing_depends_on_load_type_not_add_wrapper() {
        let parent = "ClientUpdate = SwayClientUpdate Copied\nMaxAngle = 2\nEnd";
        let normal = resolve(
            parent,
            "AddModule\nClientUpdate = SwayClientUpdate Added\nMaxAngle = 3\nEnd\nEnd",
        );
        assert_eq!(
            normal
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Added"]
        );
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(&format!("Object ParentClient\n{parent}\nEnd"), "parent.ini")
            .unwrap();
        parser.parse_ini_content_with_overrides("ChildObject ChildClient ParentClient\nAddModule\nClientUpdate = SwayClientUpdate Added\nMaxAngle = 3\nEnd\nEnd\nEnd", "override.ini", true).unwrap();
        let overridden = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        assert_eq!(
            overridden
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Copied", "Added"]
        );
    }
    #[test]
    fn grandchild_client_policy_inherits_resolved_incremental_kindof_mask() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nKindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nKindOf = +STRUCTURE\nEnd\nChildObject GrandchildClient ChildClient\nKindOf = -STRUCTURE\nDraw = W3DModelDraw New\nEnd\nEnd", "grandchild-client.ini").unwrap();
        let child = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        let grandchild = WW3DAssetManager::merge_definition_inheritance(
            child,
            parser.get_definition("GrandchildClient").unwrap().clone(),
        );
        assert_eq!(
            grandchild
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "New"]
        );
        let names = grandchild
            .client_module_parse_context
            .kind_of
            .to_string_list();
        assert!(names.iter().any(|name| name == "VEHICLE"));
        assert!(!names.iter().any(|name| name == "STRUCTURE"));
    }

    #[test]
    fn nested_wrapper_client_context_survives_child_and_create_override_replay() {
        use game_engine::common::thing::thing_template::ObjectIniFields;
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nAddModule\nKindOf = VEHICLE\nIsTrainable = Yes\nEnd\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate ModuleTag_DefaultAutoHealBehavior\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nDraw = W3DModelDraw New\nEnd\nClientUpdate = SwayClientUpdate Added\nEnd\nEnd", "nested-client-context.ini").unwrap();
        let mut child = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        assert_eq!(
            child
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "ModuleTag_DefaultAutoHealBehavior", "New", "Added"]
        );
        assert!(child.client_module_parse_context.trainable);
        let (properties, _) =
            ObjectIniFields::capture_body(&["AddModule", "KindOf = +STRUCTURE", "End", "End"], 0);
        child.apply_create_override_properties(&properties);
        let names = child.client_module_parse_context.kind_of.to_string_list();
        assert!(names.iter().any(|name| name == "VEHICLE"));
        assert!(names.iter().any(|name| name == "STRUCTURE"));
        assert!(child.client_module_parse_context.trainable);
    }
}

#[cfg(test)]
mod captured_source_lineage_tests {
    use super::super::*;

    #[test]
    fn resolved_source_keeps_default_parent_child_and_override_as_separate_operations() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object DefaultThingTemplate\nBody = InactiveBody DefaultBody\nEnd\nEnd\nObject Parent\nDraw = W3DModelDraw ParentDraw\nEnd\nEnd\nChildObject Child Parent\nClientUpdate = SwayClientUpdate ChildUpdate\nEnd\nEnd", "lineage.ini").unwrap();
        let default = parser
            .get_definition("DefaultThingTemplate")
            .unwrap()
            .clone();
        let parent = WW3DAssetManager::merge_default_thing_template(
            default,
            parser.get_definition("Parent").unwrap().clone(),
        );
        let child = WW3DAssetManager::merge_definition_inheritance(
            parent,
            parser.get_definition("Child").unwrap().clone(),
        );
        let history = child.source_declarations.as_ref().unwrap();
        assert_eq!(
            history
                .iter()
                .map(|source| source.name.as_str())
                .collect::<Vec<_>>(),
            ["DefaultThingTemplate", "Parent", "Child"]
        );
        assert_eq!(
            history[2].kind,
            crate::assets::ini_parser::CapturedObjectKind::ChildObject
        );
        assert_eq!(
            parser
                .get_definition("Child")
                .unwrap()
                .source_declarations
                .as_ref()
                .unwrap()
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod strict_receiving_source_tests {
    use super::super::*;
    use game_engine::common::thing::module_factory::ModuleFactory;
    use game_engine::common::thing::thing_template::ObjectIniFields;

    fn catalog() -> ModuleFactory {
        let mut factory = ModuleFactory::new();
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)
            .unwrap();
        game_client::drawable::register_native_client_update_modules(&mut factory).unwrap();
        factory
    }

    fn parse(name: &str, body: &str) -> ObjectDefinition {
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(
                &format!("Object {name}\n{body}\nEnd"),
                "strict-receiving.ini",
            )
            .unwrap();
        parser.get_definition(name).unwrap().clone()
    }

    #[test]
    fn strict_receiving_source_preserves_native_ini_error_and_source_context() {
        use game_engine::common::ini::INIError;
        use game_engine::common::thing::module_factory::ReceivingModuleError;

        let bad = parse("Receiving", "ClientUpdate = SwayClientUpdate ClientTag\nUnknownField = 7\nEnd");
        let error = match bad.validate_receiving_module_source(&catalog()) {
            Err(error) => error,
            Ok(_) => panic!("unknown native module field must be rejected"),
        };
        assert!(error.to_string().contains("strict-receiving.ini:1 Object Receiving"));
        let mut cause = &error;
        while let ReceivingModuleError::Context(_, inner) = cause {
            cause = inner;
        }
        assert_eq!(*cause, ReceivingModuleError::Ini(INIError::UnknownToken));
    }

    #[test]
    fn strict_receiving_source_uses_actual_typed_catalog_and_leaves_same_name_worlds_untouched() {
        let valid_body = "Body = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nClientUpdate = SwayClientUpdate ClientTag\nEnd";
        let valid = parse("Receiving", valid_body);
        let factory = catalog();
        let candidate = valid.validate_receiving_module_source(&factory).unwrap();
        let summary = candidate.summary();
        assert_eq!(summary.name, "Receiving");
        assert_eq!(summary.behavior.len(), 1);
        assert_eq!(summary.client_update.len(), 1);
        let mut world = crate::game_logic::GameLogic::new();
        world.definitions.templates.insert(
            "Receiving".into(),
            crate::game_logic::GameLogic::build_template_from_object_definition(
                "Receiving",
                &valid,
                None,
            ),
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "strict-receiving.ini".into(),
                    format!("Object Receiving\n{valid_body}\nEnd"),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world
            .create_object("Receiving", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let previous = world.host_object(id).unwrap().clone();
        let peer_body = "Body = ActiveBody PeerBody\nMaxHealth = 90\nInitialHealth = 70\nEnd\nClientUpdate = SwayClientUpdate PeerTag\nEnd";
        let peer_definition = parse("Receiving", peer_body);
        let mut peer = crate::game_logic::GameLogic::new();
        peer.definitions.templates.insert(
            "Receiving".into(),
            crate::game_logic::GameLogic::build_template_from_object_definition(
                "Receiving",
                &peer_definition,
                None,
            ),
        );
        peer.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "strict-receiving.ini".into(),
                format!("Object Receiving\n{peer_body}\nEnd"),
            )])
            .unwrap(),
        )
        .unwrap();
        let peer_id = peer
            .create_object("Receiving", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        for malformed in [
            "Body = ActiveBody Shared\nMaxHealth = 40\nEnd\nDraw = W3DModelDraw Shared\nEnd",
            "ClientUpdate = SwayClientUpdate ClientTag\nUnknownField = 7\nEnd",
            "Draw = MissingNativeClass DrawTag\nEnd",
        ] {
            let bad = parse("Receiving", malformed);
            assert!(bad.validate_receiving_module_source(&factory).is_err());
            assert_eq!(world.host_objects().registered_len(), 1);
            assert_eq!(
                world.host_object(id).unwrap().active_body_ledger.health.current,
                previous.active_body_ledger.health.current
            );
            assert_eq!(
                world.host_object(id).unwrap().display.visual_object_generation,
                previous.display.visual_object_generation
            );
        }
        assert_eq!(peer.host_object(peer_id).unwrap().active_body_ledger.health.current, 70.0);
        assert_eq!(peer.host_object(peer_id).unwrap().active_body_ledger.health.maximum, 90.0);
        assert_eq!(
            valid
                .validate_receiving_module_source(&factory)
                .unwrap()
                .summary()
                .client_update
                .len(),
            1
        );
        assert!(
            parse("Receiving", "ClientUpdate = SwayClientUpdate PeerTag\nEnd")
                .validate_receiving_module_source(&catalog())
                .is_ok()
        );
    }

    #[test]
    fn strict_receiving_source_replays_parent_then_exact_override_and_rejects_reskin_grammar() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object Parent\nBody = ActiveBody BodyTag\nMaxHealth = 40\nEnd\nClientUpdate = SwayClientUpdate Original\nEnd\nEnd\nChildObject Child Parent\nAddModule\nDraw = W3DDefaultDraw DrawTag\nEnd\nEnd\nEnd\nObjectReskin Bad Parent\nClientUpdate = SwayClientUpdate Forbidden\nEnd\nEnd", "strict-lineage.ini").unwrap();
        let parent = parser.get_definition("Parent").unwrap().clone();
        let mut child = WW3DAssetManager::merge_definition_inheritance(
            parent.clone(),
            parser.get_definition("Child").unwrap().clone(),
        );
        let lines = [
            "RemoveModule Original",
            "AddModule",
            "ClientUpdate = SwayClientUpdate Replacement",
            "End",
            "End",
            "End",
        ];
        let (properties, _) = ObjectIniFields::capture_body(&lines, 0);
        child.apply_create_override_properties(&properties);
        let summary = child
            .validate_receiving_module_source(&catalog())
            .unwrap()
            .summary();
        assert_eq!(summary.name, "Child");
        assert_eq!(summary.draw.len(), 1);
        assert_eq!(summary.client_update.len(), 1);
        assert_eq!(summary.client_update[0].module_tag.as_str(), "Replacement");
        let bad = WW3DAssetManager::merge_definition_inheritance(
            parent,
            parser.get_definition("Bad").unwrap().clone(),
        );
        assert!(bad.validate_receiving_module_source(&catalog()).is_err());
        assert!(
            ObjectDefinition::new("Uncaptured".into())
                .validate_receiving_module_source(&catalog())
                .is_err()
        );
    }
}
