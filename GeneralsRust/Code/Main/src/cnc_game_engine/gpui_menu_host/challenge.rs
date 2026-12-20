//! Challenge briefing population, hover routing, and roster projection.
use super::*;

pub(super) fn challenge_text(manager: &WindowManager, key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    let text = manager.fetch_game_text(key);
    if !text.starts_with("MISSING:") {
        text
    } else if key.contains(':') {
        String::new()
    } else {
        key.to_owned()
    }
}

/// LoadScreen.cpp:909–913 binds the player to the campaign and opponent to
/// the mission's GeneralName. The parked frame precedes the WND movie reveal.
/// Supply missing card content without starting a movie or changing its clock.
pub(super) fn fill_challenge_briefing(
    briefing: &mut crate::gpui_menu::LoadingBriefing,
    manager: &WindowManager,
    catalog: &game_client::gui::challenge_generals::ChallengeGenerals,
    campaign: Option<&str>,
    template: Option<&str>,
    opponent_key: Option<&str>,
) {
    let player = campaign.filter(|key| !key.is_empty())
        .and_then(|key| catalog.player_general_by_campaign_name(key))
        .or_else(|| template.filter(|key| !key.is_empty())
            .and_then(|key| catalog.general_by_template_name(key)));
    let opponent = opponent_key.filter(|key| !key.is_empty())
        .and_then(|key| catalog.general_by_general_name(key));
    for (card, general) in briefing.commanders.iter_mut().zip([player, opponent]) {
        let Some(general) = general else { continue };
        if card.portrait.name.is_none() {
            // Use the same cached portrait as the roster. The first loading
            // frame can stay on screen while the map loads synchronously.
            card.portrait.name = general.bio_portrait_small().filter(|s| !s.is_empty())
                .or_else(|| general.bio_portrait_large()).map(str::to_owned);
        }
        if card.name.is_empty() && card.rank.is_empty() && card.strategy.is_empty() {
            card.name = challenge_text(manager, general.bio_name());
            card.rank = challenge_text(manager, general.bio_rank());
            card.strategy = challenge_text(manager, general.bio_strategy());
        }
    }
}

pub(super) const GENERAL_POSITION: &str = "ChallengeMenu.wnd:GeneralPosition";

// ChallengeMenu.cpp:537–575 previews a different general on entry and restores
// the chosen biography on leave. Let the original MOUSETRACK gadget notify
// its owner so the preview sound and state stay on the receiving game.
pub(super) fn hover_challenge_general(
    manager: &mut WindowManager,
    effects: &mut game_client::gui::game_window::WindowEventEffects<'_>,
    name: &str,
    entering: bool,
) -> bool {
    use game_client::gui::WindowMessage;
    if !name.starts_with(GENERAL_POSITION) {
        return false;
    }
    let Some(window) = manager.find_window_by_name(name) else { return false };
    if window.borrow().is_hidden() || !window.borrow().is_enabled() {
        return false;
    }
    let msg = if entering { WindowMessage::MouseEntering } else { WindowMessage::MouseLeaving };
    manager.send_input_message(&window, msg, 0, 0, effects).is_handled()
}

/// ChallengeMenu.cpp assigns personas by the numeric WND suffix, not by
/// visible order. The template can hide any subset of the twelve positions.
pub(super) fn project_challenge_roster(
    controls: &mut Vec<MenuControl>,
    manager: &WindowManager,
    catalog: &game_client::gui::challenge_generals::ChallengeGenerals,
) {
    let playing = controls.iter().any(|control| matches!(control,
        MenuControl::Action { action: MenuAction::Press(name), .. }
            if name == "ChallengeMenu.wnd:ButtonPlay"));
    let mut cards = Vec::new();
    controls.retain(|control| {
        let MenuControl::Action { action: MenuAction::Press(name), enabled, selected, .. } = control else {
            return true;
        };
        let Some(index) = name.strip_prefix(GENERAL_POSITION).and_then(|n| n.parse::<usize>().ok()) else {
            return true;
        };
        let Some(general) = catalog.challenge_generals().get(index) else { return true };
        // Hover changes the biography, never the selected campaign.
        cards.push((index, native_general::card(
            manager, general, index, *enabled, playing && *selected == Some(true),
        )));
        false
    });
    if !cards.is_empty() {
        cards.sort_by_key(|(index, _)| *index);
        controls.push(MenuControl::ChallengeRoster(cards.into_iter().map(|(_, card)| card).collect()));
    }
}

#[cfg(test)]
mod challenge_tests {
    use super::*;
    use game_client::gui::challenge_generals::ChallengeGenerals;

