use super::*;

#[test]
fn w3d_source_transform_to_render_basis_matches_axis_conjugation() {
    let axis = Mat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);
    let transform = Mat4::from_cols_array(&[
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0,
    ]);
    assert_eq!(
        w3d_source_transform_to_render_basis(transform),
        axis * transform * axis
    );
}

#[test]
fn sample_resolved_hierarchy_bind_pose_palette_matches_nested_pivots() {
    let mut model = W3DModel::new("Nested".to_string());
    let mut root = pivot("ROOT", u32::MAX, 0.0);
    root.translation = [99.0, 0.0, 0.0];
    let mut parent = pivot("PARENT", 0, 2.0);
    parent.rotation = [
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    let child = pivot("CHILD", 1, 3.0);
    model.hierarchy = Some(W3dHierarchy {
        name: "NESTED".to_string(),
        pivots: vec![root, parent, child],
        pivot_fixups: Vec::new(),
    });

    let palette = sample_resolved_hierarchy_bind_pose_palette(&model)
        .expect("valid hierarchy produces bind-pose palette");
    assert_eq!(palette.len(), 3);
    assert_eq!(palette[0], Mat4::IDENTITY);
    assert!((palette[1].w_axis.x - 2.0).abs() < 1e-5);
    assert!((palette[2].w_axis.x - 2.0).abs() < 1e-5);
    assert!((palette[2].w_axis.z - 3.0).abs() < 1e-5);
    assert!(palette[2].w_axis.y.abs() < 1e-5);
}

#[test]
fn frame_palette_cache_distinguishes_companion_identity_and_controls() {
    let anim = Arc::new(crate::assets::models::test_animation::raw_animation(
        "IDLE",
        "TREE",
        2,
        30,
        Vec::new(),
        Vec::new(),
    ));
    let mut model = W3DModel::new("CACHE_MODEL".to_string());
    let hierarchy = W3dHierarchy {
        name: "TREE".to_string(),
        pivots: vec![pivot("ROOT", u32::MAX, 0.0), pivot("TURRET", 0, 4.0)],
        pivot_fixups: Vec::new(),
    };
    model.hierarchies.push(hierarchy.clone());
    model.hierarchy = Some(hierarchy.clone());
    model.hlods.push(crate::assets::W3dHlod {
        version: 0x0001_0000,
        name: "CACHE_MODEL".to_string(),
        hierarchy_name: hierarchy.name,
        lods: vec![crate::assets::W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: Vec::new(),
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });

    let models = HashMap::from([("CACHE_MODEL".to_string(), model)]);
    let lookups = std::cell::Cell::new(0usize);
    let mut resolve = |key: &str| {
        lookups.set(lookups.get() + 1);
        models.get(key)
    };
    let material = W3DMaterial::default();
    let make_item = |binding, controls| {
        let mut item = RenderItem::new(
            ObjectId(1),
            "CACHE_MODEL".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &material,
            RenderPass::ForwardOpaque,
        );
        item.animation_binding = binding;
        item.capture_bone_controls = controls;
        item
    };

    let matching = make_item(
        Some(crate::assets::W3dAnimationBinding::companion(
            "TREE.IDLE",
            Arc::clone(&anim),
        )),
        Vec::new(),
    );
    let mut same_pose = make_item(matching.animation_binding.clone(), Vec::new());
    same_pose.animation_frame = 0.125;
    let mut next_pose = make_item(matching.animation_binding.clone(), Vec::new());
    next_pose.animation_frame = 1.0;
    let wrong_identity = make_item(
        Some(crate::assets::W3dAnimationBinding::companion(
            "TREE.OTHER",
            Arc::clone(&anim),
        )),
        Vec::new(),
    );
    let controlled_a = make_item(None, vec![(1, Mat4::from_translation(Vec3::X))]);
    let controlled_b = make_item(None, vec![(1, Mat4::from_translation(Vec3::Y))]);
    let empty = make_item(None, Vec::new());

    let mut cache = FramePaletteCache::default();
    assert!(cache.resolve(&empty, &mut resolve).is_none());
    assert_eq!(lookups.get(), 0);
    let first = cache
        .resolve(&matching, &mut resolve)
        .expect("matching companion");
    let after_first = lookups.get();
    let second = cache
        .resolve(&matching, &mut resolve)
        .expect("cached companion");
    assert_eq!(lookups.get(), after_first);
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&first, &cache.resolve(&same_pose, &mut resolve).unwrap()));
    assert_eq!(lookups.get(), after_first);
    assert!(!Arc::ptr_eq(&first, &cache.resolve(&next_pose, &mut resolve).unwrap()));
    assert!(cache.resolve(&wrong_identity, &mut resolve).is_none());
    let ctrl_a = cache
        .resolve(&controlled_a, &mut resolve)
        .expect("controlled A");
    let ctrl_b = cache
        .resolve(&controlled_b, &mut resolve)
        .expect("controlled B");
    let after_ctrl = lookups.get();
    assert_ne!(ctrl_a[1], ctrl_b[1]);
    assert_eq!(
        ctrl_a,
        cache
            .resolve(&controlled_a, &mut resolve)
            .expect("cached controlled A")
    );
    assert_eq!(lookups.get(), after_ctrl);
}

