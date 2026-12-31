use super::*;
use crate::game_logic::{KindOf, Object, Team, ThingTemplate};
use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

const ID: ObjectId = ObjectId(8101);

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("DrawableActor");
    template.add_kind_of(KindOf::Immobile);
    world.add_object(Object::new(template, ID, Team::USA));
    world
}

fn round_trip(world: &mut GameLogic) -> WorldSnapshot {
    let builder = SnapshotBuilder::default();
    let snapshot = builder.create_world_snapshot(world).unwrap();
    let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    builder.restore_from_snapshot(&decoded, world).unwrap();
    decoded
}

#[test]
fn late_fades_resume_at_the_same_opacity_and_finish_on_the_same_frame() {
    for fade_in in [true, false] {
        let mut world = world();
        world.set_current_frame(1000);
        let actor = world.host_object_mut(ID).unwrap();
        if fade_in {
            actor.start_drawable_fade_in(30, 1000);
        } else {
            actor.start_drawable_fade_out(30, 1000);
        }
        world.set_current_frame(1010);
        let samples = |world: &GameLogic| {
            let actor = world.host_object(ID).unwrap();
            [1010, 1011, 1029, 1030, 1031].map(|frame| actor.drawable_fade_opacity(frame))
        };
        let expected = samples(&world);
        let saved = round_trip(&mut world);
        assert_eq!(saved.world_runtime.drawable_xfer[0].time_elapsed_fade, 10);
        assert_eq!(world.get_frame(), 1010);
        assert_eq!(samples(&world), expected);
    }
}

#[test]
fn revoking_stealth_discards_the_restored_pulse_even_at_the_same_base() {
    let mut world = world();
    let mut saved = capture_world_runtime(&world);
    saved.drawable_xfer = vec![DrawableXferPersist {
        object_id: ID.0,
        stealth_opacity: 1.0,
        effective_stealth_opacity: 0.75,
        expiration_date: 200,
        ..Default::default()
    }];
    restore_world_runtime(&saved, &mut world).unwrap();
    assert_eq!(capture_world_runtime(&world).drawable_xfer[0].effective_stealth_opacity, 0.75);
    world.host_object_mut(ID).unwrap().revoke_grant_stealth();
    assert_eq!(round_trip(&mut world).world_runtime.drawable_xfer[0].effective_stealth_opacity, 1.0);
}

#[test]
fn rate_only_drawables_keep_their_motion_block_without_a_client() {
    for acceleration in [false, true] {
        let mut world = world();
        let state = &mut world
            .host_object_mut(ID)
            .unwrap()
            .display
            .appearance
            .saved_drawable;
        if acceleration {
            state.loco_accel_roll_rate = -0.5;
        } else {
            state.loco_pitch_rate = 0.25;
        }
        let mut expected = state.clone();
        expected.has_loco_info = true;
        let saved = round_trip(&mut world);
        assert!(saved.world_runtime.drawable_xfer[0].has_loco_info);
        assert_eq!(
            world
                .host_object(ID)
                .unwrap()
                .display
                .appearance
                .saved_drawable,
            expected
        );
    }
}

#[cfg(feature = "game_client")]
#[test]
fn pending_stealth_clear_overrides_the_previous_client_pass_after_load() {
    use game_client::core::game_client::{DrawableId, GameClient};
    use game_client::drawable::BasicDrawable;

    let mut playing = world();
    let mut client = GameClient::new().unwrap();
    let mut drawable = BasicDrawable::new(DrawableId(0));
    drawable.set_second_material_pass_opacity(0.75);
    let id = client.register_drawable(Box::new(drawable)).unwrap();
    client.bind_drawable_to_object(id, ID.0).unwrap();
    playing
        .host_object_mut(ID)
        .unwrap()
        .queue_changed_stealth_material(0, false);

    let builder = SnapshotBuilder::default();
    let saved = builder
        .create_world_snapshot_with_client(&playing, &client)
        .unwrap();
    let decoded = WorldSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    let mut candidate = world();
    builder
        .restore_from_snapshot(&decoded, &mut candidate)
        .unwrap();
    assert_eq!(
        candidate
            .host_object(ID)
            .unwrap()
            .pending_second_material_pass(),
        Some(0.0)
    );
    assert_eq!(
        client
            .capture_drawable_xfer_visuals(ID.0)
            .unwrap()
            .heat_vision_opacity,
        0.75
    );
    apply_drawable_xfer_to_client(
        &decoded.world_runtime.drawable_xfer,
        &candidate,
        &mut client,
        false,
    );
    assert_eq!(
        client
            .capture_drawable_xfer_visuals(ID.0)
            .unwrap()
            .heat_vision_opacity,
        0.0
    );
    candidate
        .host_object_mut(ID)
        .unwrap()
        .acknowledge_second_material_pass(0.0);
    assert!(
        capture_world_runtime_with_client(&candidate, &client)
            .drawable_xfer
            .is_empty()
    );
}

