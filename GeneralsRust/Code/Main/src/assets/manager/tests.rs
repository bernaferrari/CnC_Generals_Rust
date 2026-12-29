////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Unit tests for `AssetManager` and its prototype, barrel, and maintenance helpers.

#[test]
fn receiving_templates_share_equal_draw_selections_within_their_catalogue() {
    use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    fn frame(pristine: &str, damaged: &str) -> PresentationFrame {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("Data/INI/Default/Object.ini");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            source,
            format!("Object SharedDraw\n  Draw = W3DModelDraw ModelTag\n    DefaultConditionState\n      Model = {pristine}\n    End\n    ConditionState = DAMAGED\n      Model = {damaged}\n    End\n  End\nEnd\n"),
        )
        .unwrap();
        let mut assets = super::AssetManager::new().unwrap();
        assets
            .archive_system
            .set_local_search_roots([root.path().to_owned()]);
        futures::executor::block_on(assets.ww3d_manager.initialize(&mut assets.archive_system))
            .unwrap();
        let definition = assets.get_object_definition("SharedDraw").unwrap();
        let mut template = ThingTemplate::new("SharedDraw");
        template.set_health(100.0);
        template
            .set_authored_draw_models(definition.model_name.as_deref(), &definition.draw_modules);
        let mut logic = GameLogic::new();
        logic.bind_application_assets(std::sync::Arc::new(std::sync::Mutex::new(assets)));
        for index in 1..=3 {
            logic.add_object(Object::new(template.clone(), ObjectId(index), Team::USA));
        }
        logic
            .host_object_mut(ObjectId(3))
            .unwrap()
            .active_body_ledger.body_damage_state =
            generals_sim::object::BodyDamageType::Damaged;
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(frame.objects.len(), 3);
        frame
    }

    let left = frame("LeftPristine", "None");
    let right = frame("RightPristine", "RightDamaged");
    for (frame, name) in [(&left, "LeftPristine"), (&right, "RightPristine")] {
        let base = frame
            .objects
            .iter()
            .find(|row| row.id == ObjectId(1))
            .unwrap();
        let equal = frame
            .objects
            .iter()
            .find(|row| row.id == ObjectId(2))
            .unwrap();
        assert_eq!(base.visual.model_key.as_deref(), Some(name));
        assert!(std::sync::Arc::ptr_eq(
            &base.visual.draw_models,
            &equal.visual.draw_models
        ));
    }
    assert!(!std::sync::Arc::ptr_eq(
        &left.objects[0].visual.draw_models,
        &right.objects[0].visual.draw_models
    ));
    let left_damaged = left
        .objects
        .iter()
        .find(|row| row.id == ObjectId(3))
        .unwrap();
    let right_damaged = right
        .objects
        .iter()
        .find(|row| row.id == ObjectId(3))
        .unwrap();
    assert!(left_damaged.visual.draw_models.is_empty());
    assert!(left_damaged.visual.model_key.is_none());
    assert_eq!(right_damaged.visual.model_key.as_deref(), Some("RightDamaged"));
}