#[test]
fn rigid_bounds_keep_every_transformed_corner_including_mirrored_children() {
    let local = Vec3::new(22., 3., -5.);
    let half = Vec3::new(3., 7., 2.);
    let transform = Mat4::from_translation(Vec3::new(700., 30., -800.))
        * Mat4::from_scale(Vec3::new(-1., 2., 0.5))
        * Mat4::from_rotation_z(0.9);
    let (center, radius) = world_sphere(transform, (local, half));
    assert_eq!(center, transform.transform_point3(local));
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                let corner = local + half * Vec3::new(x, y, z);
                assert!(center.distance(transform.transform_point3(corner)) <= radius + 0.001);
            }
        }
    }
}

use crate::assets::{W3DMaterial, W3DModel, W3dHierarchy, W3dHmodel, W3dPivot};
use crate::game_logic::ObjectId;
use crate::graphics::render_item::{RenderItem, RenderItemBonePaletteSource};
use std::collections::HashMap;

fn pivot(name: &str, parent_idx: u32, translation_x: f32) -> W3dPivot {
    W3dPivot {
        name: name.to_string(),
        parent_idx,
        translation: [translation_x, 0.0, 0.0],
        euler_angles: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn hmodel_palette_source(model_name: &str, tree_name: &str, child_x: f32) -> W3DModel {
    let mut model = W3DModel::new(model_name.to_string());
    let hierarchy = W3dHierarchy {
        name: tree_name.to_string(),
        pivots: vec![pivot("ROOT", u32::MAX, 0.0), pivot("CHILD", 0, child_x)],
        pivot_fixups: Vec::new(),
    };
    model.hierarchies.push(hierarchy.clone());
    model.hierarchy = Some(hierarchy.clone());
    model.hmodels.push(W3dHmodel {
        version: 0x0004_0002,
        name: format!("{model_name}_HMODEL"),
        hierarchy_name: hierarchy.name,
        nodes: Vec::new(),
        source_snap_points: Vec::new(),
        has_invalid_records: false,
    });
    model
}

#[test]
fn hmodel_skin_palette_resolves_only_explicit_source_and_fails_closed() {
    let hmodel_source = hmodel_palette_source("HMODEL_SOURCE", "HMODEL_TREE", 2.0);
    // This is the child mesh model and deliberately carries a different
    // hierarchy value. The palette source enum must prevent it from ever
    // being sampled for the HMODEL skin.
    let mesh_source = hmodel_palette_source("MESH_SOURCE", "WRONG_TREE", 99.0);
    let material = W3DMaterial::default();
    let mut item = RenderItem::new(
        ObjectId(41),
        "__strict_w3d_render_object_source__::skin_mesh".to_string(),
        0,
        Vec3::ZERO,
        Mat4::IDENTITY,
        &material,
        RenderPass::ForwardOpaque,
    );
    item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
        source_model_cache_key: "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
        hmodel_index: 0,
    };

    assert!(
        ForwardPass::sample_bone_palette_for_item(&mesh_source, &item).is_none(),
        "the single-model helper must not substitute the child mesh or parent model"
    );

    let models = HashMap::from([
        (
            "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
            hmodel_source,
        ),
        (
            "__strict_w3d_render_object_source__::skin_mesh".to_string(),
            mesh_source,
        ),
    ]);
    let palette = ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
        models.get(key)
    })
    .expect("the exact HMODEL source owns a bind-pose palette");
    assert_eq!(palette[0], Mat4::IDENTITY);
    assert_eq!(palette[1].w_axis.x, 2.0);
    assert_ne!(palette[1].w_axis.x, 99.0);

    item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
        source_model_cache_key: "__strict_w3d_render_object_source__::missing".to_string(),
        hmodel_index: 0,
    };
    assert!(
        ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
            models.get(key)
        })
        .is_none(),
        "a missing explicit palette source must not fall through to the mesh model"
    );

    item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
        source_model_cache_key: "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
        hmodel_index: 1,
    };
    assert!(
        ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
            models.get(key)
        })
        .is_none(),
        "an out-of-range HMODEL definition must fail closed"
    );
}

