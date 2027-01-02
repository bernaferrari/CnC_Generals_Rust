use super::*;
use game_engine::common::system::radar::{Coord3D as RadarPosition, RadarEventType, RadarSystem};

fn lines(ui: &InGameUi) -> Vec<&str> {
    ui.hud_messages().iter().map(|line| line.text.as_str()).collect()
}

#[test]
fn repeated_messages_share_one_counted_line() {
    let mut ui = InGameUi::default();
    for text in ["Unit lost", "Base attacked", "Unit lost", "Unit lost"] {
        ui.push_hud_message_at(text.into(), 0);
    }
    assert_eq!(lines(&ui), ["Base attacked", "Unit lost x3"]);
}

#[test]
fn the_message_list_keeps_the_newest_lines_until_they_fade() {
    let mut ui = InGameUi::default();
    for number in 0..MAX_MESSAGES + 2 {
        ui.push_hud_message_at(number.to_string(), 0);
    }
    assert_eq!(lines(&ui), ["2", "3", "4", "5", "6", "7"]);
    ui.expire_hud_messages(400);
    assert!(lines(&ui).is_empty());
}

#[test]
fn in_game_ui_message_reads_its_owning_client_catalog() {
    let path = std::env::temp_dir()
        .join(format!("ingame_ui_owned_text_{}.str", std::process::id()));
    std::fs::write(&path, "SCIENCE:GeneralName\n\"Owned General\"\nEND\n").expect("write str");
    let mut catalog = GameText::default();
    catalog.load_map_strings(&path).expect("load str");
    let _ = std::fs::remove_file(&path);

    let mut owner = InGameUi::default();
    owner.admit_game_text(Arc::new(std::sync::RwLock::new(catalog)));
    let mut peer = InGameUi::default();
    assert_eq!(owner.game_text("SCIENCE:GeneralName"), ("Owned General".to_string(), true));
    assert_eq!(
        peer.game_text("SCIENCE:GeneralName"),
        ("MISSING: 'SCIENCE:GeneralName'".to_string(), false)
    );
    owner.message("SCIENCE:GeneralName", 0);
    peer.message("SCIENCE:GeneralName", 0);
    assert_eq!(lines(&owner), ["Owned General"]);
    assert_eq!(lines(&peer), ["SCIENCE:GeneralName"]);
}

#[test]
fn in_game_ui_reset_keeps_another_instances_tooltip_deadline() {
    crate::test_support::ensure_ambient_host();
    let mut first = InGameUi::default();
    let mut second = InGameUi::default();
    first.disable_tooltips_until(99);
    second.disable_tooltips_until(177);

    first.reset().unwrap();
    assert_eq!(first.tooltips_disabled_until, 0);
    assert_eq!(second.tooltips_disabled_until, 177);

    first.disable_tooltips_until(231);
    second.reset().unwrap();
    assert_eq!(first.tooltips_disabled_until, 231);
    assert_eq!(second.tooltips_disabled_until, 0);
}

#[test]
fn a_reset_drops_the_request_of_this_client_only() {
    crate::test_support::ensure_ambient_host();
    let mut a = InGameUi::default();
    let mut b = InGameUi::default();
    a.toggle_purchase_science();
    b.toggle_purchase_science();
    b.clear_runtime_state();
    assert_eq!(a.promotion_screen_request, Some(PromotionScreenRequest::Toggle));
    assert_eq!(b.promotion_screen_request, None);
}

#[test]
fn radar_draw_admits_chirp_once_and_acks_only_supplied_owner() {
    crate::test_support::ensure_ambient_host();
    let mut ui = InGameUi::default();
    let mut first = RadarSystem::new();
    let mut second = RadarSystem::new();
    let position = RadarPosition::new(0.5, 0.5, 0.0);
    first.create_event(&position, RadarEventType::Information, 1.0);
    second.create_event(&position, RadarEventType::Information, 1.0);
    let frozen = Arc::new(first.presentation());
    ui.set_radar_presentation(frozen.clone());
    assert_eq!(ui.admit_radar_draw(&frozen), 1);
    assert_eq!(ui.admit_radar_draw(&frozen), 0);
    let acknowledgments = ui.take_radar_acknowledgments();
    assert_eq!(acknowledgments.len(), 1);
    for (identity, events) in acknowledgments {
        second.acknowledge_presented_events(&identity, &events);
        first.acknowledge_presented_events(&identity, &events);
    }
    assert!(first.presentation().draw_events()[0].sound_played);
    assert!(!second.presentation().draw_events()[0].sound_played);
    let other = Arc::new(second.presentation());
    ui.set_radar_presentation(other.clone());
    assert_eq!(ui.admit_radar_draw(&frozen), 0);
    assert_eq!(ui.admit_radar_draw(&other), 1);
}

#[test]
fn radar_beacon_is_acknowledged_without_chirp() {
    crate::test_support::ensure_ambient_host();
    let mut ui = InGameUi::default();
    let mut radar = RadarSystem::new();
    radar.create_event(
        &RadarPosition::new(0.5, 0.5, 0.0),
        RadarEventType::BeaconPulse,
        1.0,
    );
    let frozen = Arc::new(radar.presentation());
    ui.set_radar_presentation(frozen.clone());
    assert_eq!(ui.admit_radar_draw(&frozen), 0);
    assert_eq!(ui.take_radar_acknowledgments().len(), 1);
}