#[cfg(feature = "game_client")]
#[test]
fn client_preserves_allocated_zero_motion_and_effective_stealth_independently() {
    use game_client::core::game_client::{DrawableId, GameClient};
    use game_client::drawable::BasicDrawable;

    for (has_loco, effective_opacity) in [(true, 1.0), (false, 0.75)] {
        let mut client = GameClient::new().unwrap();
        let mut drawable = BasicDrawable::new(DrawableId(0));
        let mut visuals = drawable.capture_xfer_visuals();
        visuals.has_loco = has_loco;
        visuals.effective_stealth_opacity = effective_opacity;
        drawable.apply_xfer_visuals(&visuals);
        let id = client.register_drawable(Box::new(drawable)).unwrap();
        client.bind_drawable_to_object(id, ID.0).unwrap();
        let saved = capture_world_runtime_with_client(&world(), &client);
        let row = &saved.drawable_xfer[0];
        assert_eq!(row.has_loco_info, has_loco);
        assert_eq!(row.effective_stealth_opacity, effective_opacity);

        let mut headless = world();
        restore_world_runtime(&saved, &mut headless).unwrap();
        let resaved = round_trip(&mut headless);
        let row = &resaved.world_runtime.drawable_xfer[0];
        assert_eq!(row.has_loco_info, has_loco);
        assert_eq!(row.stealth_opacity, 1.0);
        assert_eq!(row.effective_stealth_opacity, effective_opacity);
        headless
            .host_object_mut(ID)
            .unwrap()
            .display
            .appearance
            .camo_friendly_opacity = 0.25;
        assert_eq!(
            capture_world_runtime(&headless).drawable_xfer[0].effective_stealth_opacity,
            0.25
        );
    }
}

#[cfg(feature = "game_client")]
#[test]
fn live_client_replaces_saved_icon_deadlines_even_when_the_last_icon_expires() {
    use game_client::core::game_client::{DrawableId, GameClient};
    use game_client::drawable::BasicDrawable;

    let mut world = world();
    let mut client = GameClient::new().unwrap();
    let mut drawable = BasicDrawable::new(DrawableId(0));
    let mut visuals = drawable.capture_xfer_visuals();
    visuals.overlay_icons = vec![
        ("CarBomb".into(), 150, "CarBomb".into(), 0),
        ("DefaultHeal".into(), 125, "DefaultHeal".into(), 0),
    ];
    drawable.apply_xfer_visuals(&visuals);
    let id = client.register_drawable(Box::new(drawable)).unwrap();
    client.bind_drawable_to_object(id, ID.0).unwrap();
    let saved = capture_world_runtime_with_client(&world, &client);
    let icons = &saved.drawable_xfer[0].overlay_icons;
    assert_eq!(icons[0].name, "DefaultHeal");
    assert_eq!(icons[1].name, "CarBomb");
    restore_world_runtime(&saved, &mut world).unwrap();
    assert_eq!(
        &capture_world_runtime(&world).drawable_xfer[0].overlay_icons,
        icons
    );

    let mut cleared = GameClient::new().unwrap();
    let id = cleared
        .register_drawable(Box::new(BasicDrawable::new(DrawableId(0))))
        .unwrap();
    cleared.bind_drawable_to_object(id, ID.0).unwrap();
    let resaved = capture_world_runtime_with_client(&world, &cleared);
    assert!(
        resaved
            .drawable_xfer
            .iter()
            .all(|row| row.overlay_icons.is_empty())
    );
}

