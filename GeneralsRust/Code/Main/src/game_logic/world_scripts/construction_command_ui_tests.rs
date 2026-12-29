//! Real queued Build admission followed by the receiving construction callback.
//! Factory birth/payment/placement remain DozerAIUpdate.cpp:1671-1717; the
//! attachment executes at AIPlayer.cpp:118 before completion returns.
use super::super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Script, ScriptAction, ScriptActionType, ScriptList,
};

#[derive(Default)]
struct ConstructionUi(Vec<bool>);
impl crate::game_logic::ScriptUiEffects for ConstructionUi {
    fn weather_visible(&mut self, _visible: bool) {}
    fn letterbox(
        &mut self,
        _camera: &mut crate::presentation_frame::camera::SessionCamera,
        enabled: bool,
        _replay: bool,
        _upgrade_source: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<
            '_,
        >,
        _game_ending: bool,
    ) {
        self.0.push(enabled);
    }
}

fn world() -> (GameLogic, ObjectId) {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    let mut world = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "Command UI", true);
    player.resources.supplies = 1000;
    world.add_player(player);
    world.admit_default_locomotors_if_unadmitted();
    // Authored content: the Build command's builder is a Dozer with a
    // DozerAIUpdate, and the scaffold is an authored structure.
    admit_fixture_objects(
        &mut world,
        &[
            FixtureObject::new("CommandUiDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(200.)
                .field("Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor")
                .dozer(),
            FixtureObject::new("CommandUiScaffold")
                .kind_of("STRUCTURE SELECTABLE")
                .health(900.)
                .build_cost(100),
        ],
    );
    // The retail Build path only constructs what the builder's command set offers.
    world
        .admit_fixture_command_action_source(
            "CommandButton CommandUiBuildButton\n Command = DOZER_CONSTRUCT\n Object = CommandUiScaffold\nEnd\nCommandSet CommandUiBuildSet\n 1 = CommandUiBuildButton\nEnd\n",
        )
        .expect("admit the dozer's construct button and set");
    let builder = world
        .create_object_for_player("CommandUiDozer", 0, Vec3::new(-200., 0., -200.))
        .unwrap();
    world
        .host_object_mut(builder)
        .unwrap()
        .orders.command_set_override = Some("CommandUiBuildSet".into());
    (world, builder)
}

fn build(
    world: &mut GameLogic,
    builder: ObjectId,
    ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
) -> ObjectId {
    world.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Build {
            template_name: "CommandUiScaffold".into(),
            location: Vec3::new(120., 0., 140.),
        },
        player_id: 0,
        command_id: 454,
        timestamp: std::time::UNIX_EPOCH,
        selected_units: vec![builder],
        modifier_keys: Default::default(),
    });
    world.process_commands_with_ui(ui);
    world
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "CommandUiScaffold")
        .expect("the actual queued Build must admit a scaffold")
        .id
}

fn attachment(world: &mut GameLogic, scaffold: ObjectId) {
    world
        .behavior.ai_manager
        .add_ai_player(0, Team::USA, crate::ai::AIDifficulty::Medium);
    let mut pad =
        crate::ai::AIBuildingInfo::new("CommandUiScaffold".into(), Vec3::new(120., 0., 140.), 1);
    pad.object_id = Some(scaffold);
    pad.completion = Some(crate::ai::AuthoredStructureCompletion {
        name: "CompletedCommandUiScaffold".into(),
        script: "CommandCompletionUi".into(),
        health_percent: 75,
        unsellable: true,
    });
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&0)
        .unwrap()
        .building_queue
        .push(pad);
    let mut script = Script::new();
    script.script_name = "CommandCompletionUi".into();
    script.is_subroutine = true;
    script.is_one_shot = false;
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    script.condition = Some(Box::new(condition));
    let mut begin = ScriptAction::new(ScriptActionType::CameraLetterboxBegin);
    begin.next_action = Some(Box::new(ScriptAction::new(
        ScriptActionType::CameraLetterboxEnd,
    )));
    script.action = Some(Box::new(begin));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    world.install_owned_script_engine(engine);
}

#[test]
fn queued_build_preserves_scaffold_then_receiving_ui_completion() {
    let (mut owner, builder) = world();
    let (mut peer, peer_builder) = world();
    assert_eq!(builder, peer_builder);
    let mut ui = ConstructionUi::default();
    let scaffold = build(&mut owner, builder, &mut Some(&mut ui));
    let peer_scaffold = build(&mut peer, peer_builder, &mut None);
    assert_eq!(scaffold, peer_scaffold);
    let object = owner.host_object(scaffold).unwrap();
    assert!(object.status.under_construction);
    assert_eq!(object.active_body_ledger.health.current, 1.);
    assert_eq!(object.work.construction.percent, 0.);
    assert_eq!(object.work.producer_id, Some(builder));
    assert_eq!(object.work.construction.builder_id, Some(builder));
    assert_eq!(object.get_position(), Vec3::new(120., 0., 140.));
    assert_eq!(owner.get_player(0).unwrap().resources.supplies, 900);
    assert!(ui.0.is_empty(), "ordinary scaffold birth is not completion");
    attachment(&mut owner, scaffold);
    attachment(&mut peer, peer_scaffold);
    let _ = owner.notify_structure_construction_complete_with_ui(scaffold, None, &mut Some(&mut ui));
    assert_eq!(
        ui.0,
        [true, false],
        "the real attachment completes synchronously"
    );
    assert!(owner.view.session_view.pending_letterbox_visibility.is_empty());
    assert!(
        owner
            .view.session_view
            .letterbox_visibility_delivered_since_present
    );
    assert_eq!(
        owner.host_object(scaffold).unwrap().identity.name,
        "CompletedCommandUiScaffold"
    );
    assert_eq!(owner.host_object(scaffold).unwrap().active_body_ledger.health.current, 675.);
    assert!(
        owner
            .host_object(scaffold)
            .unwrap()
            .work.construction.power_admitted
    );
    assert!(
        owner.behavior.ai_manager.ai_players[&0]
            .building_queue
            .iter()
            .find(|pad| pad.object_id == Some(scaffold))
            .expect("the completed pad remains bound to its object")
            .is_built
    );
    assert!(
        peer.host_object(peer_scaffold)
            .unwrap()
            .status
            .under_construction
    );
    assert_eq!(peer.host_object(peer_scaffold).unwrap().active_body_ledger.health.current, 1.);
    assert!(
        !peer
            .host_object(peer_scaffold)
            .unwrap()
            .work.construction.power_admitted
    );
    assert!(
        !peer
            .view.session_view
            .letterbox_visibility_delivered_since_present
    );
}