    #[test]
    fn load_map_reads_wnd_button_centers_and_keeps_unknown_starts_unassigned() {
        use game_client::gui::game_window::WindowEventEffects;
        use std::{cell::RefCell, rc::Rc};

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        let mut preview = GameWindow::new();
        preview.set_name("MultiplayerLoadScreen.wnd:WinMapPreview");
        preview.set_size(200, 200, &mut effects).unwrap();
        for (slot, x, y, text, hidden) in [
            (0, 45, 70, "MISSING: 'NUMBER:3'", false),
            (1, 20, 50, "2", true),
            (7, 145, 120, "", false),
            (8, 10, 10, "9", false),
        ] {
            let mut pin = GameWindow::new();
            pin.set_name(&format!("MultiplayerLoadScreen.wnd:ButtonMapStartPosition{slot}"));
            pin.set_size(10, 10, &mut effects).unwrap();
            pin.set_position(x, y).unwrap();
            pin.instance_data_mut().text = text.into();
            if hidden {
                pin.set_status(WindowStatus::HIDDEN);
            }
            preview.add_child(Rc::new(RefCell::new(pin)));
        }
        // A 2:1 map in a square WND has 50px of letterboxing above and below.
        let map = loading_map_preview(&preview, (0, 50, 200, 100));
        assert_eq!(map.positions.len(), 2);
        assert!(map.positions.iter().all(|pin| !pin.enabled));
        let taken = map.positions.iter().find(|pin| pin.occupied).unwrap();
        assert_eq!(taken.text, "3");
        assert_eq!((taken.x_thousandths, taken.y_thousandths), (250, 250));
        let unknown = map.positions.iter().find(|pin| !pin.occupied).unwrap();
        assert!(unknown.text.is_empty());
        assert_eq!((unknown.x_thousandths, unknown.y_thousandths), (750, 750));
        assert!(loading_map_preview(&preview, (0, 0, 0, 0)).positions.is_empty());

        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        capture_loading_window(&mut briefing, &preview);
        assert_eq!(briefing.map.positions.len(), 2);
        assert_eq!((briefing.map.width, briefing.map.height), (200, 200));
    }

    #[test]
    fn load_screen_groups_players_by_authored_slot_and_keeps_challenge_sides_distinct() {
        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        let mut window = GameWindow::new();
        for (name, text) in [
            ("MultiplayerLoadScreen.wnd:StaticTextPlayer2", "Taylor"),
            ("MultiplayerLoadScreen.wnd:StaticTextSide0", "USA"),
            ("MultiplayerLoadScreen.wnd:StaticTextTeam2", "Team 1"),
            ("MultiplayerLoadScreen.wnd:StaticTextSide2", "GLA"),
            ("ChallengeLoadScreen.wnd:BioNameEntryLeft", "Left"),
            ("ChallengeLoadScreen.wnd:BioNameEntryRight", "Right"),
            ("ChallengeLoadScreen.wnd:BioStrategyEntryRight", "Strategy"),
        ] {
            window.set_name(name);
            window.instance_data_mut().text = text.into();
            capture_loading_window(&mut briefing, &window);
        }
        assert_eq!(briefing.slots.len(), 2);
        assert_eq!(briefing.slots[&2].name, "Taylor");
        assert_eq!(briefing.slots[&2].side, "GLA");
        assert_eq!(briefing.slots[&2].team, "Team 1");
        assert_eq!(briefing.slots[&2].percent, None);
        assert_eq!(briefing.commanders[0].name, "Left");
        assert_eq!(briefing.commanders[1].name, "Right");
        assert_eq!(briefing.commanders[1].strategy, "Strategy");
    }

    #[test]
    fn pending_challenge_uses_campaign_and_mission_without_overwriting_live_readout() {
        let manager = WindowManager::new();
        let mut catalog = ChallengeGenerals::new();
        let player = &mut catalog.challenge_generals_mut()[4];
        player.set_campaign("Challenge_4".into());
        player.set_player_template_name("FactionA".into());
        player.set_bio_name("Commander A".into());
        player.set_bio_portrait_large(Some("FullA".into()));
        player.set_bio_portrait_small(Some("PortraitA".into()));
        let opponent = &mut catalog.challenge_generals_mut()[1];
        opponent.set_bio_name("Commander B".into());
        opponent.set_bio_rank("Rank B".into());
        opponent.set_bio_strategy("Strategy B".into());
        opponent.set_bio_portrait_small(Some("PortraitB".into()));
        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        fill_challenge_briefing(
            &mut briefing, &manager, &catalog, Some("CHALLENGE_4"), None, Some("commander b"),
        );
        assert_eq!(briefing.commanders[0].name, "Commander A");
        assert_eq!(briefing.commanders[0].portrait.name.as_deref(), Some("PortraitA"));
        assert_eq!(briefing.commanders[1].name, "Commander B");
        assert_eq!(briefing.commanders[1].rank, "Rank B");
        assert_eq!(briefing.commanders[1].strategy, "Strategy B");
        assert_eq!(briefing.commanders[1].portrait.name.as_deref(), Some("PortraitB"));

        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        briefing.commanders[1].name = "Com".into();
        fill_challenge_briefing(
            &mut briefing, &manager, &catalog, None, Some("FactionA"), Some("Commander B"),
        );
        assert_eq!(briefing.commanders[0].name, "Commander A");
        assert_eq!(briefing.commanders[1].name, "Com");
        assert!(briefing.commanders[1].strategy.is_empty());
    }

