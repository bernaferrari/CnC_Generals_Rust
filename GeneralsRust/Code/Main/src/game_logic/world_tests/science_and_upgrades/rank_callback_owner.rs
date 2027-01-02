//! Authored rank actions deliver science events from the receiving native player.
use super::rank_scripts::RankUi;
use crate::assets::ReceivingObjectContent;
use crate::game_logic::{GameLogic, Player, ScriptPresentationEffects, Team};
use game_engine::common::ini::{get_rank_info_store_mut, ini_rank::RankInfo};
use game_engine::common::message_stream::ReceivingRankScienceUi;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
use crate::game_logic::ScriptInterpreter;
use generals_sim::scripting::program::{
    Condition, ConditionType, LOCAL_PLAYER, OrCondition, Parameter, ParameterType, Script,
    ScriptAction, ScriptActionType, ScriptList,
};
use std::sync::Arc;

#[test]
fn rank_action_retains_science_callback_on_its_receiving_interpreter() {
    let mut world = GameLogic::new();
    let names = ["SCIENCE_ReceivingRankTwo", "SCIENCE_ReceivingRankThree"];
    let ini = format!(
        "Science {}\n IsGrantable = No\nEnd\nScience {}\n IsGrantable = No\nEnd\n",
        names[0], names[1]
    );
    let mut store = ScienceStore::new_owned();
    store
        .load_from_sources(&[("fixture-science.ini", ini.as_bytes(), false)])
        .unwrap();
    let facts = Arc::new(ScienceNameFacts::from_store(&store));
    let sciences = names.map(|name| facts.science(name).unwrap());
    world
        .admit_receiving_module_content(
            ReceivingObjectContent::from_sources_with_sciences(
                Vec::<(String, String)>::new(),
                facts,
            )
            .unwrap(),
        )
        .unwrap();
    world.with_own_services(|| {
        let mut ranks = get_rank_info_store_mut();
        ranks.init();
        ranks.add_rank(RankInfo::new()).unwrap();
        for ((points, purchase_points), science) in [(100, 4), (200, 5)].into_iter().zip(sciences) {
            let mut rank = RankInfo::new();
            rank.skill_points_needed = points;
            rank.science_purchase_points_granted = purchase_points;
            rank.sciences_granted.push(science);
            ranks.add_rank(rank).unwrap();
        }
    });
    world.add_player(
        Player::new(0, Team::USA, "RankOwner", false).with_script_identity("RankOwner"),
    );
    assert!(world.select_local_player(Some(0)));
    let initial_purchase_points = world.get_player(0).unwrap().science_purchase_points;
    let mut limit = ScriptAction::new(ScriptActionType::PlayerSetRanklevellimit);
    limit
        .add_parameter(Parameter::with_int(ParameterType::Int, 3))
        .unwrap();
    let mut award = ScriptAction::new(ScriptActionType::PlayerAddSkillpoints);
    award
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            LOCAL_PLAYER.into(),
        ))
        .unwrap();
    award
        .add_parameter(Parameter::with_int(ParameterType::Int, 250))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "RankScienceCallback".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.append_action(Box::new(limit));
    script.append_action(Box::new(award));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));

    let foreign = gamelogic::system::engine_stores::new_world_services();
    let engine = crate::game_logic::new_script_interpreter(foreign.common());
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    let mut ui = RankUi::default();
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        world
            .advance_script_frame_with_effects(
                &engine,
                ScriptPresentationEffects {
                    ui: Some(&mut ui),
                    ..Default::default()
                },
            )
            .unwrap();
    });

    let player = world.get_player(0).unwrap();
    assert_eq!((player.rank_level, player.skill_points), (3, 200));
    assert!(
        names
            .iter()
            .all(|name| player.unlocked_sciences.contains(*name))
    );
    assert_eq!(engine.capture_continuation(Vec::new()).acquired_sciences[0], sciences);
    let rank_two = initial_purchase_points + 4;
    let rank_three = rank_two + 5;
    assert_eq!(
        ui.events,
        [
            ReceivingRankScienceUi::RankChanged {
                purchase_points: rank_two
            },
            ReceivingRankScienceUi::PurchasePointsChanged {
                purchase_points: rank_two
            },
            ReceivingRankScienceUi::RankChanged {
                purchase_points: rank_three
            },
            ReceivingRankScienceUi::PurchasePointsChanged {
                purchase_points: rank_three
            },
        ],
    );
    assert_eq!(world.rank_level_limit(), 3);
    for science in sciences {
        assert!(engine.events().has_science(0, science, true));
        assert!(!engine.events().has_science(0, science, true));
    }
}