use super::barrel_counts::cached_weapon_barrel_counts_for_draw_models;
use super::maintenance::{
    TextureUpdateEntry, archive_filename_matches, select_tga_to_dds_entries,
};
use super::prototypes::{
    W3dRenderObjectPrototypeRegistry, resolve_w3d_render_object_prototype_with_loader,
    w3d_render_object_source_stem,
};
use super::*;
use crate::assets::archive::ArchiveStatistics;
use crate::assets::ini_parser::AuthoredDrawModel;
use crate::assets::{
    AuthoredDrawWeaponBoneBindings, AuthoredDrawWeaponBoneSlot, W3DMesh, W3DModel,
    W3dHierarchy, W3dHlod, W3dHlodLod, W3dHmodel, W3dHmodelNode, W3dHmodelNodeKind, W3dPivot,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn create_single_file_big(path: &Path, virtual_path: &str, data: &[u8]) {
    use std::io::Write;

    let data_offset = 0x10 + 8 + virtual_path.len() + 1;
    let archive_size = data_offset + data.len();
    let mut file = std::fs::File::create(path).unwrap();
    file.write_all(b"BIGF").unwrap();
    file.write_all(&(archive_size as u32).to_le_bytes())
        .unwrap();
    file.write_all(&1u32.to_be_bytes()).unwrap();
    file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
    file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
    file.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
    file.write_all(virtual_path.as_bytes()).unwrap();
    file.write_all(&[0]).unwrap();
    file.write_all(data).unwrap();
}

#[test]
fn local_mod_w3d_source_precedes_same_named_big_entry() {
    let temp = tempfile::tempdir().unwrap();
    let local_root = temp.path().join("mod");
    let local_w3d = local_root.join("Art/W3D/Collision.W3D");
    std::fs::create_dir_all(local_w3d.parent().unwrap()).unwrap();
    std::fs::write(&local_w3d, b"local override").unwrap();

    let big_path = temp.path().join("collision.big");
    create_single_file_big(&big_path, "Art/W3D/Collision.W3D", b"archive fallback");
    let mut manager = AssetManager::new().unwrap();
    manager.archive_system.load_big_file(&big_path).unwrap();
    manager.archive_system.set_local_search_roots(Vec::new());

    assert_eq!(
        manager
            .archive_system
            .open_file_sync("Art/W3D/Collision.W3D")
            .unwrap(),
        b"archive fallback",
        "the fixture must contain a colliding BIG entry"
    );
    manager.archive_system.set_local_search_roots([local_root]);
    let selected_path = match manager.w3d_asset_source("Collision") {
        W3dAssetSource::Extracted(path) => path,
        W3dAssetSource::Archive => {
            panic!("C++ FileSystem chooses the local override before ArchiveFileSystem")
        }
    };
    assert_eq!(
        std::fs::canonicalize(selected_path).unwrap(),
        std::fs::canonicalize(local_w3d).unwrap(),
        "the selected local override must identify the authored file regardless of casing"
    );
}

#[test]
fn canonical_mesh_resolver_uses_the_supplied_asset_manager_owner() {
    fn cached_marker(name: &str) -> W3DModel {
        let mut model = W3DModel::new(name.to_string());
        model.meshes.push(W3DMesh::new(format!("{name}_mesh")));
        model
    }

    let key = "codex_owner_cache_unique";
    let first_root = tempfile::tempdir().unwrap();
    let second_root = tempfile::tempdir().unwrap();
    let relative_asset = format!(
        "codex_owner_{}.asset",
        first_root.path().file_name().unwrap().to_string_lossy()
    );
    assert!(!Path::new(&relative_asset).exists());
    std::fs::write(first_root.path().join(&relative_asset), b"first root").unwrap();
    std::fs::write(second_root.path().join(&relative_asset), b"second root").unwrap();
    let mut first = AssetManager::new().unwrap();
    let mut second = AssetManager::new().unwrap();
    first
        .archive_system
        .set_local_search_roots([first_root.path().to_path_buf()]);
    second
        .archive_system
        .set_local_search_roots([second_root.path().to_path_buf()]);
    first.remember_missing_w3d_model("first_owner_missing");
    second.remember_missing_w3d_model("second_owner_missing");
    first
        .model_cache
        .insert(key.to_ascii_lowercase(), cached_marker("first_owner").into());
    second
        .model_cache
        .insert(key.to_ascii_lowercase(), cached_marker("second_owner").into());

    let first_model =
        crate::assets::mesh_asset_resolve::resolve_mesh_for_model_key(&mut first, key, false);
    let second_model =
        crate::assets::mesh_asset_resolve::resolve_mesh_for_model_key(&mut second, key, false);
    assert_eq!(first_model.model().unwrap().name, "first_owner");
    assert_eq!(second_model.model().unwrap().name, "second_owner");

    first.model_cache.clear();
    first.missing_model_keys.clear();
    first.archive_system.set_local_search_roots(Vec::new());

    assert!(first.get_cached_model(key).is_none());
    assert!(!first.w3d_model_known_missing("first_owner_missing"));
    assert!(second.w3d_model_known_missing("second_owner_missing"));
    assert!(
        first
            .archive_system
            .resolve_local_file(&relative_asset)
            .is_none()
    );
    let second_root_file = second
        .archive_system
        .resolve_local_file(&relative_asset)
        .unwrap();
    assert_eq!(std::fs::read(second_root_file).unwrap(), b"second root");
    assert_eq!(
        second.get_cached_model(key).unwrap().name,
        "second_owner",
        "resetting one manager must not clear the other owner's model cache"
    );
    let second_again =
        crate::assets::mesh_asset_resolve::resolve_mesh_for_model_key(&mut second, key, false);
    assert_eq!(second_again.model().unwrap().name, "second_owner");
}

#[cfg(feature = "network")]
#[test]
fn synchronous_w3d_misses_inside_multithread_runtime_do_not_panic() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Tokio runtime");
    let mut manager = AssetManager::new().expect("asset manager");

    let (model, animation) = runtime.block_on(async {
        (
            manager.load_w3d_model("zzz_nested_runtime_missing_model_probe"),
            manager.load_companion_animation_blocking("zzz_nested_runtime_missing_animation"),
        )
    });

    assert!(
        model.is_err(),
        "absent model must remain a normal load miss"
    );
    assert!(
        animation.is_err(),
        "absent animation must remain a normal load miss"
    );
}