    #[test]
    fn challenge_hover_routes_to_retail_gadget_without_changing_checked_general() {
        use game_client::gui::gadgets::PushButton;
        use game_client::gui::game_window::{GWS_MOUSE_TRACK, WindowEventEffects, WindowMessage, WindowMsgHandled};
        use std::{cell::RefCell, rc::Rc};

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        let mut manager = WindowManager::new();
        let parent = manager.create_window_with_id(None, 0, 0, 100, 100, 1, &mut effects).unwrap();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let callback = seen.clone();
        let mut projection = ControlProjection {
            controls: vec![MenuControl::Action {
                action: MenuAction::Press("ChallengeMenu.wnd:ButtonPlay".into()),
                alternate: None,
                text: "Play".into(),
                enabled: true,
                selected: None,
                checkbox: false,
            }],
            gallery: false,
            score: false,
            briefing: None,
            options: None,
        };
        let names = [format!("{GENERAL_POSITION}0"), format!("{GENERAL_POSITION}1")];
        for (slot, name) in names.iter().enumerate() {
            let id = 20 + slot as i32;
            let button = manager.create_window_with_id(Some(&parent), 0, 0, 16, 16, id, &mut effects).unwrap();
            let mut button = button.borrow_mut();
            button.set_name(name);
            button.instance_data_mut().style |= GWS_MOUSE_TRACK;
            button.set_widget(WindowWidget::PushButton(
                PushButton::new(id as u32, 0, 0, 16, 16).as_checkbox(slot == 1),
            ));
            button.hide(false, &mut manager).unwrap();
        }
        parent.borrow_mut().set_system_callback(move |_, msg, id, _| {
            callback.borrow_mut().push((msg, id));
            WindowMsgHandled::Handled
        });
        for entering in [true, false] {
            assert!(hover_challenge_general(&mut manager, &mut effects, &names[0], entering));
        }
        assert_eq!(seen.borrow().as_slice(), &[
            (WindowMessage::GadgetMouseEntering, 20),
            (WindowMessage::GadgetMouseLeaving, 20),
        ]);
        for name in &names {
            let window = manager.find_window_by_name(name).unwrap();
            collect_controls(&window.borrow(), true, &manager, &mut projection, OptionsArea::Controls).unwrap();
        }
        // Neither persona supplies a portrait. Selection comes from the original
        // gadget independently of the image preview or its availability.
        project_challenge_roster(&mut projection.controls, &manager, &ChallengeGenerals::new());
        let [_, MenuControl::ChallengeRoster(cards)] = projection.controls.as_slice() else {
            panic!("expected play and roster");
        };
        assert_eq!(cards.len(), 2);
        assert!(!cards[0].selected);
        assert!(cards[1].selected);
    }

    #[test]
    fn roster_uses_authored_slots_even_when_earlier_buttons_are_hidden() {
        let mut catalog = ChallengeGenerals::new();
        let persona = &mut catalog.challenge_generals_mut()[10];
        persona.set_bio_name("General Ten".into());
        persona.set_bio_portrait_small(Some("PortraitTen".into()));
        persona.set_bio_strategy("Strategy Ten".into());
        let position = |slot: usize, enabled| MenuControl::Action {
            action: MenuAction::Press(format!("{GENERAL_POSITION}{slot}")),
            alternate: None,
            text: String::new(),
            enabled,
            selected: None,
            checkbox: false,
        };
        let mut controls = vec![position(10, true), position(2, false)];
        project_challenge_roster(&mut controls, &WindowManager::new(), &catalog);
        let [MenuControl::ChallengeRoster(cards)] = controls.as_slice() else {
            panic!("expected a roster");
        };
        assert_eq!(cards.len(), 2);
        assert!(!cards[0].enabled);
        assert_eq!(cards[1].name, "ChallengeMenu.wnd:GeneralPosition10");
        assert_eq!(cards[1].title, "General Ten");
        assert_eq!(cards[1].strategy, "Strategy Ten");
        assert_eq!(cards[1].portraits, ["PortraitTen"]);
    }
}
