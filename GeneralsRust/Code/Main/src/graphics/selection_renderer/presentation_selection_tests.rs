use super::*;
use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
use crate::presentation_frame::PresentationFrame;
use crate::skirmish_config::golden_skirmish_config;
use glam::Vec3;

#[test]
fn shipped_blob_shadows_use_the_frozen_presentation_pose() {
    // Criterion 2: production consumer identity from PresentationFrame.
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("SelPresMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("SelUnit")
            .field("Shadow = SHADOW_DECAL")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker()],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");

    let id = logic
        .create_object("SelUnit", Team::USA, Vec3::new(12.0, 0.0, -7.0))
        .expect("unit");
    if let Some(o) = logic./* Wave 950 */ host_object_mut(id) {
        o.status.selected = true;
        o.display.selection_radius = 9.0;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    // Flight must keep the same caster and receiver as the grounded pose.
    logic.set_fixture_object_position(id, Vec3::new(12.0, 4.0, -7.0));
    let airborne = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!volume_shadow_caster_ids(&airborne.unit_render_inputs()).contains_key(&id));
    let flying = collect_blob_shadows_from_presentation(&airborne);
    assert_eq!(flying.len(), 1);
    assert!(matches!(flying[0].effect, GroundEffect::Cast { .. }));
    assert_eq!(
        flying[0].position.y,
        collect_blob_shadows_from_presentation(&snap)[0].position.y
    );
    // Mutate live world after snapshot — consumer must keep snapshot identity.
    logic.set_fixture_object_position(id, Vec3::new(999.0, 0.0, 999.0));
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = false;
        o.active_body_ledger.health.current = 1.0;
    }

    let blobs = collect_blob_shadows_from_presentation(&snap);
    let inputs = snap.unit_render_inputs();
    let visible_inputs: Vec<_> = inputs
        .iter()
        .filter(|u| {
            matches!(
                u.shadow.source,
                ShadowSource::Decal(_) | ShadowSource::Footprint
            )
        })
        .collect();
    assert!(
        !blobs.is_empty(),
        "blob shadows must be drawn under unit_render_inputs poses"
    );
    assert_eq!(blobs.len(), visible_inputs.len());
    assert!(
        blobs
            .iter()
            .any(|b| (b.position.x - 12.0).abs() < 0.01 && (b.position.z + 7.0).abs() < 0.01),
        "created unit still casts a blob at snapshot XY"
    );
    assert!(
        blobs.iter().all(|b| b.color[0] == 0.0 && b.color[3] > 0.0),
        "blob shadows are dark discs"
    );
    for (blob, unit) in blobs.iter().zip(visible_inputs.iter()) {
        let ground = snap
            .objects
            .iter()
            .find(|o| o.id == unit.id)
            .unwrap()
            .terrain.ground_height;
        assert!(
            (blob.position.y - ground).abs() < 0.01,
            "blob Y must drape frozen ground_height, not unit altitude: blob={} ground={} unit={}",
            blob.position.y,
            ground,
            unit.position.y
        );
    }
    // W3D mesh lighting has no shadow term; C++ shadows are stencil
    // volumes and projected decals (W3DShadow.cpp), so the forward pass
    // samples no cascade map (asserted by the renderer crate's
    // live_cascade_shadow tests). The blob discs above are that decal pass.
}

#[test]
fn blob_shadow_anchor_follows_interp_remap() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("SelInterpMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("SelUnit")
            .field("Shadow = SHADOW_DECAL")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker()],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");
    let id = logic
        .create_object("SelUnit", Team::USA, Vec3::new(12.0, 0.0, -7.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.display.selection_radius = 9.0;
    }
    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let base = collect_blob_shadows_from_presentation(&snap);
    assert_eq!(base.len(), 1, "grounded infantry needs a contact shadow");
    let shift = Vec3::new(5.0, 0.0, 2.0);
    let blobs = collect_remaining_blob_shadows(&snap, false, &|_, p| p + shift);
    assert_eq!(blobs.len(), base.len());
    for (blended, current) in blobs.iter().zip(base.iter()) {
        assert!((blended.position.x - (current.position.x + 5.0)).abs() < 0.01);
        assert!((blended.position.z - (current.position.z + 2.0)).abs() < 0.01);
        // Disc Y still drapes frozen terrain height, not the blended pose.
        assert!((blended.position.y - current.position.y).abs() < 0.01);
    }
}

