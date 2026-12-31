use super::*;
use crate::game_logic::{KindOf, ThingTemplate};

#[test]
fn ambient_sound_objects_are_not_w3d_model_keys() {
    assert!(drawable_w3d_model_key(None, "Amb_DesertVillageDayBirds").is_empty());
    assert!(drawable_w3d_model_key(None, "amb_WinterNatureCrows").is_empty());
    assert_eq!(drawable_w3d_model_key(None, "AVHummer"), "AVHummer");
}

#[test]
fn failed_model_resolution_warns_once_and_probes_filesystem_once() {
    // Unique key: nothing else in the suite resolves or probes it.
    let key = "zzz_spam_dedup_probe_model";
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let first = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
    assert!(
        matches!(first, MeshResolveResult::Missing { .. }),
        "absent residual key must stay fail-closed missing"
    );
    assert_eq!(
        resolver.mesh_resolve.missing_assets.missing_w3d_warn_count(key),
        1,
        "first failed resolution emits exactly one MISSING_ASSET warn"
    );

    // The next frame re-resolves the same missing key: warning/cache
    // behavior remains fail-closed and does not repeat the warning.
    let second = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
    assert!(matches!(second, MeshResolveResult::Missing { .. }));
    assert!(resolver.miss_cached(key));
    assert_eq!(resolver.miss_probe_count(key), 1);
    assert_eq!(
        resolver.mesh_resolve.missing_assets.missing_w3d_warn_count(key),
        1,
        "repeat resolution must not warn again"
    );
}

#[test]
fn empty_model_key_keeps_failing_without_uncached_probe_spam() {
    let key = "";
    let mut resolver = super::super::resolver::LiveAssetResolver::default();
    for _ in 0..2 {
        let result = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
        assert!(matches!(result, MeshResolveResult::Missing { .. }));
    }
    assert_eq!(find_filesystem_w3d_with_resolver(key, &mut resolver), None);
}

#[test]
fn usa_ranger_template_resolves_non_empty_model_key() {
    let mut t = ThingTemplate::new("USA_Ranger");
    t.add_kind_of(KindOf::Infantry);
    t.set_model("airanger_s");
    let key = model_key_from_template(None, &t);
    assert!(!key.is_empty(), "USA_Ranger model key must be non-empty");
    assert_eq!(key.to_ascii_lowercase(), "airanger_s");
}

#[test]
fn reused_template_model_key_tracks_new_content_without_stale_suffix() {
    let mut template = ThingTemplate::new("ObserverModelFixture");
    let mut key = String::with_capacity(64);
    template.set_model("models/avhumveeturret.w3d");
    let storage = key.as_ptr();
    update_model_key_from_template(&mut key, None, &template);
    assert_eq!(key, "avhumveeturret");
    template.set_model("USA_Ranger");
    update_model_key_from_template(&mut key, None, &template);
    assert_eq!(key, "airngr_skn");
    assert_eq!(key.as_ptr(), storage);
    assert_eq!(drawable_w3d_model_key(None, "ééświat.W3D"), "ééświat");
    assert_eq!(drawable_w3d_model_key(None, "abcé.w3d"), "abcé");
    assert!(drawable_w3d_model_key(None, "AMB_sound").is_empty());
}

#[test]
fn airanger_alias_maps_to_authored_ranger_skin() {
    assert_eq!(
        remap_model_key_alias("airanger").to_ascii_lowercase(),
        "airngr_skn"
    );
    assert_eq!(
        remap_model_key_alias("USA_Ranger").to_ascii_lowercase(),
        "airngr_skn"
    );
    assert_eq!(
        remap_model_key_alias("AmericaInfantryRanger").to_ascii_lowercase(),
        "airngr_skn"
    );
}

#[test]
fn common_units_have_non_empty_model_keys() {
    for (template, key) in common_unit_model_keys() {
        assert!(!key.is_empty(), "{template} key empty");
        assert!(common_unit_has_model_key(template));
        assert_eq!(expected_model_key_for_unit(template), Some(*key));
    }
}