#[cfg(feature = "network")]
#[test]
fn synchronous_w3d_misses_inside_current_thread_runtime_do_not_panic() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("Tokio runtime");
    let mut manager = AssetManager::new().expect("asset manager");

    let (model, animation) = runtime.block_on(async {
        (
            manager.load_w3d_model("zzz_current_thread_missing_model_probe"),
            manager.load_companion_animation_blocking(
                "HIERARCHY.zzz_current_thread_missing_animation",
            ),
        )
    });

    let model_error = model
        .expect_err("absent model must be an archive miss")
        .to_string();
    let animation_error = animation
        .expect_err("absent animation must be an archive miss")
        .to_string();
    assert!(model_error.contains("W3D load failed"), "{model_error}");
    assert!(
        animation_error.contains("failed to load exact W3D companion"),
        "{animation_error}"
    );
    runtime.block_on(async {
        manager.prime_texture_raw_blocking("zzz_current_thread_missing_texture.tga");
    });
    assert!(manager.is_known_missing_texture("zzz_current_thread_missing_texture.tga"));
}

#[test]
fn startup_misses_report_only_recorded_requests_in_receiving_owner() {
    let mut manager = AssetManager::new().unwrap();
    let peer = AssetManager::new().unwrap();
    let empty = "W3D requests: 0 [], texture requests: 0 [] \
                 (up to 8 per kind; only requests that reached these loaders)";
    assert_eq!(manager.startup_asset_miss_summary(), empty);

    assert!(manager.load_w3d_model("Art/W3D/ZZZ_ReportModel.w3d").is_err());
    assert!(manager.load_w3d_model("zzz_reportmodel").is_err());
    for index in (0..10).rev() {
        manager.prime_texture_raw_blocking(&format!("ZZZ_ReportTexture{index}.tga"));
    }
    manager.prime_texture_raw_blocking("zzz_reporttexture0.tga");
    manager.prime_texture_raw_blocking("NONE");

    let report = manager.startup_asset_miss_summary();
    assert!(report.contains(r#"W3D requests: 1 ["ZZZ_ReportModel"]"#));
    let expected_names: Vec<_> = (0..8)
        .map(|index| format!("ZZZ_ReportTexture{index}.tga"))
        .collect();
    assert!(report.contains(&format!("texture requests: 10 {expected_names:?}")));
    assert_eq!(peer.startup_asset_miss_summary(), empty);
    manager.clear_caches();
    assert_eq!(manager.startup_asset_miss_summary(), empty);
}

#[test]
fn prewarm_distinguishes_model_free_templates_from_explicit_mesh_keys() {
    let mut assets = AssetManager::new().unwrap();
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object GenericBridge
  Draw = W3DDefaultDraw ModuleTag_01
  End
End
",
            "bridge.ini",
        )
        .unwrap();
    assets.admit_test_object_definition(parser.get_definition("GenericBridge").unwrap().clone());

    let stats = assets.prewarm_object_models_blocking(["GenericBridge"]);
    assert_eq!((stats.requested, stats.missing), (0, 0));
    assert!(!assets.w3d_model_known_missing("GenericBridge"));

    // An explicit Draw key bypasses template resolution, even if a
    // template with that name has no mesh of its own.
    assets.model_cache.insert(
        "genericbridge".to_owned(),
        W3DModel::new("GenericBridge".to_owned()).into(),
    );
    let stats = assets.prewarm_exact_w3d_models_blocking(["GenericBridge", "genericbridge"]);
    assert_eq!((stats.requested, stats.cache_hits), (1, 1));
}

#[test]
fn clear_missing_model_cache_reenables_late_load_attempts() {
    let mut manager = AssetManager::new().expect("asset manager");
    let key = "zzz_late_provider_retry_probe";

    // First attempt really tries the loader, fails, and blacklists the key.
    let _ = manager.load_w3d_model(key);
    let repeat = manager
        .load_w3d_model(key)
        .expect_err("absent key must keep failing")
        .to_string();
    assert!(
        repeat.contains("known-missing"),
        "repeat failure must hit the negative cache: {repeat}"
    );

    // Late-provider recovery: clearing the negative cache must re-enable
    // real load attempts instead of returning the known-missing shortcut.
    manager.clear_missing_model_cache();
    let retried = manager
        .load_w3d_model(key)
        .expect_err("absent key must still fail")
        .to_string();
    assert!(
        !retried.contains("known-missing"),
        "cache clear must re-attempt the real loader: {retried}"
    );
}

fn weapon_barrel_topology_cache_model(name: &str, barrel_count: u8) -> W3DModel {
    let mut model = W3DModel::new(name.to_string());
    let mut pivots = vec![W3dPivot {
        name: "ROOT".to_string(),
        parent_idx: u32::MAX,
        translation: [0.0; 3],
        euler_angles: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    }];
    pivots.extend((1..=barrel_count).map(|index| W3dPivot {
        name: format!("Recoil{index:02}"),
        parent_idx: 0,
        translation: [0.0; 3],
        euler_angles: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    }));
    model.hierarchy = Some(W3dHierarchy {
        name: "BarrelHierarchy".to_string(),
        pivots,
        pivot_fixups: Vec::new(),
    });
    model.hlods = vec![W3dHlod {
        version: 0,
        name: "BarrelHlod".to_string(),
        hierarchy_name: "BarrelHierarchy".to_string(),
        lods: vec![W3dHlodLod {
            max_screen_size: 1.0,
            subobjects: Vec::new(),
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    }];
    model
}

fn weapon_barrel_topology_cache_draw_model(
    model_key: &str,
    source_fields_valid: bool,
    recoil_base: Option<&str>,
) -> AuthoredDrawModel {
    AuthoredDrawModel {
        model_key: model_key.to_string(),
        weapon_bone_bindings: AuthoredDrawWeaponBoneBindings {
            slots: std::sync::Arc::new([
                AuthoredDrawWeaponBoneSlot {
                    recoil_bone_base: recoil_base.map(str::to_string),
                    ..Default::default()
                },
                AuthoredDrawWeaponBoneSlot::default(),
                AuthoredDrawWeaponBoneSlot::default(),
            ]),
            source_fields_valid,
        },
        ..Default::default()
    }
}

fn prototype_source_model(mesh_container: &str, mesh_name: &str, hlod_name: &str) -> W3DModel {
    let mut model = W3DModel::new("strict_source".to_string());
    let mut mesh = W3DMesh::new(mesh_name.to_string());
    mesh.container_name = mesh_container.to_string();
    model.meshes.push(mesh);
    if !hlod_name.is_empty() {
        model.hlods.push(W3dHlod {
            version: 0,
            name: hlod_name.to_string(),
            hierarchy_name: String::new(),
            lods: Vec::new(),
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        });
    }
    model
}

#[test]
fn strict_render_object_registry_indexes_only_exact_mesh_and_hlod_names() {
    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    registry.register_source_model(
        "ATTACHED_MODEL",
        prototype_source_model("ATTACHED_MODEL", "Body", "ATTACHED_MODEL"),
    );

    let mesh = registry
        .lookup("attached_model.body")
        .expect("C++ Find_Prototype is case-insensitive for the complete mesh identity");
    assert_eq!(mesh.full_name(), "ATTACHED_MODEL.Body");
    assert_eq!(mesh.source_file_stem(), "ATTACHED_MODEL");
    assert_eq!(
        mesh.kind(),
        W3dRenderObjectPrototypeKind::Mesh { mesh_index: 0 }
    );
    assert!(registry.source_model(&mesh).is_some());

    let hlod = registry
        .lookup("attached_model")
        .expect("source HLOD header name is also an exact prototype identity");
    assert_eq!(
        hlod.kind(),
        W3dRenderObjectPrototypeKind::Hlod { hlod_index: 0 }
    );

    assert!(registry.lookup("Body").is_none(), "no bare mesh alias");
    assert!(
        registry.lookup("ATTACHED_MODEL.Body.extra").is_none(),
        "no suffix/whole-file fallback"
    );
}

#[test]
fn strict_render_object_registry_retains_each_hlod_chunk_index() {
    let mut source = prototype_source_model("MULTI_HLOD", "Body", "");
    source.hlods = vec![
        W3dHlod {
            version: 0x0001_0000,
            name: "FIRST_HLOD".to_string(),
            hierarchy_name: "FIRST_TREE".to_string(),
            lods: vec![W3dHlodLod {
                max_screen_size: f32::MAX,
                subobjects: Vec::new(),
            }],
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        },
        W3dHlod {
            version: 0x0001_0000,
            name: "SECOND_HLOD".to_string(),
            hierarchy_name: "SECOND_TREE".to_string(),
            lods: vec![W3dHlodLod {
                max_screen_size: f32::MAX,
                subobjects: Vec::new(),
            }],
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        },
    ];

    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    registry.register_source_model("MULTI_HLOD", source);

    assert_eq!(
        registry
            .lookup("first_hlod")
            .map(|prototype| prototype.kind()),
        Some(W3dRenderObjectPrototypeKind::Hlod { hlod_index: 0 })
    );
    assert_eq!(
        registry
            .lookup("SECOND_HLOD")
            .map(|prototype| prototype.kind()),
        Some(W3dRenderObjectPrototypeKind::Hlod { hlod_index: 1 }),
        "each C++ HLOD loader record must retain its immutable source index"
    );
}

#[test]
fn strict_render_object_registry_indexes_hmodel_by_its_exact_header_name() {
    let mut model = W3DModel::new("hmodel_source".to_string());
    model.hmodels.push(W3dHmodel {
        version: 0x0004_0002,
        name: "ATTACHED_HMODEL".to_string(),
        hierarchy_name: "ATTACHED_TREE".to_string(),
        nodes: vec![W3dHmodelNode {
            name: "ATTACHED_HMODEL.Body".to_string(),
            bone_index: 0,
            kind: W3dHmodelNodeKind::Node,
        }],
        source_snap_points: Vec::new(),
        has_invalid_records: false,
    });

    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    registry.register_source_model("ATTACHED_HMODEL", model);

    let hmodel = registry
        .lookup("attached_hmodel")
        .expect("C++ Find_Prototype finds HMODEL by its complete header name");
    assert_eq!(hmodel.full_name(), "ATTACHED_HMODEL");
    assert_eq!(
        hmodel.kind(),
        W3dRenderObjectPrototypeKind::Hmodel { hmodel_index: 0 }
    );
    assert!(registry.source_model(&hmodel).is_some());
    assert!(
        registry.lookup("ATTACHED_HMODEL.Body").is_none(),
        "an HMODEL connection is a later exact prototype lookup, not an alias registered from its leaf"
    );
}

#[test]
fn strict_render_object_registry_preserves_the_first_duplicate_name() {
    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    registry.register_source_model("FIRST", prototype_source_model("DUPLICATE", "Mesh", ""));
    registry.register_source_model("SECOND", prototype_source_model("DUPLICATE", "Mesh", ""));

    let prototype = registry
        .lookup("duplicate.mesh")
        .expect("the first source registered the prototype");
    assert_eq!(prototype.source_file_stem(), "FIRST");
    assert!(
        registry.source_model(&prototype).is_some(),
        "the duplicate must not replace the original source model"
    );
}

#[test]
fn strict_render_object_on_demand_uses_first_dot_stem_then_relooks_up_full_name() {
    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    let mut requested_stems = Vec::new();
    let prototype = resolve_w3d_render_object_prototype_with_loader(
        &mut registry,
        "ATTACHED_MODEL.Body.extra",
        |source_stem| {
            requested_stems.push(source_stem.to_string());
            Some(prototype_source_model("ATTACHED_MODEL", "Body.extra", ""))
        },
    )
    .expect("the full name must be re-looked up after the exact stem source loads");

    assert_eq!(requested_stems, ["ATTACHED_MODEL"]);
    assert_eq!(prototype.full_name(), "ATTACHED_MODEL.Body.extra");
    assert_eq!(
        prototype.kind(),
        W3dRenderObjectPrototypeKind::Mesh { mesh_index: 0 }
    );
}

#[test]
fn strict_render_object_on_demand_never_returns_an_unmatched_whole_file() {
    let mut registry = W3dRenderObjectPrototypeRegistry::default();
    let unresolved = resolve_w3d_render_object_prototype_with_loader(
        &mut registry,
        "ATTACHED_MODEL.Body",
        |_| Some(prototype_source_model("ATTACHED_MODEL", "Other", "")),
    );

    assert!(
        unresolved.is_none(),
        "a loaded source file is not an acceptable substitute for its missing exact prototype"
    );
    assert!(registry.lookup("ATTACHED_MODEL.Other").is_some());
}

#[test]
fn strict_render_object_stem_keeps_cxx_first_dot_rule_and_rejects_paths() {
    assert_eq!(
        w3d_render_object_source_stem("ATTACHED_MODEL.Body.extra"),
        Some("ATTACHED_MODEL")
    );
    assert_eq!(
        w3d_render_object_source_stem("ATTACHED_MODEL"),
        Some("ATTACHED_MODEL")
    );
    assert_eq!(w3d_render_object_source_stem(""), None);
    assert_eq!(w3d_render_object_source_stem("../ATTACHED.Body"), None);
}

#[test]
fn weapon_barrel_topology_cache_uses_the_first_nonzero_draw_module_answer() {
    let first = weapon_barrel_topology_cache_model("first", 2);
    let later = weapon_barrel_topology_cache_model("later", 3);
    let result = cached_weapon_barrel_counts_for_draw_models(
        &[
            weapon_barrel_topology_cache_draw_model("first", true, Some("Recoil")),
            weapon_barrel_topology_cache_draw_model("later", true, Some("Recoil")),
        ],
        |model_key| match model_key {
            "first" => Some(&first),
            "later" => Some(&later),
            other => panic!("unexpected source Draw model {other}"),
        },
    )
    .expect("both selected exact Draw models are resident and valid");

    assert_eq!(result, [Some(2), None, None]);
}

#[test]
fn weapon_barrel_topology_cache_allows_a_later_module_after_a_known_zero() {
    let later = weapon_barrel_topology_cache_model("later", 2);
    let result = cached_weapon_barrel_counts_for_draw_models(
        &[
            weapon_barrel_topology_cache_draw_model("zero", true, None),
            weapon_barrel_topology_cache_draw_model("later", true, Some("Recoil")),
        ],
        |model_key| {
            assert_eq!(
                model_key, "later",
                "a source state with no bases is a known zero"
            );
            Some(&later)
        },
    )
    .expect("known zero followed by a valid exact source is resolved");

    assert_eq!(result, [Some(2), None, None]);
}

#[test]
fn weapon_barrel_topology_cache_rejects_an_unloaded_or_malformed_earlier_source() {
    let unknown = cached_weapon_barrel_counts_for_draw_models(
        &[
            weapon_barrel_topology_cache_draw_model("missing", true, Some("Recoil")),
            weapon_barrel_topology_cache_draw_model("later", true, Some("Recoil")),
        ],
        |model_key| {
            assert_eq!(
                model_key, "missing",
                "later modules must not bypass an unknown source"
            );
            None
        },
    );
    assert!(unknown.is_none());

    let malformed = cached_weapon_barrel_counts_for_draw_models(
        &[weapon_barrel_topology_cache_draw_model(
            "ignored",
            false,
            Some("Recoil"),
        )],
        |_| panic!("malformed retained source must fail before any model lookup"),
    );
    assert!(malformed.is_none());
}

#[test]
fn test_asset_statistics() {
    let stats = AssetStatistics {
        archive_stats: ArchiveStatistics {
            total_archives: 10,
            total_files: 5000,
            unique_files: 4500,
        },
        models_cached: 25,
        textures_cached: 100,
        textures_raw_cached: 150,
        initialized: true,
    };

    assert!(stats.initialized);
    assert_eq!(stats.models_cached, 25);
    assert_eq!(stats.archive_stats.total_archives, 10);
}

#[test]
fn test_asset_search_results() {
    let mut results = AssetSearchResults::default();
    results.models.push("tank.w3d".to_string());
    results.textures.push("tank_diffuse.tga".to_string());
    results.audio.push("engine.wav".to_string());

    assert_eq!(results.total_results(), 3);
    assert_eq!(results.models.len(), 1);
    assert_eq!(results.textures.len(), 1);
    assert_eq!(results.audio.len(), 1);
}

#[test]
fn tga_update_selection_skips_caustic_and_prefers_stale_files() {
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
    let stale = TextureUpdateEntry {
        tga_path: PathBuf::from("Art/Textures/Units/tank.tga"),
        dds_path: PathBuf::from("Art/Textures/Units/tank.dds"),
        tga_modified: base,
        dds_modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(90)),
    };
    let fresh = TextureUpdateEntry {
        tga_path: PathBuf::from("Art/Textures/Units/jeep.tga"),
        dds_path: PathBuf::from("Art/Textures/Units/jeep.dds"),
        tga_modified: base,
        dds_modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(110)),
    };
    let missing_dds = TextureUpdateEntry {
        tga_path: PathBuf::from("Art/Textures/Units/apc.tga"),
        dds_path: PathBuf::from("Art/Textures/Units/apc.dds"),
        tga_modified: base,
        dds_modified: None,
    };
    let skipped = TextureUpdateEntry {
        tga_path: PathBuf::from("Art/Textures/Water/caustic_sheet.tga"),
        dds_path: PathBuf::from("Art/Textures/Water/caustic_sheet.dds"),
        tga_modified: base,
        dds_modified: None,
    };

    let selected =
        select_tga_to_dds_entries(vec![stale.clone(), fresh, missing_dds.clone(), skipped]);

    assert_eq!(selected, vec![stale, missing_dds]);
}

#[test]
fn archive_fingerprint_matching_is_case_insensitive_and_path_agnostic() {
    assert!(archive_filename_matches(
        Some(r"C:\Games\Generals\genseczh.big"),
        "genseczh.big"
    ));
    assert!(archive_filename_matches(
        Some("/opt/generals/MUSICZH.BIG"),
        r"C:\Temp\musiczh.big"
    ));
    assert!(!archive_filename_matches(
        Some(r"C:\Games\Generals\other.big"),
        "genseczh.big"
    ));
    assert!(!archive_filename_matches(None, "musiczh.big"));
}

#[test]
fn filename_alias_and_async_requests_share_the_same_geometry() {
    let mut assets = AssetManager::new().unwrap();
    let key = "aliased_geometry";
    assets
        .model_cache
        .insert(key.into(), W3DModel::new(key.into()).into());
    let by_name = assets.load_w3d_model(key).unwrap();
    let alias = "Art/W3D/ALIASED_GEOMETRY.w3d";
    let by_path = futures::executor::block_on(assets.load_w3d_model_async(alias)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&by_name, &by_path));
    assert!(std::ptr::eq(
        by_name.as_ref(),
        assets.get_cached_model_ref(alias).unwrap()
    ));
}