#[cfg(feature = "game_client")]
#[test]
fn live_icons_keep_animation_identity_with_and_without_a_deadline() {
    use game_client::drawable::drawable::Anim2DIcon;
    use game_client::drawable::{BasicDrawable, DrawableId, IconType};
    use game_engine::common::ascii_string::AsciiString;
    use game_engine::common::ini::Anim2DTemplate;
    use std::sync::Arc;

    let mut drawable = BasicDrawable::new(DrawableId(0));
    let mut template = Anim2DTemplate::new(AsciiString::from("MedicPulse"));
    template.allocate_images(4);
    let icon = Anim2DIcon::new(
        Arc::new(parking_lot::RwLock::new(template)),
        None,
        &mut Default::default(),
    );
    // hud_icon_for_draw installs the animation without a keep frame.
    drawable.get_icon_info_mut().icons.insert(IconType::DefaultHeal, Arc::new(icon));
    let mut visuals = drawable.capture_xfer_visuals();
    assert_eq!(visuals.overlay_icons, [("DefaultHeal".into(), 0, "MedicPulse".into(), 0)]);
    visuals.overlay_icons = vec![("Emoticon".into(), 25, "Signal".into(), 3)];
    drawable.apply_xfer_visuals(&visuals);
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
    drawable.get_icon_info_mut().update(24);
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
    drawable.get_icon_info_mut().update(25);
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
    drawable.get_icon_info_mut().update(26);
    assert!(drawable.capture_xfer_visuals().overlay_icons.is_empty());
}

#[test]
fn malformed_drawable_records_fail_before_replacing_the_live_world() {
    let mut source = world();
    source.set_current_frame(250);
    source.host_object_mut(ID).unwrap().start_drawable_fade_in(20, 234);
    let builder = SnapshotBuilder::default();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let original = saved.world_runtime.drawable_xfer[0].clone();
    let mut receiving = world();
    receiving.set_current_frame(97);
    for failure in [
        "duplicate", "foreign", "mode", "duration", "elapsed", "opacity", "icon", "duplicate icon",
    ] {
        let mut row = original.clone();
        match failure {
            "foreign" => row.object_id += 1,
            "mode" => row.fade_mode = 7,
            "duration" => row.time_to_fade = 0,
            "elapsed" => row.time_elapsed_fade = 21,
            "opacity" => row.explicit_opacity = f32::NAN,
            "icon" | "duplicate icon" => {
                let icon = crate::game_logic::DrawableOverlayIcon {
                    name: "Emoticon".into(),
                    template_name: "Signal".into(),
                    ..Default::default()
                };
                row.overlay_icons = vec![icon.clone(), icon];
                if failure == "icon" {
                    row.overlay_icons.truncate(1);
                    row.overlay_icons[0].anim_frame = u32::MAX;
                }
            }
            _ => {}
        }
        saved.world_runtime.drawable_xfer = vec![row];
        if failure == "duplicate" {
            saved.world_runtime.drawable_xfer.push(original.clone());
        }
        let malformed = generals_save::codec::encode(&saved).unwrap();
        assert!(WorldSnapshot::from_bytes(&malformed).is_err(), "decoded {failure}");
        assert!(builder.restore_from_snapshot(&saved, &mut receiving).is_err(), "admitted {failure}");
        assert_eq!(receiving.get_frame(), 97);
        assert_eq!(receiving.host_object(ID).unwrap().drawable_fade_opacity(97), 1.);
    }
}

#[cfg(feature = "game_client")]
#[test]
fn compact_visual_restore_resets_stale_motion_and_material_overlay() {
    use game_client::drawable::{BasicDrawable, DrawableId};

    let mut receiving = BasicDrawable::new(DrawableId(1));
    let mut old = receiving.capture_xfer_visuals();
    old.has_loco = true;
    old.loco_pitch = 0.25;
    receiving.apply_xfer_visuals(&old);
    receiving.set_second_material_pass_opacity(0.75);
    let fresh = BasicDrawable::new(DrawableId(2)).capture_xfer_visuals();
    receiving.apply_xfer_visuals(&fresh);
    assert_eq!(receiving.overlay_data.second_material_pass_opacity, 0.);
    assert!(!receiving.capture_xfer_visuals().has_loco);
}

#[test]
fn drawable_transfer_preserves_one_ulp_below_default_opacity() {
    let mut world = world();
    let opacity = f32::from_bits(1f32.to_bits() - 1);
    world.host_object_mut(ID).unwrap().display.appearance.drawable_explicit_opacity = opacity;
    round_trip(&mut world);
    assert_eq!(world.host_object(ID).unwrap().display.appearance.drawable_explicit_opacity, opacity);
}
