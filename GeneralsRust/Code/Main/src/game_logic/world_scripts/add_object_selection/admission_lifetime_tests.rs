use super::*;

#[test]
fn admitting_foreign_clone_does_not_bind_its_roster_to_colliding_births() {
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    let child_id = ObjectId(41);
    let parent_id = ObjectId(42);
    for world in [&mut owner, &mut peer] {
        world.try_admit_host_object(Object::new(
            ThingTemplate::new("Child"), child_id, Team::USA,
        )).unwrap();
    }
    owner.try_admit_host_object(Object::new(
        ThingTemplate::new("Parent"), parent_id, Team::USA,
    )).unwrap();
    let birth = owner.objects[&child_id].display.visual_object_generation;
    assert_eq!(birth, peer.objects[&child_id].display.visual_object_generation);
    assert!(owner.objects.get_mut(&parent_id).unwrap()
        .life.spawn_behavior.remember_child(child_id, birth, Some(2)));
    let cloned_parent = owner.objects[&parent_id].clone();
    peer.try_admit_host_object(cloned_parent).unwrap();
    assert!(peer.objects[&parent_id].life.spawn_behavior.child_births().is_empty());
    assert!(owner.objects[&parent_id].life.spawn_behavior.contains_child(child_id, &birth));
}

#[test]
fn checked_public_admission_rejects_live_collision_without_resetting_query_or_score_state() {
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    let id = ObjectId(777);
    let mut original = Object::new(ThingTemplate::new("AdmissionOwner"), id, Team::USA);
    original.life.demise.kill_score_phase = crate::game_logic::kill_credit::KillScorePhase::Complete;
    original.active_body_ledger.kill_experience_awarded = true;
    owner.try_add_object(original).unwrap();
    let query = owner.objects[&id].clone();
    let generation = owner.objects[&id].display.visual_object_generation;
    let next_generation = owner.view.next_visual_object_generation;
    let roster = owner.objects.ordered_ids().to_vec();
    let error = owner
        .try_add_object(Object::new(
            ThingTemplate::new("RejectedReplacement"),
            id,
            Team::China,
        ))
        .unwrap_err();
    assert!(error.to_string().contains("occupied"));
    assert_eq!(owner.objects[&id].identity.template_name, "AdmissionOwner");
    assert_eq!(owner.objects[&id].display.visual_object_generation, generation);
    assert_eq!(owner.view.next_visual_object_generation, next_generation);
    assert_eq!(owner.objects.ordered_ids(), roster);
    assert_eq!(
        owner.objects[&id].life.demise.kill_score_phase,
        crate::game_logic::kill_credit::KillScorePhase::Complete
    );
    assert!(owner.objects[&id].active_body_ledger.kill_experience_awarded);
    // Query/continuation clones are not implicitly reset into fresh births.
    peer.try_add_object(query).unwrap();
    assert_eq!(
        peer.objects[&id].life.demise.kill_score_phase,
        crate::game_logic::kill_credit::KillScorePhase::Complete
    );
    assert!(peer.objects[&id].active_body_ledger.kill_experience_awarded);
    assert!(owner.pending_object_removal_snapshot().is_empty());
    assert!(peer.pending_object_removal_snapshot().is_empty());
}