#[test]
fn presentation_model_key_prefers_explicit_over_template() {
    let key = model_key_from_presentation(None, Some("avhummer"), "USA_Humvee");
    assert_eq!(key.to_ascii_lowercase(), "avhummer");
    let key2 = model_key_from_presentation(None, None, "USA_Ranger");
    assert_eq!(key2.to_ascii_lowercase(), "airngr_skn");
}

#[test]
fn tree_spruce03_lookup_uses_reskin_modelname() {
    assert_eq!(
        drawable_w3d_model_key(None, "TreeSpruce03").to_ascii_lowercase(),
        "ptxpine03",
        "C++ W3DTreeDraw loads NatureProp ModelName PTXPine03, not TreeSpruce03.w3d"
    );
    assert_eq!(
        model_key_from_presentation(None, Some("TreeSpruce03"), "TreeSpruce03").to_ascii_lowercase(),
        "ptxpine03"
    );
    let mut t = ThingTemplate::new("TreeSpruce03");
    t.set_model("PTXPine03");
    assert_eq!(
        model_key_from_template(None, &t).to_ascii_lowercase(),
        "ptxpine03"
    );
    let unnamed = ThingTemplate::new("TreeSpruce03");
    assert_eq!(
        model_key_from_template(None, &unnamed).to_ascii_lowercase(),
        "ptxpine03",
        "object-name fallback must still remap through ModelName"
    );
}

#[test]
fn missing_reskin_mesh_skips_without_invented_geometry() {
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let result = resolve_mesh_for_model_key_with_resolver("PTXPine03", false, &mut resolver);
    match &result {
        MeshResolveResult::Loaded { .. } => {}
        MeshResolveResult::Missing { requested_key, .. } => {
            assert_eq!(requested_key.to_ascii_lowercase(), "ptxpine03");
        }
        MeshResolveResult::Placeholder { .. } => {
            panic!("must not invent placeholder geometry for a missing base-Generals mesh")
        }
    }
    assert!(!result.is_placeholder());
}

#[test]
fn placeholder_mesh_has_geometry_and_honesty() {
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let before = resolver.mesh_resolve.honesty();
    let result = resolve_mesh_for_model_key_with_resolver(
        "__no_such_unit_mesh_xyz__",
        true,
        &mut resolver,
    );
    assert!(result.is_placeholder(), "expected placeholder for missing");
    assert!(result.mesh_count() > 0, "placeholder must have mesh tris");
    let model = result.model().unwrap();
    assert_eq!(model.name, PLACEHOLDER_MODEL_KEY);
    assert_eq!(model.bounding_box_min, glam::Vec3::splat(-5.0));
    assert_eq!(model.bounding_box_max, glam::Vec3::splat(5.0));
    assert_eq!(model.meshes.len(), 1);
    assert!(model.texture_dependencies().next().is_none());
    let after = resolver.mesh_resolve.honesty();
    assert!(
        after.placeholder > before.placeholder,
        "placeholder must flip honesty counter"
    );
    assert!(
        after.missing > before.missing,
        "missing note must also count"
    );
    let keys = recent_placeholder_model_keys(&resolver.mesh_resolve);
    assert!(
        keys.iter()
            .any(|k| k.to_ascii_lowercase().contains("no_such_unit")),
        "placeholder key list must record requested model: {keys:?}"
    );
}

#[test]
fn missing_without_placeholder_is_honest_missing() {
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let before = resolver.mesh_resolve.honesty();
    let result = resolve_mesh_for_model_key_with_resolver(
        "__definitely_missing_mesh__",
        false,
        &mut resolver,
    );
    assert!(result.is_missing());
    assert!(result.model().is_none());
    let after = resolver.mesh_resolve.honesty();
    assert!(
        after.missing > before.missing,
        "missing path must increment honesty"
    );
    // Placeholder counter may race with parallel tests; outcome itself must not
    // be a placeholder when use_placeholder=false.
    assert!(!result.is_placeholder());
}

