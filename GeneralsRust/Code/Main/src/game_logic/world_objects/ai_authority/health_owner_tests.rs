use super::*;

#[test]
fn absolute_writes_commit_existing_owner_and_preserve_creation_cap() {
    let mut logic = GameLogic::new();

    let id = ObjectId(1);
    let mut template = ThingTemplate::new("AbsoluteOwnerBody");
    template.set_health(100.0);
    let mut object = Object::new(template, id, Team::USA);
    object.active_body_ledger.health.current = 40.0;
    logic.objects.insert(id, object);

    {
        logic
            .with_host_logic_step(|owner| {
                owner.set_health_absolute_authority_aware(id, 70.0);
                assert_eq!(owner.host_authoritative_health(id), Some(70.0));
                let (object, health_events) = owner.host_object_and_health_events_mut(id).unwrap();
                // Projectile/upgraded-body setup resolves the new cap before
                // its absolute write. The setter must use that held object.
                object.active_body_ledger.health.maximum = 250.0;
                object.active_body_ledger.max_health = 250.0;
                GameLogic::write_object_health_authority_aware(object, 225.0, health_events);
                assert_eq!(object.active_body_ledger.health.current, 225.0);
                assert_eq!(object.active_body_ledger.health.maximum, 250.0);
                assert!(!object.status.destroyed);
                assert_eq!(owner.host_authoritative_health(id), Some(225.0));
            })
            .unwrap();
    };
    let events = logic.feedback.health_events.drain_heal();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].health, 70.0);
    assert_eq!(events[1].health, 225.0);
}

#[test]
fn absolute_health_write_to_absent_actor_has_no_effect() {
    let mut logic = GameLogic::new();
    logic.set_health_absolute_authority_aware(ObjectId(99), 125.0);
    assert!(!logic.objects.contains_key(&ObjectId(99)));
    let events = logic.feedback.health_events.drain_heal();
    assert!(
        events.is_empty(),
        "an absent object has no body operation to observe"
    );
}