#[test]
fn airborne_blob_discs_project_to_terrain() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("AirBlobMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("AirBlobJet")
            .field("Shadow = SHADOW_DECAL")
            .kind_of("AIRCRAFT")
            .health(100.0)],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");

    let id = logic
        .create_object("AirBlobJet", Team::USA, Vec3::new(20.0, 80.0, 15.0))
        .expect("jet");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.airborne_target = true;
    }

    let mut snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    for o in &mut snap.objects {
        if o.id == id {
            o.position.y = 80.0;
            o.terrain.ground_height = 3.5;
            o.terrain.ground_height_from_terrain = true;
        }
    }
    let blobs = collect_blob_shadows_from_presentation(&snap);
    assert_eq!(blobs.len(), 1, "airborne unit still casts a ground disc");
    assert!(
        (blobs[0].position.y - 3.5).abs() < 0.01,
        "airborne blob must sit on terrain, not flight altitude: {:?}",
        blobs[0].position
    );
    assert!(
        (blobs[0].position.x - 20.0).abs() < 0.01 && (blobs[0].position.z - 15.0).abs() < 0.01,
        "blob XZ follows unit XY: {:?}",
        blobs[0].position
    );
}

#[test]
fn blob_discs_hidden_under_fog_and_black_shroud() {
    use crate::fow_rendering::ObjectVisibility;
    use crate::presentation_frame::{
        PresentationDrawableShroudFacts, PresentationObjectShroudStatus,
    };

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("FogBlobMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("FogBlobUnit")
            .field("Shadow = SHADOW_DECAL")
            .kind_of("INFANTRY")
            .health(100.0)
            .walker()],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");

    let _id = logic
        .create_object("FogBlobUnit", Team::USA, Vec3::new(8.0, 0.0, 8.0))
        .expect("unit");

    let mut snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !collect_blob_shadows_from_presentation(&snap).is_empty(),
        "clear unit casts a blob"
    );

    for o in &mut snap.objects {
        o.vision.fow_visibility = ObjectVisibility::VISIBLE;
        o.vision.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
            PresentationObjectShroudStatus::PartialClear,
            false,
        );
    }
    assert!(
        !collect_blob_shadows_from_presentation(&snap).is_empty(),
        "partial-clear still casts a blob"
    );

    for o in &mut snap.objects {
        o.vision.fow_visibility = ObjectVisibility::FOGGED;
        o.vision.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
            PresentationObjectShroudStatus::Fogged,
            false,
        );
    }
    assert!(
        collect_blob_shadows_from_presentation(&snap).is_empty(),
        "fogged units must not cast blob discs"
    );

    for o in &mut snap.objects {
        o.vision.fow_visibility = ObjectVisibility::HIDDEN;
        o.vision.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
            PresentationObjectShroudStatus::Shrouded,
            false,
        );
    }
    assert!(
        collect_blob_shadows_from_presentation(&snap).is_empty(),
        "black-shrouded units must not cast blob discs"
    );

    for o in &mut snap.objects {
        o.vision.fow_visibility = ObjectVisibility::FOGGED;
        o.vision.drawable_shroud = PresentationDrawableShroudFacts::default();
    }
    assert!(
        collect_blob_shadows_from_presentation(&snap).is_empty(),
        "FOW-alpha fog without direct shroud facts must still hide the disc"
    );
}

#[test]
fn tree_draw_with_shadows_disabled_emits_no_shadow_disc() {
    use crate::fixture_content::FixtureObject;

    fn decal_object(name: &str) -> FixtureObject {
        FixtureObject::new(name)
            .field("Shadow = SHADOW_DECAL")
            .health(100.0)
    }

    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            decal_object("DefaultShadowlessTree")
                .module("Draw = W3DTreeDraw Tree\n ModelName = TestTree\nEnd"),
            decal_object("EnabledShadowTree")
                .module("Draw = W3DTreeDraw Tree\n ModelName = TestTree\n DoShadow = Yes\nEnd"),
            decal_object("ModelDecalTree").model("TestTree"),
        ],
    );
    let cfg = golden_skirmish_config("TreeShadowMap");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");

    let default = logic
        .create_object(
            "DefaultShadowlessTree",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("default shadowless tree");
    let enabled = logic
        .create_object("EnabledShadowTree", Team::USA, Vec3::new(30.0, 0.0, 10.0))
        .expect("enabled shadow tree");
    let model = logic
        .create_object("ModelDecalTree", Team::USA, Vec3::new(50.0, 0.0, 10.0))
        .expect("model draw");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let inputs = frame.unit_render_inputs();
    for id in [default, enabled, model] {
        let input = inputs
            .iter()
            .find(|input| input.id == id)
            .expect("render input");
        assert!(input.shadows_enabled && !input.fow_visibility.fully_obscures_drawable());
        assert_eq!(
            input.shadow_type_bits,
            crate::game_logic::host_enum_table_residual::SHADOW_DECAL
        );
    }

    let circles = collect_blob_shadows_from_presentation(&frame);
    let disc_at = |x: f32| {
        circles
            .iter()
            .any(|disc| (disc.position.x - x).abs() < 0.01 && (disc.position.z - 10.0).abs() < 0.01)
    };
    assert!(!disc_at(10.0), "W3DTreeDraw defaults DoShadow to No");
    assert!(
        disc_at(30.0),
        "trees with DoShadow enabled still cast a shadow"
    );
    assert!(disc_at(50.0), "W3DModelDraw has separate decal admission");
}