#[test]
fn usa_ranger_loads_mesh_when_assets_present_or_skips() {
    let key = "airanger_s";
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let before = resolver.mesh_resolve.honesty();
    if !mesh_asset_available(key, &mut resolver) {
        // Graceful skip when ZH extract / sample W3D not on disk.
        eprintln!("skip: airanger_s W3D not available in workspace");
        let result = resolve_mesh_for_model_key_with_resolver(key, true, &mut resolver);
        assert!(
            result.is_placeholder() || result.is_missing(),
            "without assets, resolve must not invent a loaded retail mesh"
        );
        return;
    }

    let result = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
    assert!(
        result.is_loaded(),
        "airanger_s must load when assets present: {:?}",
        result.model_key()
    );
    assert!(
        result.mesh_count() > 0,
        "loaded USA Ranger mesh must have geometry"
    );
    let after = resolver.mesh_resolve.honesty();
    assert!(
        after.loaded > before.loaded,
        "loaded honesty must increment when assets present"
    );
    if let MeshResolveResult::Loaded {
        source_path: Some(path),
        ..
    } = &result
    {
        assert!(
            path.is_file(),
            "source path should exist: {}",
            path.display()
        );
    }
}

#[test]
fn template_resolve_path_matches_presentation_key() {
    let mut t = ThingTemplate::new("USA_Ranger");
    t.set_model("airanger"); // legacy alias
    let from_template = model_key_from_template(None, &t);
    let from_pres = model_key_from_presentation(None, Some("airanger"), "USA_Ranger");
    assert_eq!(from_template.to_ascii_lowercase(), "airngr_skn");
    assert_eq!(from_pres.to_ascii_lowercase(), "airngr_skn");
}

#[test]
fn load_model_from_bytes_rejects_empty() {
    let loader = W3DLoader::new();
    assert!(loader.load_model_from_bytes(&[], "empty").is_err());
}

#[test]
fn expanded_common_unit_table_covers_top_zh_host_units() {
    // Wave 53 residual: top ZH host units from units.rs must map.
    // Wave 75 residual: air / hero / defense / ZH host units.
    let required = [
        "USA_Ranger",
        "USA_Humvee",
        "USA_Crusader",
        "USA_Paladin",
        "USA_Tomahawk",
        "USA_MissileDefender",
        "USA_Raptor",
        "USA_Comanche",
        "USA_Chinook",
        "USA_ColonelBurton",
        "USA_Pathfinder",
        "USA_SpectreGunship",
        "USA_Patriot",
        "China_Soldier",
        "China_BattleTank",
        "China_DragonTank",
        "China_GattlingTank",
        "China_OverlordTank",
        "China_MiG",
        "China_Helix",
        "China_InfernoCannon",
        "GLA_Soldier",
        "GLA_Technical",
        "GLA_Scorpion",
        "GLA_MarauderTank",
        "GLA_ScudLauncher",
        "GLA_BombTruck",
        "GLA_RocketBuggy",
        "GLA_JarmenKell",
        "GLA_StingerSite",
    ];
    assert!(
        common_unit_model_keys().len() >= required.len(),
        "common unit table too small: {}",
        common_unit_model_keys().len()
    );
    for name in required {
        assert!(
            common_unit_has_model_key(name),
            "missing common unit model key residual: {name}"
        );
        let key = expected_model_key_for_unit(name).expect("key");
        assert!(!key.is_empty(), "{name} empty key");
    }
}

