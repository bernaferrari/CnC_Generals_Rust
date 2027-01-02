//! The script UI of each client reaches only that client.
use super::NativeScriptUi;
use crate::game_logic::ScriptUiEffects;
use game_client::gui::control_bar::ControlBar;

#[test]
fn native_weather_adapter_only_changes_its_borrowed_snow() {
    let mut snow = game_client::snow::SnowManager::new();
    let peer = game_client::snow::SnowManager::new();
    let mut bar = ControlBar::new();
    for visible in [false, true, false] {
        NativeScriptUi::new(
            &mut snow,
            &mut bar,
            game_client::gui::ui_state::UiOwner::new(),
        )
        .weather_visible(visible);
        assert_eq!(snow.is_visible(), visible);
        assert!(peer.is_visible());
    }
}

#[test]
fn native_popup_uses_each_receiving_clients_loaded_text() {
    use game_client::core::GameClient;

    fn show(client: &mut GameClient) -> String {
        let owner = client.ui_owner();
        let mut messages = Vec::new();
        let (_, snow, _, _, effects, stream, text) =
            client.split_frame_snow_drawable_script_ui_and_hints(&mut messages);
        let mut bar = ControlBar::new();
        NativeScriptUi::new(snow, &mut bar, owner)
            .with_window_effects(effects, stream)
            .with_game_text(text)
            .popup_message(&crate::game_logic::ScriptPopupMessageRequest {
                message: "SCRIPT:OwnedPopup".into(),
                x_percent: 0,
                y_percent: 0,
                width: 80,
                pause: false,
                pause_music: false,
                popup_generation: 1,
            })
            .unwrap();
        client
            .with_ui_effects(None, |effects| {
                game_client::gui::callbacks::in_game_popup_message::clear_popup_message(effects)
            })
            .expect("the popup is on screen")
            .message
    }

    let root = tempfile::tempdir().unwrap();
    let first_dir = root.path().join("first");
    let second_dir = root.path().join("second");
    let empty_dir = root.path().join("empty");
    for dir in [&first_dir, &second_dir, &empty_dir] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("world.map"), b"").unwrap();
    }
    std::fs::write(first_dir.join("map.str"), "SCRIPT:OwnedPopup\n\"First client\"\nEND\n").unwrap();
    std::fs::write(second_dir.join("map.str"), "SCRIPT:OwnedPopup\n\"Second client\"\nEND\n").unwrap();
    let mut first = GameClient::new().unwrap();
    let mut second = GameClient::new().unwrap();
    first.admit_map_text(&first_dir.join("world.map"));
    second.admit_map_text(&second_dir.join("world.map"));
    assert_eq!(show(&mut first), "First client");
    assert_eq!(show(&mut second), "Second client");
    first.admit_map_text(&empty_dir.join("world.map"));
    assert_eq!(show(&mut first), "MISSING: 'SCRIPT:OwnedPopup'");
    assert_eq!(show(&mut second), "Second client");
    std::fs::write(first_dir.join("map.str"), "SCRIPT:OwnedPopup\n\"First reloaded\"\nEND\n").unwrap();
    first.admit_map_text(&first_dir.join("world.map"));
    assert_eq!(show(&mut first), "First reloaded");
    assert_eq!(show(&mut second), "Second client");
}