#[test]
fn blob_discs_hidden_when_use_shadow_decals_off() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("DecalOffBlobMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("DecalOffUnit")
            .field("Shadow = SHADOW_DECAL")
            .kind_of("INFANTRY")
            .health(100.0)
            .walker()],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");
    let _id = logic
        .create_object("DecalOffUnit", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
        .expect("unit");
    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let prev = game_engine::common::global_data::read_safe()
        .map(|g| g.writable.use_shadow_decals)
        .unwrap_or(true);
    let restore = || {
        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = prev;
        }
    };

    if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
        runtime.writable.use_shadow_decals = true;
    }
    assert!(
        !collect_blob_shadows_from_presentation(&snap).is_empty(),
        "2D Shadows on still casts a blob"
    );

    if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
        runtime.writable.use_shadow_decals = false;
    }
    assert!(
        collect_blob_shadows_from_presentation(&snap).is_empty(),
        "C++ addShadow/renderShadows skip unit blobs when !UseShadowDecals"
    );
    restore();
}

#[test]
fn disabling_volume_shadows_does_not_replace_them_with_discs() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("VolBlobMap");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("VolBlobTank")
                .field("Shadow = SHADOW_VOLUME")
                .kind_of("VEHICLE")
                .health(100.0)
                .walker(),
            crate::fixture_content::FixtureObject::new("DecalShadowInfantry")
                .field("Shadow = SHADOW_DECAL")
                .kind_of("INFANTRY")
                .health(100.0),
            crate::fixture_content::FixtureObject::new("NoShadowInfantry")
                .field("Shadow = NONE")
                .kind_of("INFANTRY")
                .health(100.0),
        ],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("config");
    let tank = logic
        .create_object("VolBlobTank", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .unwrap();
    logic
        .create_object("DecalShadowInfantry", Team::USA, Vec3::new(14.0, 0.0, 16.0))
        .unwrap();
    let no_shadow = logic
        .create_object("NoShadowInfantry", Team::USA, Vec3::new(24.0, 0.0, 26.0))
        .unwrap();

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let none = snap
        .unit_render_inputs()
        .into_iter()
        .find(|unit| unit.id == no_shadow)
        .unwrap();
    assert_eq!(
        none.shadow_type_bits,
        crate::game_logic::host_enum_table_residual::SHADOW_NONE,
    );
    let set_volumes = |enabled| {
        let mut runtime = game_engine::common::global_data::write_safe().unwrap();
        runtime.writable.use_shadow_volumes = enabled;
    };
    let previous = game_engine::common::game_lod::use_shadow_volumes();
    set_volumes(true);
    let with_volumes = collect_blob_shadows_from_presentation(&snap);
    set_volumes(false);
    let without_volumes = collect_blob_shadows_from_presentation(&snap);
    set_volumes(previous);

    assert!(volume_shadow_caster_ids(&snap.unit_render_inputs()).contains_key(&tank));
    // SHADOW_DECAL still draws with either stencil setting.
    for decals in [with_volumes, without_volumes] {
        assert_eq!(decals.len(), 1);
        assert_eq!(decals[0].position.x, 14.0);
        assert_eq!(decals[0].position.z, 16.0);
    }
}