#[test]
fn w3d_path_search_residual_honesty_constants() {
    assert!(honesty_w3d_path_search_roots_ok());
    assert!(
        W3D_SEARCH_ROOT_RESIDUALS
            .iter()
            .any(|p| p.contains("W3DZH/Art/W3D"))
    );
    assert!(
        W3D_SEARCH_ROOT_RESIDUALS
            .iter()
            .any(|p| p.contains("W3DEnglishZH"))
    );
    let candidates = filesystem_w3d_candidates("airanger_s");
    assert!(
        candidates.iter().any(|p| {
            let s = p.to_string_lossy();
            s.contains("W3DZH") || s.contains("Art/W3D") || s.contains("w3d_to_gltf")
        }),
        "filesystem candidates must include residual W3D search roots"
    );
    // Wave 75: retail basename residual must appear in candidate filenames.
    assert!(
        candidates.iter().any(|p| {
            let s = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            s.eq_ignore_ascii_case("AIRanger_S.W3D") || s.eq_ignore_ascii_case("AIRanger_S.w3d")
        }),
        "candidates must include AIRanger_S retail basename residual"
    );
}

#[test]
fn retail_basename_residual_map_wave75() {
    assert!(honesty_retail_basename_residual_ok());
    assert_eq!(
        retail_w3d_basename_for_key("airanger_s").to_ascii_lowercase(),
        "airanger_s"
    );
    assert!(
        retail_w3d_basename_for_key("airanger_s").contains('R')
            || retail_w3d_basename_for_key("airanger_s") == "AIRanger_S"
    );
    assert_eq!(
        remap_model_key_alias("USA_Raptor").to_ascii_lowercase(),
        "avraptor"
    );
    assert_eq!(
        remap_model_key_alias("AmericaPatriotBattery").to_ascii_lowercase(),
        "abpatriot"
    );
}

#[test]
fn placeholder_key_ring_buffer_residual() {
    // This one fixture resets the actual process counters/ring. Run its
    // complete original assertions in a child so parallel honesty readers
    // cannot observe their counters being reset by another test.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "placeholder_key_ring_buffer_residual",
        || {
            assert!(honesty_placeholder_key_ring_ok());
            // Fill beyond capacity → ring drops oldest.
            let mut resolver = super::super::resolver::LiveAssetResolver::new(
                super::super::resolver::default_asset_roots(),
            );
            resolver.mesh_resolve.reset();
            for i in 0..(PLACEHOLDER_KEY_RING_CAPACITY + 4) {
                let key = format!("__ring_placeholder_{i}__");
                let _ = resolve_mesh_for_model_key_with_resolver(&key, true, &mut resolver);
            }
            let keys = recent_placeholder_model_keys(&resolver.mesh_resolve);
            assert!(
                keys.len() <= PLACEHOLDER_KEY_RING_CAPACITY,
                "ring must cap at {PLACEHOLDER_KEY_RING_CAPACITY}, got {}",
                keys.len()
            );
            // Newest keys retained.
            assert!(
                keys.iter()
                    .any(|k| k.contains(&format!("{}", PLACEHOLDER_KEY_RING_CAPACITY + 3))),
                "newest key must remain in ring: {keys:?}"
            );
            // Oldest dropped.
            assert!(
                !keys
                    .iter()
                    .any(|k| k.ends_with("_0__") && k.contains("ring_placeholder_0")),
                "oldest key should be dropped from ring: {keys:?}"
            );
        },
    );
}

#[test]
fn mesh_scale_residual_defaults_to_one() {
    assert!(honesty_mesh_scale_residual_ok());
    let mut t = ThingTemplate::new("USA_Ranger");
    t.set_model("airanger_s");
    assert!((mesh_scale_from_template(&t) - 1.0).abs() < 0.001);
    assert!((mesh_scale_for_unit("China_BattleTank") - DEFAULT_MESH_SCALE).abs() < 0.001);
    // Wave 75: common ZH combat units scale residual 1.0.
    for name in [
        "USA_Humvee",
        "USA_Raptor",
        "China_OverlordTank",
        "GLA_ScudLauncher",
    ] {
        assert!(
            (mesh_scale_for_unit(name) - 1.0).abs() < 0.001,
            "{name} combat scale residual must be 1.0"
        );
    }
    // Known non-default CINE residual peel.
    assert!((mesh_scale_for_unit("CINE_AmericaInfantryRanger") - 0.66).abs() < 0.001);
    assert!((mesh_scale_for_unit("CINE_GLAInfantryRebel") - 0.8).abs() < 0.001);
}

