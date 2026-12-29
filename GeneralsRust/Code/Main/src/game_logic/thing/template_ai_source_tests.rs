use super::*;
use crate::game_logic::GameLogic;

fn admitted(name: &str, behaviors: &str) -> ReceivingClientTemplate {
    let mut world = GameLogic::new();
    let source = format!("Object {name}\nKindOf = VEHICLE DOZER\n{behaviors}End\n");
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "first-ai-capability.ini".into(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    assert!(world.ensure_host_spawn_template(name));
    world.definitions.templates[name]
        .draw.receiving_client_template
        .clone()
        .expect("actual admitted template")
}

// ThingTemplate.cpp:583-588: a newly parsed AI module (`isAiModuleData`) first
// runs `clearAiModuleInfo`, so the LAST authored AI module is the template's
// only AI; an earlier Dozer/Worker/base AI is replaced, never kept first.
#[test]
fn admitted_later_worker_replaces_earlier_dozer_keeping_ordinal_and_exact_tag() {
    let source = admitted(
        "DozerThenWorker",
        "Behavior = DestroyDie Prefix\nEnd\nBehavior = DozerAIUpdate EarlierDozer\nEnd\nBehavior = WorkerAIUpdate ExactWorkerTag\nEnd\n",
    );
    assert_eq!(source.receiving_ai_module_name(), Some("WorkerAIUpdate"));
    assert_eq!(
        source.dozer_ai_identity(),
        Some((1, "ExactWorkerTag".into()))
    );
    assert_eq!(source.dozer_ai_is_worker(), Some(true));
}

#[test]
fn admitted_later_dozer_replaces_earlier_worker_without_name_or_kind_inference() {
    let source = admitted(
        "NotADozerName",
        "Behavior = DestroyDie Prefix\nEnd\nBehavior = WorkerAIUpdate EarlierWorker\nEnd\nBehavior = DozerAIUpdate ExactDozerTag\nEnd\n",
    );
    assert_eq!(source.receiving_ai_module_name(), Some("DozerAIUpdate"));
    assert_eq!(
        source.dozer_ai_identity(),
        Some((1, "ExactDozerTag".into()))
    );
    assert_eq!(source.dozer_ai_is_worker(), Some(false));
}

#[test]
fn admitted_later_dozer_and_worker_replace_an_earlier_base_ai() {
    let source = admitted(
        "BaseThenSpecialized",
        "Behavior = DestroyDie Prefix\nEnd\nBehavior = AIUpdateInterface EarlierBaseAI\nEnd\nBehavior = DozerAIUpdate EarlierDozer\nEnd\nBehavior = WorkerAIUpdate LastWorker\nEnd\n",
    );
    assert_eq!(source.receiving_ai_module_name(), Some("WorkerAIUpdate"));
    assert_eq!(source.dozer_ai_identity(), Some((1, "LastWorker".into())));
    assert_eq!(source.dozer_ai_is_worker(), Some(true));
    let base_last = admitted(
        "SpecializedThenBase",
        "Behavior = DestroyDie Prefix\nEnd\nBehavior = DozerAIUpdate EarlierDozer\nEnd\nBehavior = AIUpdateInterface LastBaseAI\nEnd\n",
    );
    assert_eq!(base_last.receiving_ai_module_name(), Some("AIUpdateInterface"));
    assert_eq!(base_last.dozer_ai_identity(), None);
    assert_eq!(base_last.dozer_ai_is_worker(), None);
}

#[test]
fn admitted_without_ai_has_no_construct_capability_despite_dozer_kind() {
    let source = admitted("NoAI", "Behavior = DestroyDie Prefix\nEnd\n");
    assert_eq!(source.receiving_ai_module_name(), None);
    assert_eq!(source.dozer_ai_identity(), None);
    assert_eq!(source.dozer_ai_is_worker(), None);
}

#[test]
fn same_name_actual_factory_uses_last_authored_ai_policy_and_keeps_peer() {
    use crate::game_logic::{Player, Team};
    fn world(behaviors: &str) -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "AI owner", true));
        let ini = format!(
            "Object SharedAIActor\nKindOf = VEHICLE DOZER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{behaviors}End\n"
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "owned-ai-policy.ini".into(),
                    ini,
                )])
                .unwrap(),
            )
            .unwrap();
        world
    }
    let mut owner = world(
        "Behavior = WorkerAIUpdate FirstWorker\nAutoAcquireEnemiesWhenIdle = YES\nForbidPlayerCommands = YES\nEnd\n",
    );
    let mut peer = world(
        "Behavior = WorkerAIUpdate EarlierWorker\nAutoAcquireEnemiesWhenIdle = YES\nForbidPlayerCommands = YES\nEnd\nBehavior = AIUpdateInterface LastBase\nAutoAcquireEnemiesWhenIdle = NO\nForbidPlayerCommands = NO\nEnd\n",
    );
    let a = owner
        .create_object_for_player("SharedAIActor", 0, glam::Vec3::ZERO)
        .unwrap();
    let b = peer
        .create_object_for_player("SharedAIActor", 0, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(a, b);
    assert!(owner.host_object(a).unwrap().orders.worker_ai_update);
    assert!(!peer.host_object(b).unwrap().orders.worker_ai_update);
    assert!(owner.host_object(a).unwrap().auto_acquire_when_idle());
    assert!(!peer.host_object(b).unwrap().auto_acquire_when_idle());
    assert!(owner.host_object(a).unwrap().orders.forbid_player_commands);
    assert!(!peer.host_object(b).unwrap().orders.forbid_player_commands);
    assert_eq!(
        owner.host_object(a).unwrap().retained_ai_root_state(),
        crate::game_logic::AIState::Idle
    );
    assert_eq!(
        peer.host_object(b).unwrap().retained_ai_root_state(),
        crate::game_logic::AIState::Idle
    );
}

#[test]
fn presentation_reuses_exact_admission_and_rejects_a_same_name_peer() {
    let local = admitted(
        "SharedVisual",
        "Behavior = MoneyCrateCollide LocalMoney\nMoneyProvided = 25\nEnd\n",
    );
    let peer = admitted("SharedVisual", "Behavior = WorkerAIUpdate PeerWorker\nEnd\n");
    let frame = ReceivingClientTemplate::for_presentation(local.definition.clone(), Some(&local));
    assert!(Arc::ptr_eq(
        local.crate_collides().unwrap(),
        frame.crate_collides().unwrap(),
    ));
    let replaced = ReceivingClientTemplate::for_presentation(peer.definition.clone(), Some(&local));
    assert_eq!(replaced, peer);
    assert_eq!(replaced.receiving_ai_module_name(), Some("WorkerAIUpdate"));
    assert!(replaced.crate_collides().is_none());
}