#[test]
fn health_bar_disabled_colors_follow_cpp_held_mask() {
    // Drawable.cpp:3872 exempts DISABLED_HELD, not DISABLED_FREEFALL.
    use crate::game_logic::{KindOf, ThingTemplate};
    game_engine::common::ini::ini_game_data::init_global_data();
    super::force_retail_game_data_probe_for_tests(1);
    game_engine::common::ini::get_global_data()
        .expect("GameData")
        .write()
        .diagnostics.show_object_health = true;

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("HeldHealthColorUnit");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic
        .create_object("HeldHealthColorUnit", Team::USA, Vec3::ZERO)
        .expect("unit");
    let view = Mat4::look_at_rh(Vec3::new(0.0, 30.0, 80.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(1.0, 640.0 / 384.0, 1.0, 800.0);

    for (held, freefall, emp, construction, expected) in [
        (true, false, false, false, [0.25, 1.0, 0.0]),
        (false, true, false, false, [0.0, 0.75, 1.0]),
        (true, true, false, false, [0.25, 1.0, 0.0]),
        (true, false, true, false, [0.25, 1.0, 0.0]),
        (false, false, true, false, [0.0, 0.75, 1.0]),
        (true, false, false, true, [0.0, 0.75, 1.0]),
    ] {
        let object = logic.host_object_mut(id).expect("unit");
        object.status.selected = true;
        object.active_body_ledger.health.current = 75.0;
        object.active_body_ledger.health.maximum = 100.0;
        object.status.disabled.held = held;
        object.status.disabled.freefall = freefall;
        object.status.disabled.emp = emp;
        object.status.under_construction = construction;
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(frame.objects[0].disables.held, held);
        let mut encoded = serde_json::to_value(&frame.objects[0]).expect("encode frame object");
        let restored: crate::presentation_frame::RenderableObject =
            serde_json::from_value(encoded.clone()).expect("decode held fact");
        assert_eq!(restored.disables.held, held);
        encoded.as_object_mut().unwrap().remove("disabled_held");
        let older: crate::presentation_frame::RenderableObject =
            serde_json::from_value(encoded).expect("older JSON frame object");
        assert!(!older.disables.held, "missing held fact defaults inactive");
        let (packed, selected_bars) = pack_health_bar_quads(
            &frame,
            SelectionView {
                view_proj: proj * view,
                display_size: (640.0, 480.0),
                camera_zoom: 1.0,
            },
            (0.0, 0.0, 640.0, 384.0),
            None,
            &|_, p| p,
        );
        assert_eq!(selected_bars, 1);
        assert_eq!(packed.len(), 40, "one outlined health bar");
        let fill = &packed[packed.len() - 8..];
        for channel in 0..3 {
            assert!(
                (fill[channel + 4] - expected[channel]).abs() < 0.01,
                "held={held} freefall={freefall} emp={emp} construction={construction}: \
                 fill RGB {:?}, expected {expected:?}",
                &fill[4..7]
            );
        }
    }
    super::force_retail_game_data_probe_for_tests(0);
}

#[test]
fn health_bar_packs_cpp_quads_when_gate_open() {
    // C++ Drawable::drawHealthBar (`Drawable.cpp:3825-3937`): one open-rect
    // outline + inset fill per selected OR moused-over drawable
    // (`:3834-3835`), gated on TheGlobalData->m_showObjectHealth.
    use crate::game_logic::{KindOf, ThingTemplate};
    game_engine::common::ini::ini_game_data::init_global_data();
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("SelHpUnit");
    t.set_health(80.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("SelHpUnit".into(), t);
    let mut other = ThingTemplate::new("HoverHpUnit");
    other.set_health(90.0);
    other.add_kind_of(KindOf::Infantry);
    other.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("HoverHpUnit".into(), other);
    let id = logic
        .create_object("SelHpUnit", Team::USA, Vec3::new(12.0, 4.0, -7.0))
        .expect("unit");
    let hover_id = logic
        .create_object("HoverHpUnit", Team::USA, Vec3::new(24.0, 4.0, -14.0))
        .expect("hover unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.display.selection_radius = 6.0;
        o.active_body_ledger.health.current = 60.0;
        o.active_body_ledger.health.maximum = 80.0;
    }
    if let Some(o) = logic.host_object_mut(hover_id) {
        o.active_body_ledger.health.current = 45.0;
        o.active_body_ledger.health.maximum = 90.0;
    }
    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let view = Mat4::look_at_rh(
        Vec3::new(12.0, 30.0, 40.0),
        Vec3::new(12.0, 4.0, -7.0),
        Vec3::Y,
    );
    let proj = Mat4::perspective_rh(1.0, 640.0 / 384.0, 1.0, 800.0);
    let pack = |snap: &PresentationFrame, hover| {
        pack_health_bar_quads(
            snap,
            SelectionView {
                view_proj: proj * view,
                display_size: (640.0, 480.0),
                camera_zoom: 1.0,
            },
            (0.0, 0.0, 640.0, 384.0),
            hover,
            &|_, p| p,
        )
    };

    // Gate closed: authored No with a GameData source present (C++
    // GlobalData.cpp:795 default stays FALSE only when authored).
    super::force_retail_game_data_probe_for_tests(1);
    if let Some(data) = game_engine::common::ini::get_global_data() {
        data.write().diagnostics.show_object_health = false;
    }
    assert!(pack(&snap, None).0.is_empty());

    // Gate open: outline (4 quads) + fill (1 quad) = 5 instances
    // x 8 floats = 40 floats for the selected unit alone.
    if let Some(data) = game_engine::common::ini::get_global_data() {
        data.write().diagnostics.show_object_health = true;
    }
    let (verts, selected_bars) = pack(&snap, None);
    assert_eq!(selected_bars, 1);
    assert_eq!(verts.len(), 40, "outline 4 + fill 1 quads, 8 floats each");
    // Moving the same viewport to the right of a left-hand HUD must
    // translate every vertex once, preserving bar dimensions and color.
    let (shifted, _) = pack_health_bar_quads(
        &snap,
        SelectionView {
            view_proj: proj * view,
            display_size: (768.0, 480.0),
            camera_zoom: 1.0,
        },
        (128.0, 0.0, 640.0, 384.0),
        None,
        &|_, p| p,
    );
    assert_eq!(shifted.len(), verts.len());
    for (a, b) in verts.chunks_exact(8).zip(shifted.chunks_exact(8)) {
        let translated_x = (b[0] + 1.0) * 384.0 - (a[0] + 1.0) * 320.0;
        assert!((translated_x - 128.0).abs() < 0.001);
        assert_eq!(a[1], b[1]);
        assert!(((b[2] + 1.0) * 384.0 - (a[2] + 1.0) * 320.0 - 128.0).abs() < 0.001);
        assert_eq!(&a[3..], &b[3..]);
    }
    // C++ Object::getHealthBoxPosition uses authored height, never bar width.
    let object = snap.objects.iter().find(|object| object.id == id).unwrap();
    let anchor = object.position + Vec3::Y * object.bounds.health_box_z_offset;
    let clip = proj * view * anchor.extend(1.0);
    let expected_top = (1.0 - (clip.y / clip.w * 0.5 + 0.5)) * 384.0 - 1.5;
    let actual_top = (1.0 - verts[3]) * 0.5 * 480.0;
    assert!(
        (actual_top - expected_top).abs() < 0.01,
        "bar must use frozen health-box height: got {actual_top}, expected {expected_top}"
    );
    // ratio 0.75 → red = 1−((0.75−0.5)/0.5) = 0.5, green = 1; the
    // not-DAMAGED modulation (`Drawable.cpp:3908-3912`) halves red and
    // averages green → fill (0.25, 1.0, 0).
    let fill = &verts[verts.len() - 8..];
    assert!((fill[4] - 0.25).abs() < 0.01, "fill red {}", fill[4]);
    assert!((fill[5] - 1.0).abs() < 0.01, "fill green {}", fill[5]);
    assert!(fill[6].abs() < 0.01, "health bars carry no blue");

    // Width follows C++ 1/zoom without changing the authored height.
    for zoom in [0.5, 1.0, 1.3] {
        let (packed, selected_bars) = pack_health_bar_quads(
            &snap,
            SelectionView {
                view_proj: proj * view,
                display_size: (640.0, 480.0),
                camera_zoom: zoom,
            },
            (0.0, 0.0, 640.0, 384.0),
            None,
            &|_, p| p,
        );
        assert_eq!(selected_bars, 1);
        let width = (packed[2] - packed[0]) * 0.5 * 640.0;
        assert!((width - object.bounds.health_box_width / zoom).abs() < 0.01);
        let top = (1.0 - packed[3]) * 0.5 * 480.0;
        assert!((top - expected_top).abs() < 0.01);
    }
    // C++ IGNORED_IN_GUI dimensions are zero, and offscreen anchors fail
    // computeHealthRegion rather than painting partial bars at the edge.
    let mut no_bar = snap.clone();
    no_bar
        .objects
        .iter_mut()
        .find(|o| o.id == id)
        .unwrap()
        .bounds.health_box_width = 0.0;
    assert!(pack(&no_bar, None).0.is_empty());
    let mut offscreen = snap.clone();
    offscreen
        .objects
        .iter_mut()
        .find(|o| o.id == id)
        .unwrap()
        .position
        .x += 10_000.0;
    assert!(pack(&offscreen, None).0.is_empty());
    // Contract (d): a hovered NON-selected unit gets its own bar quad set
    // (Drawable.cpp:3834-3835 moused-over branch).
    let (verts, selected_bars) = pack(&snap, Some(hover_id.0));
    assert_eq!(selected_bars, 1);
    assert_eq!(
        verts.len(),
        80,
        "selected + hovered units each pack 5 quads"
    );

    // Hover alone still shows one bar when nothing is selected.
    let mut hover_only = snap.clone();
    {
        let sel = hover_only
            .objects
            .iter_mut()
            .find(|o| o.id == id)
            .expect("selected row");
        sel.selected = false;
    }
    let (hover_vertices, selected_bars) = pack(&hover_only, Some(hover_id.0));
    assert_eq!(selected_bars, 0);
    assert_eq!(hover_vertices.len(), 40, "hover-only unit keeps its bar");

    // Clearing the mouseover (INVALID_DRAWABLE_ID) removes the hover bar.
    assert!(pack(&hover_only, None).0.is_empty());

    let mut modern = snap.clone();
    modern.apply_display_preferences(3, false, false);
    assert!(pack(&modern, None).0.is_empty());
    assert_eq!(pack(&modern, Some(hover_id.0)).0.len(), 40);
    let mut hidden = modern.clone();
    hidden
        .objects
        .iter_mut()
        .find(|o| o.id == hover_id)
        .unwrap()
        .drawable_hidden = true;
    assert!(pack(&hidden, Some(hover_id.0)).0.is_empty());
    assert!(pack(&modern, Some(u32::MAX)).0.is_empty());
    let mut fogged = modern.clone();
    fogged
        .objects
        .iter_mut()
        .find(|o| o.id == hover_id)
        .unwrap()
        .vision.fow_visibility = crate::fow_rendering::ObjectVisibility::FOGGED;
    assert!(pack(&fogged, Some(hover_id.0)).0.is_empty());
    modern.apply_display_preferences(1, true, false);
    assert_eq!(pack(&modern, None).0.len(), 80);
    let row = modern
        .objects
        .iter_mut()
        .find(|o| o.id == hover_id)
        .unwrap();
    row.health_current = row.health_max;
    assert_eq!(pack(&modern, None).0.len(), 40);
    modern.apply_display_preferences(2, true, false);
    assert_eq!(pack(&modern, None).0.len(), 80);
    modern
        .objects
        .iter_mut()
        .find(|o| o.id == hover_id)
        .unwrap()
        .vision.fow_visibility = crate::fow_rendering::ObjectVisibility::FOGGED;
    assert_eq!(pack(&modern, None).0.len(), 40);

    assert_eq!(
        pack(&modern, Some(hover_id.0)).0.len(),
        40,
        "stale hover cannot reveal fogged objects"
    );

    // Retail default: an install whose boot lacks the GameData block
    // falls open to the shipped `ShowObjectHealth = Yes`
    // (GameData.ini:25 / INIZH GameData.ini:31835).
    if let Some(data) = game_engine::common::ini::get_global_data() {
        data.write().diagnostics.show_object_health = false;
    }
    super::force_retail_game_data_probe_for_tests(2);
    assert_eq!(
        pack(&snap, None).0.len(),
        40,
        "absent GameData block must fail open to the retail default"
    );

    // Restore shared state for other tests.
    super::force_retail_game_data_probe_for_tests(0);
    if let Some(data) = game_engine::common::ini::get_global_data() {
        data.write().diagnostics.show_object_health = false;
    }
}

#[test]
fn show_object_health_default_follows_retail_when_game_data_block_absent() {
    // Parsed Yes always wins; parsed No only survives a present GameData
    // source; an absent block (or absent global) fails open to the
    // retail `ShowObjectHealth = Yes` default.
    assert!(super::resolve_show_object_health(Some(true), false));
    assert!(super::resolve_show_object_health(Some(true), true));
    assert!(
        super::resolve_show_object_health(Some(false), false),
        "no GameData source → retail default Yes (GameData.ini:25)"
    );
    assert!(
        !super::resolve_show_object_health(Some(false), true),
        "authored No stays closed (Drawable.cpp:3834 gate)"
    );
    assert!(super::resolve_show_object_health(None, false));
    assert!(super::resolve_show_object_health(None, true));
}