#[test]
fn mesh_asset_residual_pack_honesty_wave75() {
    assert!(honesty_mesh_asset_residual_ok());
    assert!(common_unit_model_keys().len() >= 30);
    assert!(honesty_retail_basename_residual_ok());
    assert!(honesty_mesh_scale_residual_ok());
    assert!(honesty_w3d_path_search_roots_ok());
}

#[test]
fn body_damage_model_key_residual() {
    assert!(honesty_body_damage_model_key_residual_ok());
    assert_eq!(
        model_key_with_body_damage("avhummer", 1, false).to_ascii_lowercase(),
        "avhummerd"
    );
    for key in ["AVHummerD", "Tank_RD", "Tree_DiE", "House_RUBBLE", "Å"] {
        assert_eq!(
            model_key_with_body_damage(key, 3, true),
            remap_model_key_alias(key)
        );
    }
    // Unknown base stays pristine (fail-closed).
    assert_eq!(
        model_key_with_body_damage("missingunitxyz", 2, false),
        remap_model_key_alias("missingunitxyz")
    );
}

#[test]
fn projectile_object_model_key_residual() {
    assert!(honesty_projectile_object_model_key_residual_ok());
    assert_eq!(
        model_key_from_projectile_object("JetMissile").to_ascii_lowercase(),
        "pmjetmissile"
    );
}

#[test]
fn faction_building_templates_remap_to_non_empty_w3d_keys() {
    let required = [
        ("AmericaCommandCenter", "abbtcmdhq"),
        ("USA_CommandCenter", "abbtcmdhq"),
        ("AmericaPowerPlant", "abpwrplant"),
        ("AmericaSupplyCenter", "absupplyct"),
        ("AmericaWarFactory", "abwarfact"),
        ("AmericaBarracks", "abbarracks"),
        ("AmericaPatriotBattery", "abpatriot"),
        ("ChinaCommandCenter", "nbconyard"),
        ("ChinaPowerPlant", "nbpwrplant"),
        ("ChinaWarFactory", "nbwarfact"),
        ("ChinaBarracks", "nbbarracks"),
        ("GLACommandCenter", "ubcmdhq"),
        ("GLASupplyStash", "ubsupply"),
        ("GLABarracks", "ubbarracks"),
        ("GLAStingerSite", "ubstingers"),
        ("GLATunnelNetwork", "ubundtunn"),
    ];
    for (template, expected) in required {
        let key = remap_model_key_alias(template);
        assert!(
            !key.is_empty(),
            "{template} must remap to a non-empty W3D key"
        );
        assert_eq!(
            key.to_ascii_lowercase(),
            expected,
            "{template} remap mismatch"
        );
        assert!(
            common_unit_has_model_key(template),
            "common_unit_model_keys must cover {template}"
        );
    }
}

#[test]
fn case_folded_filenames_distinguish_aliases_from_retail_spelling() {
    assert_eq!(w3d_filename_variants(r"Art\W3D\aVHuMMer.W3D"), ["aVHuMMer.w3d"]);
    assert_eq!(
        w3d_filename_variants("AmericaCommandCenter"),
        ["AmericaCommandCenter.w3d", "ABBtCmdHQ.W3D"]
    );
    assert_eq!(
        mesh_load_key_candidates("AmericaCommandCenter").collect::<Vec<_>>(),
        ["abbtcmdhq", "AmericaCommandCenter"]
    );
    for (key, spelling) in retail_w3d_basename_residuals() {
        assert!(key.eq_ignore_ascii_case(spelling), "{key} -> {spelling}");
    }
}