#[test]
fn script_rank_reset_uses_receiving_map_text_and_borrowed_interpreter() {
    use crate::game_logic::{GameLogic, Player, ScriptPresentationEffects, Team};
    use game_client::core::GameClient;
    use game_engine::common::ini::ini_rank::RankInfo;
    use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use crate::game_logic::ScriptInterpreter;
    use std::sync::Arc;

    fn make_world() -> (GameLogic, [i32; 3]) {
        let mut store = ScienceStore::new_owned();
        let source = b"Science SCIENCE_OwnerBase\n IsGrantable = No\nEnd\nScience SCIENCE_OwnerTwo\n IsGrantable = No\nEnd\nScience SCIENCE_OwnerThree\n IsGrantable = No\nEnd\n";
        store.load_from_sources(&[("rank-fixture.ini", source.as_slice(), false)]).unwrap();
        let facts = Arc::new(ScienceNameFacts::from_store(&store));
        let ids = [
            facts.science("SCIENCE_OwnerBase").unwrap(),
            facts.science("SCIENCE_OwnerTwo").unwrap(),
            facts.science("SCIENCE_OwnerThree").unwrap(),
        ];
        let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
            Vec::<(String, String)>::new(), facts,
        ).unwrap();
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(content).unwrap();
        {
            let mut gameplay = world.services.world_services.common().ini.gameplay_defs.write();
            let ranks = &mut gameplay.rank;
            ranks.init();
            for (science, skill, points) in [(ids[0], 0, 2), (ids[1], 137, 7), (ids[2], 419, 11)] {
                let mut rank = RankInfo::new();
                rank.skill_points_needed = skill;
                rank.science_purchase_points_granted = points;
                rank.sciences_granted.push(science);
                ranks.add_rank(rank).unwrap();
            }
        }
        world.clear_all_players();
        world.add_player(Player::new(0, Team::USA, "Local", true).with_script_identity("Local"));
        world.add_player(Player::new(1, Team::China, "Target", false).with_script_identity("Target"));
        assert!(world.select_local_player(Some(0)));
        (world, ids)
    }

    fn rank(client: &mut GameClient, world: &mut GameLogic, action_type: ScriptActionType, level: i32) -> Vec<i32> {
        let mut action = ScriptAction::new(action_type);
        action.add_parameter(Parameter::with_string(ParameterType::Side, "Target".into())).unwrap();
        action.add_parameter(Parameter::with_int(ParameterType::Int, level)).unwrap();
        let mut condition = OrCondition::new();
        condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "ReceivingRank".into();
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        script.is_one_shot = true;
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = crate::game_logic::detached_script_interpreter();
        engine.install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None).unwrap();
        let owner = client.ui_owner();
        let mut messages = Vec::new();
        let (_, snow, _, _, effects, stream, text) =
            client.split_frame_snow_drawable_script_ui_and_hints(&mut messages);
        let mut bar = ControlBar::new();
        let mut ui = NativeScriptUi::new(snow, &mut bar, owner)
            .with_window_effects(effects, stream)
            .with_game_text(text);
        world.advance_script_frame_with_effects(
            &engine,
            ScriptPresentationEffects { ui: Some(&mut ui), ..Default::default() },
        ).unwrap();
        engine.capture_continuation(Vec::new()).acquired_sciences[1].clone()
    }

    let root = tempfile::tempdir().unwrap();
    let a_dir = root.path().join("a");
    let b_dir = root.path().join("b");
    let empty = root.path().join("empty");
    for dir in [&a_dir, &b_dir, &empty] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(a_dir.join("map.str"), "SCIENCE:GeneralName\n\"Alpha General\"\nEND\n").unwrap();
    std::fs::write(b_dir.join("map.str"), "SCIENCE:GeneralName\n\"Beta General\"\nEND\n").unwrap();
    let mut a_client = GameClient::new().unwrap();
    let mut b_client = GameClient::new().unwrap();
    for client in [&mut a_client, &mut b_client] {
        client.set_in_game_ui_subsystem(
            game_client::gui::ingame_ui::InGameUi::default(),
        );
    }
    a_client.admit_map_text(&a_dir.join("world.map"));
    b_client.admit_map_text(&b_dir.join("world.map"));
    let (mut a, ids) = make_world();
    let (mut b, _) = make_world();
    let (mut foreign, _) = make_world();
    a.get_player_mut(1).unwrap().general_name = "Old Alpha".into();
    b.get_player_mut(1).unwrap().general_name = "Old Beta".into();
    foreign.get_player_mut(1).unwrap().general_name = "Foreign".into();
    let foreign_services = Arc::clone(&foreign.services.world_services);
    gamelogic::system::engine_stores::with_world_services(&foreign_services, || {
        assert_eq!(rank(&mut a_client, &mut a, ScriptActionType::PlayerSetRanklevel, 3), vec![ids[1], ids[2]]);
        assert_eq!(rank(&mut b_client, &mut b, ScriptActionType::PlayerSetRanklevel, 3), vec![ids[1], ids[2]]);
        assert_eq!(rank(&mut a_client, &mut a, ScriptActionType::PlayerAddRanklevel, -2), vec![ids[0], ids[0]]);
        assert_eq!(a.get_player(1).unwrap().general_name, "Alpha General");
        assert_eq!(a.get_player(1).unwrap().rank_level, 1);
        assert_eq!(a.get_player(1).unwrap().science_purchase_points, 2);
        assert_eq!(b.get_player(1).unwrap().general_name, "Old Beta");
        assert_eq!(foreign.get_player(1).unwrap().general_name, "Foreign");
        assert_eq!(rank(&mut b_client, &mut b, ScriptActionType::PlayerSetRanklevel, 2), vec![ids[0], ids[0], ids[1]]);
        assert_eq!(b.get_player(1).unwrap().general_name, "Beta General");
        a_client.admit_map_text(&empty.join("world.map"));
        rank(&mut a_client, &mut a, ScriptActionType::PlayerSetRanklevel, 2);
        rank(&mut a_client, &mut a, ScriptActionType::PlayerSetRanklevel, 1);
        assert_eq!(a.get_player(1).unwrap().general_name, "MISSING: 'SCIENCE:GeneralName'");
        assert_eq!(b.get_player(1).unwrap().general_name, "Beta General");
        assert_eq!(foreign.get_player(1).unwrap().general_name, "Foreign");
    });
}