#[cfg(feature = "game_client")]
#[test]
fn mesh_zoom_lighting_preserves_scene_pulse_brightness_and_falloff() {
    let mut scene = game_client::fx_list::DisplayLightScene::default();
    assert!(scene.create_pulse(game_client::fx_list::DisplayLightPulse {
        pos: [1., 2., 3.],
        color: [0.5, 0.25, 0.125],
        inner_radius: 10.,
        outer_radius: 30.,
        increase_frames: 0,
        decay_frames: 3,
    }));
    let lighting = CachedLighting {
        dynamic_lights: scene.lights().to_vec(),
        ..Default::default()
    };
    let light = ForwardPass::dynamic_scene_lights(Some(&lighting))
        .next()
        .unwrap();
    assert_eq!(light.position, Vec3::new(1., 3., 2.));
    assert_eq!(light.color * light.intensity, Vec3::new(0.5, 0.25, 0.125));
    assert_eq!(light.far_atten_start, 10.);
    assert_eq!(light.attenuation.linear, 0.01);
    assert_eq!(light.attenuation.quadratic, 0.005);
}

#[test]
fn ghost_light_environment_scales_frozen_ambient_and_directional_light() {
    let lighting = CachedLighting {
        #[cfg(feature = "game_client")]
        dynamic_lights: Vec::new(),
        sun_direction: Some([0.0, -1.0, 0.0]),
        sun_color: Some([0.8, 0.6, 0.4]),
        ambient_color: Some([0.4, 0.3, 0.2]),
        fog_color: None,
        fog_range: None,
        fogged_light_fraction: Some(0.25),
    };

    let ordinary = ForwardPass::build_light_environment(
        Some(&lighting),
        &ww3d_renderer_3d::Renderer3dState::new(),
    )
    .expect("frozen lighting metadata builds an ordinary environment");
    let fogged = ForwardPass::build_always_fogged_light_environment(
        Some(&lighting),
        &ww3d_renderer_3d::Renderer3dState::new(),
    )
    .expect("the same frozen metadata builds the dedicated ghost environment");

    assert_eq!(fogged.ambient, ordinary.ambient * 0.25);
    let ordinary_color = ordinary.lights[0].color;
    let fogged_color = fogged.lights[0].color;
    assert_eq!(fogged_color, ordinary_color * 0.25);
}