#[test]
fn remap_filesystem_candidates_include_art_w3d_and_w3d_variants() {
    let candidates = filesystem_w3d_candidates("AmericaCommandCenter");
    assert!(
        !candidates.is_empty(),
        "command center must produce filesystem candidates"
    );
    assert!(
        candidates.iter().any(|p| {
            let s = p.to_string_lossy();
            s.contains("art/w3d") || s.contains("Art/W3D")
        }),
        "candidates must include art/w3d variants: {candidates:?}"
    );
    assert!(
        candidates.iter().any(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("w3d"))
        }),
        "candidates must include .w3d filenames"
    );
    assert!(
        candidates.iter().any(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.eq_ignore_ascii_case("ABBtCmdHQ.W3D")
                || name.eq_ignore_ascii_case("ABBtCmdHQ.w3d")
        }),
        "remapped command-center basename must appear: {candidates:?}"
    );
    let archive = w3d_archive_path_variants("AmericaCommandCenter");
    assert!(
        archive
            .iter()
            .any(|p| p.eq_ignore_ascii_case("art/w3d/ABBtCmdHQ.w3d")
                || p.eq_ignore_ascii_case("art/w3d/abbtcmdhq.w3d")),
        "archive variants must include art/w3d/ABBtCmdHQ.w3d: {archive:?}"
    );
    assert!(
        archive
            .iter()
            .any(|p| p.eq_ignore_ascii_case("ABBtCmdHQ.w3d")
                || p.eq_ignore_ascii_case("abbtcmdhq.w3d")),
        "archive variants must include ABBtCmdHQ.w3d: {archive:?}"
    );
}

#[test]
fn pristine_models_never_cross_resolve_to_condition_or_faction_variants() {
    let pairs = [
        ("ABPWRPLANT", "ABPWRPLANT_d06"),
        ("ABBarracks", "ABBarracks_FA"),
        ("ABPatriot", "ABPatriotSW"),
        ("NBConYard", "NBConYard_FA"),
        ("UBCmdHQ", "UBArFrcCmd"),
        ("PTDogwod01", "PTDogwod01_S"),
    ];
    for (pristine, wrong_variant) in pairs {
        assert!(
            !mesh_load_key_candidates(pristine)
                .any(|candidate| candidate.eq_ignore_ascii_case(wrong_variant)),
            "{pristine} must not resolve as distinct C++ state/faction asset {wrong_variant}"
        );
        assert!(
            !w3d_archive_path_variants(pristine)
                .iter()
                .any(|path| path.contains(wrong_variant)),
            "{pristine} archive lookup must not probe distinct C++ state/faction asset {wrong_variant}"
        );
    }
}

#[test]
fn resolve_garbage_key_is_missing_not_panic() {
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    let result = resolve_mesh_for_model_key_with_resolver(
        "__garbage_stage_a_mesh_xyz__",
        false,
        &mut resolver,
    );
    assert!(result.is_missing(), "garbage key must be honest Missing");
    assert!(!result.is_placeholder());
    assert!(!result.is_loaded());
    let placeholder = resolve_mesh_for_model_key_with_resolver(
        "__garbage_stage_a_mesh_xyz__",
        true,
        &mut resolver,
    );
    assert!(
        placeholder.is_placeholder(),
        "use_placeholder=true must still placeholder"
    );
    assert!(placeholder.mesh_count() > 0);
}

#[test]
fn sample_w3d_loads_when_present_on_disk() {
    // ABBtCmdHQ.W3D ships under Tools/w3d_to_gltf/W3D and extracted BIG trees.
    let key = "AmericaCommandCenter";
    let mut resolver = super::super::resolver::LiveAssetResolver::new(
        super::super::resolver::default_asset_roots(),
    );
    if !mesh_asset_available(key, &mut resolver)
        && !mesh_asset_available("abbtcmdhq", &mut resolver)
    {
        eprintln!("skip: ABBtCmdHQ W3D not available in workspace");
        let result = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
        assert!(
            result.is_missing(),
            "without assets, production resolve must stay Missing (not placeholder)"
        );
        return;
    }
    let result = resolve_mesh_for_model_key_with_resolver(key, false, &mut resolver);
    assert!(
        result.is_loaded(),
        "AmericaCommandCenter must load ABBtCmdHQ when sample W3D is present: {:?}",
        result.model_key()
    );
    assert!(result.mesh_count() > 0);
}
