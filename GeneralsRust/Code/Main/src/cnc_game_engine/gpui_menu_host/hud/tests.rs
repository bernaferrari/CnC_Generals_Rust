use super::*;

#[test]
fn retained_artwork_defers_one_miss_until_the_next_decode_budget() {
    let mut art = HudArt::default();
    assert!(!art.take_decode("Dozer", None));
    assert!(!art.take_decode("Promotion", None));
    let request = art.pending_image.take().unwrap();
    assert_eq!(request, "Dozer");
    let mut available = true;
    assert!(art.take_decode(&request, Some(&mut available)));
    assert!(!art.take_decode("Promotion", Some(&mut available)));
    assert!(art.pending_image.is_none());
    assert!(!art.take_decode("Promotion", None));
    assert_eq!(art.pending_image.as_deref(), Some("Promotion"));
}

#[test]
fn briefing_moves_finished_orders_to_the_log_without_merging_distinct_tasks() {
    let entries = [
        "MISSION OBJECTIVE #1: \n First",
        "MISSION OBJECTIVE #2: \n Second",
        "MISSION OBJECTIVE #1 Accomplished",
        "MISSION OBJECTIVE #2: \n Accomplished",
        "MISSION OBJECTIVE #1: \n New order",
        "MISSION OBJECTIVE: \n Third",
        "MISSION OBJECTIVE: \n Fourth",
        "INCOMING TRANSMISSION: \n Report",
    ]
    .map(String::from);
    let (orders, reports) = MissionBriefing::sections(&entries);
    assert_eq!(orders, [6, 5, 4].map(|i| entries[i].as_str()));
    assert_eq!(reports, [7, 3, 2, 1, 0].map(|i| entries[i].as_str()));
    assert_eq!(MissionBriefing::sections(&entries[..4]).0.len(), 0);
}

#[test]
fn communicator_close_has_equal_insets() {
    let (width, footer) = communicator_frame(&Rect(8, 5, 950, 528), &Rect(800, 491, 146, 36));
    assert_eq!(width - (800. + 146. - 8.), 6.);
    assert_eq!(footer, 36. + 2. * 6.);
}

#[test]
fn hud_text_scales_in_logical_points_only_on_large_displays() {
    assert_eq!(hud_reading_scale(860., 600.), 1.);
    assert_eq!(hud_reading_scale(1280., 800.), 1.);
    assert!((1.3..1.4).contains(&hud_reading_scale(2560., 1440.)));
    assert_eq!(hud_reading_scale(3840., 2160.), 1.5);
}

#[test]
fn compact_roster_scales_with_occupied_rows_and_keeps_close_in_header() {
    for (w, h) in [(1280., 800.), (800., 480.), (1920., 1080.), (3840., 2160.)] {
        let mut previous = 0;
        for rows in 1..=8 {
            let (panel, close) = roster_geometry(w, h, rows);
            assert!(panel.3 > previous);
            assert!((panel.2 as f32) < w && (panel.3 as f32) < h);
            assert!((panel.2 - close.0 - close.2 - close.1).abs() <= 1);
            assert!(close.1 + close.3 < panel.3);
            previous = panel.3;
        }
    }
}
