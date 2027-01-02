use super::*;

#[test]
fn receiving_logic_expiry_keeps_client_flash_clock_independent() {
    crate::test_support::ensure_ambient_host();
    let mut drawable = BasicDrawable::new(DrawableId(90_101));
    drawable.set_expiration_frame(4);
    drawable.color_flash(Vector3::new(1.0, 0.0, 0.0), 2);
    drawable.fade_out(8);
    drawable.set_current_frame(30);
    drawable.update(0.0, 3);
    assert_eq!(drawable.tint.flash_count, 1);
    assert_eq!(drawable.time_elapsed_fade(), 1);
    assert!(!drawable.is_expired(3));

    drawable.set_current_frame(45);
    drawable.update(0.0, 4);
    assert_eq!(
        drawable.tint.flash_count, 1,
        "Logic expiry returns before the scheduled Client flash"
    );
    assert_eq!(
        drawable.time_elapsed_fade(),
        2,
        "fade still precedes expiry"
    );
    assert!(drawable.is_expired(4));

    let mut peer = BasicDrawable::new(DrawableId(90_101));
    peer.set_expiration_frame(4);
    peer.color_flash(Vector3::new(1.0, 0.0, 0.0), 2);
    peer.set_current_frame(3);
    peer.update(0.0, 30);
    assert_eq!(peer.tint.flash_count, 2);
    assert!(peer.is_expired(30));
    assert_eq!(drawable.tint.flash_count, 1);
}

#[test]
fn receiving_expiry_preserves_raw_unsigned_deadline_semantics() {
    crate::test_support::ensure_ambient_host();
    let mut drawable = BasicDrawable::new(DrawableId(90_102));
    drawable.set_expiration_frame(0);
    assert!(!drawable.is_expired(0));
    assert!(!drawable.is_expired(u32::MAX));
    drawable.set_expiration_frame(u32::MAX);
    assert!(!drawable.is_expired(u32::MAX - 1));
    assert!(drawable.is_expired(u32::MAX));
    assert!(!drawable.is_expired(u32::MAX.wrapping_add(1)));
    assert!(!Drawable::is_expired(&drawable, 0));
    assert!(Drawable::is_expired(&drawable, u32::MAX));
}

#[test]
fn restored_icons_use_logic_deadlines_even_when_client_frames_run_ahead() {
    crate::test_support::ensure_ambient_host();
    let mut drawable = BasicDrawable::new(DrawableId(90_103));
    let mut visuals = drawable.capture_xfer_visuals();
    visuals.overlay_icons = vec![
        ("DefaultHeal".into(), 0, "Heal".into(), 1),
        ("BombTimed".into(), 25, "Countdown".into(), 2),
        ("Emoticon".into(), 25, "Signal".into(), 3),
    ];
    drawable.apply_xfer_visuals(&visuals);
    drawable.set_current_frame(70);
    drawable.update(0.0, 24);
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
    drawable.update(0.0, 25);
    visuals.overlay_icons.remove(1);
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
    drawable.update(0.0, 26);
    visuals.overlay_icons.pop();
    assert_eq!(drawable.capture_xfer_visuals().overlay_icons, visuals.overlay_icons);
}

#[test]
fn repeated_overlay_keeps_restored_emoticon_and_uses_the_observed_game_clock() {
    use crate::core::game_client::presentation_fixture::overlay_subject;
    use game_engine::common::ascii_string::AsciiString;
    use game_engine::common::ini::Anim2DTemplate;
    use std::sync::Arc;

    crate::test_support::ensure_ambient_host();
    let mut drawable = BasicDrawable::new(DrawableId(90_104));
    drawable.set_current_frame(500);
    let mut template = Anim2DTemplate::new(AsciiString::from("Signal"));
    template.allocate_images(4);
    let icon = Anim2DIcon::new(
        Arc::new(parking_lot::RwLock::new(template)),
        None,
        &mut Default::default(),
    );
    let mut started = drawable.capture_xfer_visuals();
    started.overlay_icons = vec![("Emoticon".into(), 5, "Signal".into(), 2)];
    drop(icon);
    drawable.apply_xfer_visuals(&started);
    let mut overlay = crate::core::PresentationDrawableSync {
        draw_logic_frame: 33,
        emoticon_name: "Signal".into(),
        emoticon_frames_left: 7,
        ..overlay_subject()
    };
    drawable.apply_presentation_overlay(&overlay, None);
    overlay.draw_logic_frame += 1;
    overlay.emoticon_frames_left -= 1;
    drawable.apply_presentation_overlay(&overlay, None);
    let info = drawable.get_icon_info_mut();
    assert_eq!(info.keep_till_frame[&IconType::Emoticon], 40);
    assert_eq!(
        drawable.capture_xfer_visuals().overlay_icons,
        [("Emoticon".into(), 40, "Signal".into(), 2)]
    );
}
