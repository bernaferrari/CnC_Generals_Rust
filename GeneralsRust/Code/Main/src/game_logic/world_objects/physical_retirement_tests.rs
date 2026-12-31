//! Ordinary headless execution of the same physical callback boundary. Real
//! native resource disposal is covered separately by the WGPU receiver tests.
use super::*;
use crate::game_logic::{NativeObjectRetirement, NativeViewEffects, ScriptPresentationEffects};
use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
use std::sync::Arc;

fn world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "physical-retirement-owner.ini".into(),
            "Object PhysicalOwner\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = DestroyDie DeleteTag\nEnd\nEnd\n".into(),
        )]).unwrap(),
    ).unwrap();
    world.add_player(Player::new(1, Team::USA, "PhysicalOwner", true));
    let id = world
        .create_object("PhysicalOwner", Team::USA, Vec3::new(3., 4., 5.))
        .unwrap();
    (world, id)
}

struct Observe {
    id: ObjectId,
    team_name: String,
    team_id: Option<u32>,
    calls: usize,
    reject: bool,
    verify_retirement_scope: Option<Box<dyn FnOnce()>>,
    particles: Option<ParticleSystemManager>,
    /// `Some(count)` when this receiver is also lent to Object births.
    births: Option<usize>,
}
impl Observe {
    /// A Drawable owner lent to a birth before the Object exists; its team
    /// identity is filled in from the admitted Object afterwards.
    fn birth_owner(id: ObjectId) -> Self {
        Self {
            id,
            team_name: String::new(),
            team_id: None,
            calls: 0,
            reject: false,
            verify_retirement_scope: None,
            particles: None,
            births: Some(0),
        }
    }

    fn new(world: &GameLogic, id: ObjectId, reject: bool) -> Self {
        let object = &world.objects[&id];
        Self {
            id,
            team_name: object.identity.team_instance_name.clone(),
            team_id: object.identity.team_instance_id,
            calls: 0,
            reject,
            verify_retirement_scope: None,
            particles: None,
            births: None,
        }
    }
}
impl NativeViewEffects for Observe {
    fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
        self.particles.as_mut()
    }

    #[cfg(feature = "game_client")]
    fn body_visual_changed(
        &mut self,
        change: &crate::game_logic::NativeBodyVisualChange,
        audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
    ) -> Result<bool, String> {
        // This recipient owns no native Drawable; no mixer admission occurs.
        let _ = (change, audio);
        Ok(false)
    }

    fn local_player_id(&self) -> u32 {
        1
    }
    fn host_epoch(&self) -> u64 {
        1
    }
    fn sample_slave(
        &mut self,
        _: &crate::game_logic::NativeSlaveSource,
        _: &str,
    ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
        panic!("physical removal does not sample a camera")
    }
    fn admit_factory_drawable(
        &mut self,
        _: crate::game_logic::NativeFactoryDrawableSource,
        _: game_client::core::game_client::NativeDrawableBirthContext,
        _: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<(), String> {
        let births = self
            .births
            .as_mut()
            .expect("this headless probe is attached only after creation");
        *births += 1;
        Ok(())
    }
    fn retire_physical_object_drawable(
        &mut self,
        source: &NativeObjectRetirement<'_>,
    ) -> Result<(), String> {
        self.calls += 1;
        if let Some(verify_scope) = self.verify_retirement_scope.take() {
            verify_scope();
        }
        assert_eq!(source.identity.object_id(), self.id.0);
        assert_eq!(source.object.id, self.id);
        assert!(
            !source.live_objects.contains_key(&self.id),
            "destructor lookup must be absent"
        );
        assert!(
            !source.live_objects.ordered_ids().contains(&self.id),
            "destructor visitation must be absent"
        );
        assert_eq!(source.object.team, Team::USA);
        assert_eq!(source.object.identity.team_instance_id, self.team_id);
        assert_eq!(source.object.identity.team_instance_name, self.team_name);
        if self.reject {
            Err("receiving retirement rejected".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn bone_fx_outlives_the_delete_callback_until_its_object_is_unlinked() {
    let (mut world, id) = world();
    let mut receiver = Observe::new(&world, id, false);
    let mut particles = ParticleSystemManager::new();
    particles.new_template("RetiringBoneFX".into());
    particles.finish_definition_admission();
    receiver.particles = Some(particles);

    let mut bone_fx = crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData::default();
    bone_fx.authored.psys[0][0] = Some(crate::game_logic::host_bone_fx_damage::HostBoneFxSlot {
        bone: "SmokeBone".into(),
        name: "RetiringBoneFX".into(),
        only_once: true,
        delay_min: 0.,
        delay_max: 0.,
    });
    world.objects.get_mut(&id).unwrap().condition.damage.bone_fx_damage = Some(Box::new(bone_fx));
    world
        .update_owned_bone_fx_with_effects(
            id,
            &mut ScriptPresentationEffects {
                view: Some(&mut receiver),
                ..Default::default()
            },
        )
        .unwrap();
    let particle = 1;
    let particles = receiver.particles.as_mut().unwrap();
    let system = particles.find_particle_system(particle).unwrap();
    assert_eq!(system.attached_object_id(), id.0);
    let live = world.objects[&id].condition.damage.bone_fx_damage.as_deref().unwrap();
    let archive = generals_save::codec::encode(live).unwrap();
    for mut detached in [live.clone(), generals_save::codec::decode_exact(&archive).unwrap()] {
        assert_eq!(detached.running_particle_count(), 1);
        detached.kill_running_particle_systems_with_owner(particles);
        assert!(!particles.find_particle_system(particle).unwrap().is_destroyed());
    }

    world
        .destroy_object_with_effects(
            id,
            &mut ScriptPresentationEffects {
                view: Some(&mut receiver),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(world.objects[&id].status.destroyed);
    assert!(
        !receiver
            .particles
            .as_ref()
            .unwrap()
            .find_particle_system(particle)
            .unwrap()
            .is_destroyed()
    );

    world
        .process_destroy_list_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut receiver),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(receiver.calls, 1);
    assert!(
        receiver
            .particles
            .as_ref()
            .unwrap()
            .find_particle_system(particle)
            .unwrap()
            .is_destroyed()
    );
    assert!(world.host_object(id).is_none());
}

fn queue(world: &mut GameLogic, id: ObjectId, death: bool) {
    if death {
        world
            .apply_owned_damage(
                id,
                1000.,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
    } else {
        world.destroy_object(id).unwrap();
    }
    assert!(
        world.objects.contains_key(&id),
        "onDelete remains an installed phase"
    );
    assert!(world.objects.ordered_ids().contains(&id));
    assert!(world.has_pending_destroy_work());
}

#[test]
fn physical_callback_loses_lookup_but_keeps_owned_identity_for_both_destroy_routes() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "physical_callback_loses_lookup_but_keeps_owned_identity_for_both_destroy_routes",
        || {
            for death in [false, true] {
                let (mut owner, id) = world();
                let (peer, peer_id) = world();
                assert_eq!(id, peer_id);
                let mut probe = Observe::new(&owner, id, false);
                let peer_world = Arc::clone(&peer.services.world_services);
                let peer_main = Arc::clone(&peer.services.main_services);
                probe.verify_retirement_scope = Some(Box::new(move || {
                    assert!(gamelogic::system::engine_stores::is_services_active(&peer_world));
                    assert!(crate::main_services::try_main_services()
                        .is_some_and(|active| Arc::ptr_eq(&active, &peer_main)));
                    assert!(game_engine::common::common_services::try_common_services()
                        .is_some_and(|active| Arc::ptr_eq(&active, peer_world.common())));
                }));
                queue(&mut owner, id, death);
                peer.with_own_services(|| {
                    owner.process_destroy_list_with_effects_checked(&mut ScriptPresentationEffects {
                        view: Some(&mut probe),
                        ..Default::default()
                    }).unwrap();
                });
                assert!(probe.verify_retirement_scope.is_none());
                assert_eq!(probe.calls, 1);
                assert!(owner.objects.get(&id).is_none());
                assert!(!owner.objects.ordered_ids().contains(&id));
                assert!(owner.objects.failed_retirement_object().is_none());
                assert!(!owner.has_pending_object_removals());
                assert_eq!(peer.objects[&peer_id].active_body_ledger.health.current, 100.);
                assert!(!peer.objects[&peer_id].status.destroyed);
            }
        },
    );
}

#[test]
fn physical_retirement_stops_only_the_departing_flammable_loop() {
    use crate::game_logic::host_fire_spread::{TREE_BURNING_SOUND, admit_fire_fixture};

    let mut world = GameLogic::new();
    admit_fire_fixture(&mut world, &[], &["RetirementFlammable"]);
    world.add_player(Player::new(1, Team::USA, "PhysicalOwner", true));
    let position = Vec3::new(3., 0., 5.);
    let first = world
        .create_object_for_player("RetirementFlammable", 1, position)
        .unwrap();
    let second = world
        .create_object_for_player("RetirementFlammable", 1, Vec3::new(43., 0., 5.))
        .unwrap();

    let position = world.host_object(first).unwrap().get_position();
    world.set_current_frame(10);
    for id in [first, second] {
        assert!(world.ignite_object_fire_spread(id, &mut Default::default()));
        let fire = world.host_object(id).unwrap().condition.damage.fire_spread.as_ref().unwrap();
        assert!(fire.is_aflame() && fire.burning_sound_active);
        assert!(fire.aflame_end_frame > world.timing.frame);
    }
    let starts: Vec<_> = world
        .queued_audio_events
        .drain_requests()
        .into_iter()
        .filter(|request| request.event_type == TREE_BURNING_SOUND)
        .map(|request| (request.object_id, request.is_looping, request.stop))
        .collect();
    assert_eq!(
        starts,
        [(Some(first), true, false), (Some(second), true, false)]
    );

    queue(&mut world, first, false);
    assert!(
        world
            .queued_audio_events
            .iter()
            .all(|request| { request.event_type != TREE_BURNING_SOUND || !request.stop })
    );
    let mut probe = Observe::new(&world, first, false);
    world
        .process_destroy_list_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut probe),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(probe.calls, 1);
    assert!(world.host_object(first).is_none());
    let surviving = world
        .host_object(second)
        .unwrap()
        .condition.damage.fire_spread
        .as_ref()
        .unwrap();
    assert!(surviving.is_aflame() && surviving.burning_sound_active);

    world.process_destroy_list();
    let stops: Vec<_> = world
        .queued_audio_events
        .iter()
        .filter(|request| request.event_type == TREE_BURNING_SOUND)
        .map(|request| {
            (
                request.object_id,
                request.position,
                request.stop,
                request.object_loop_stop_only,
            )
        })
        .collect();
    assert_eq!(stops, [(Some(first), Some(position), true, true)]);
}

#[test]
fn failed_owned_retirement_is_not_live_or_retried_and_cannot_advance_save_create_or_reset() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "failed_owned_retirement_is_not_live_or_retried_and_cannot_advance_save_create_or_reset",
        || {
            for death in [false, true] {
                let (mut owner, id) = world();
                let mut probe = Observe::new(&owner, id, true);
                queue(&mut owner, id, death);
                let mut effects = ScriptPresentationEffects {
                    view: Some(&mut probe),
                    ..Default::default()
};
                let first = owner
                    .process_destroy_list_with_effects_checked(&mut effects)
                    .unwrap_err()
                    .to_string();
                assert!(first.contains("receiving retirement rejected"));
                assert!(owner.objects.get(&id).is_none());
                assert!(!owner.objects.ordered_ids().contains(&id));
                let object = owner.objects.failed_retirement_object().unwrap();
                assert_eq!(object.id, id);
                assert_eq!(object.team, Team::USA);
                let retained = std::ptr::from_ref(object);
                assert_eq!(
                    owner
                        .process_destroy_list_with_effects_checked(&mut effects)
                        .unwrap_err()
                        .to_string(),
                    first
                );
                drop(effects);
                assert_eq!(probe.calls, 1, "failed callbacks never replay");
                assert_eq!(
                    std::ptr::from_ref(owner.objects.failed_retirement_object().unwrap()),
                    retained
                );
                let before_generation = owner.view.next_visual_object_generation;
                let before_pending =
                    generals_save::codec::encode(&owner.pending_object_removal_snapshot()).unwrap();
                let template = owner
                    .objects
                    .failed_retirement_object()
                    .unwrap()
                    .thing()
                    .template
                    .clone();
                let admission = owner
                    .try_add_object(Object::new(template, id, Team::USA))
                    .unwrap_err()
                    .to_string();
                assert_eq!(
                    admission, first,
                    "admission must retain the terminal native error"
                );
                assert!(owner.objects.get(&id).is_none());
                assert_eq!(owner.view.next_visual_object_generation, before_generation);
                assert_eq!(
                    generals_save::codec::encode(&owner.pending_object_removal_snapshot()).unwrap(),
                    before_pending
                );
                assert_eq!(
                    probe.calls, 1,
                    "rejected new lifetime cannot retry native destruction"
                );
                assert_eq!(
                    std::ptr::from_ref(owner.objects.failed_retirement_object().unwrap()),
                    retained
                );
                let old_frame = owner.timing.frame;
                let old_time = owner.get_total_play_time();
                let old_carry = owner.timing.simulation_clock.carried_seconds();
                let mut before = 0;
                let mut after = 0;
                assert!(matches!(
                    owner.begin_native_logic_tick(
                        10.,
                        None,
                        Some(4),
                        Default::default(),
                        |_| {
                            before += 1;
                            None
                        },
                        |_| after += 1,
                    ),
                    crate::game_logic::game_logic::NativeTickProgress::Failed(_)
                ));
                assert_eq!((before, after), (0, 0));
                assert_eq!(
                    (owner.timing.frame, owner.get_total_play_time(), owner.timing.simulation_clock.carried_seconds()),
                    (old_frame, old_time, old_carry)
                );
                assert!(
                    owner
                        .create_object_with_script_effects_checked(
                            "PhysicalOwner",
                            Team::USA,
                            Vec3::ZERO,
                            None,
                            &mut Default::default(),
                        )
                        .is_err()
                );
                assert!(
                    crate::save_load::snapshot::SnapshotBuilder::new()
                        .create_world_snapshot(&owner)
                        .is_err()
                );
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| owner.reset()))
                        .is_err()
                );
                assert_eq!(
                    (owner.timing.frame, owner.get_total_play_time(), owner.timing.simulation_clock.carried_seconds()),
                    (old_frame, old_time, old_carry)
                );
                assert_eq!(
                    std::ptr::from_ref(owner.objects.failed_retirement_object().unwrap()),
                    retained
                );
                owner.objects.clear();
                assert!(
                    owner.object_retirement_error().is_some(),
                    "roster clear cannot acknowledge failed native cleanup"
                );
                assert_eq!(
                    std::ptr::from_ref(owner.objects.failed_retirement_object().unwrap()),
                    retained
                );
            }
        },
    );
}

#[test]
fn colliding_admission_preserves_pending_old_lifetime_until_one_native_retirement() {
    for death in [false, true] {
        let (mut owner, id) = world();
        let (peer, peer_id) = world();
        assert_eq!(id, peer_id);
        let mut probe = Observe::new(&owner, id, false);
        queue(&mut owner, id, death);
        let old = owner.objects[&id].clone();
        let old_generation = old.display.visual_object_generation;
        let old_order = owner.objects.ordered_ids().to_vec();
        let pending = owner.pending_object_removal_snapshot();
        let error = owner
            .try_admit_host_object(Object::new(old.thing().template.clone(), id, Team::China))
            .unwrap_err();
        assert!(error.to_string().contains("awaiting physical retirement"));
        assert_eq!(owner.objects[&id].display.visual_object_generation, old_generation);
        assert_eq!(owner.objects[&id].life.demise.kill_score_phase, old.life.demise.kill_score_phase);
        assert_eq!(
            owner.objects[&id].active_body_ledger.kill_experience_awarded,
            old.active_body_ledger.kill_experience_awarded
        );
        assert_eq!(
            generals_save::codec::encode(&owner.objects[&id].life.native_die_runtime).unwrap(),
            generals_save::codec::encode(&old.life.native_die_runtime).unwrap()
        );
        assert_eq!(owner.objects.ordered_ids(), old_order);
        assert_eq!(owner.pending_object_removal_snapshot().len(), pending.len());
        assert_eq!(probe.calls, 0);
        owner
            .process_destroy_list_with_effects_checked(&mut ScriptPresentationEffects {
                view: Some(&mut probe),
                ..Default::default()
})
            .unwrap();
        assert_eq!(probe.calls, 1);
        assert!(owner.objects.get(&id).is_none());
        owner
            .try_admit_host_object(Object::new(old.thing().template.clone(), id, Team::China))
            .unwrap();
        assert_ne!(owner.objects[&id].display.visual_object_generation, old_generation);
        assert_eq!(
            owner.objects[&id].life.demise.kill_score_phase,
            crate::game_logic::kill_credit::KillScorePhase::Ready
        );
        assert!(!owner.objects[&id].active_body_ledger.kill_experience_awarded);
        owner.process_destroy_list();
        assert!(owner.objects.get(&id).is_some());
        assert!(!peer.objects[&peer_id].status.destroyed);
    }
}

#[test]
fn already_marked_body_without_a_pending_event_is_retired_exactly_once() {
    let (mut owner, id) = world();
    let (peer, peer_id) = world();
    owner.require_native_drawable_owner();
    owner.objects.get_mut(&id).unwrap().status.destroyed = true;
    assert!(!owner.has_pending_object_removals());
    let mut probe = Observe::new(&owner, id, false);
    let mut effects = ScriptPresentationEffects {
        view: Some(&mut probe),
        ..Default::default()
    };
    owner.destroy_object_with_effects(id, &mut effects).unwrap();
    owner.destroy_object_with_effects(id, &mut effects).unwrap();
    assert_eq!(owner.pending_object_removal_snapshot().len(), 1);
    owner.clear_all_objects_with_effects_checked(&mut effects).unwrap();
    assert_eq!(probe.calls, 1);
    assert!(owner.objects.registered_is_empty());
    assert!(!owner.has_pending_object_removals());
    assert!(!peer.objects[&peer_id].status.destroyed);
}

#[test]
fn bulk_clear_requires_receiving_owner_before_mutation_and_retires_once() {
    let (mut owner, id) = world();
    let (peer, peer_id) = world();
    owner.require_native_drawable_owner();
    let generation = owner.objects[&id].display.visual_object_generation;
    let next_id = owner.next_object_id_for_snapshot();
    let epoch = owner.view.visual_world_epoch;
    assert!(
        owner
            .clear_all_objects_with_effects_checked(&mut Default::default())
            .is_err()
    );
    assert!(!owner.objects[&id].status.destroyed);
    assert_eq!(owner.objects[&id].display.visual_object_generation, generation);
    assert_eq!(owner.next_object_id_for_snapshot(), next_id);
    assert_eq!(owner.view.visual_world_epoch, epoch);
    assert!(!owner.has_pending_destroy_work());
    let mut probe = Observe::new(&owner, id, false);
    owner
        .clear_all_objects_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut probe),
            ..Default::default()
})
        .unwrap();
    assert_eq!(probe.calls, 1);
    assert!(owner.objects.registered_is_empty());
    assert!(!owner.has_pending_destroy_work());
    assert_eq!(owner.next_object_id_for_snapshot(), ObjectId(1));
    assert_ne!(owner.view.visual_world_epoch, epoch);
    assert!(!peer.objects[&peer_id].status.destroyed);
    owner
        .clear_all_objects_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut probe),
            ..Default::default()
})
        .unwrap();
    assert_eq!(probe.calls, 1);
}

#[test]
fn bulk_clear_failed_native_destructor_never_resets_or_retries_old_identity() {
    let (mut owner, id) = world();
    owner.require_native_drawable_owner();
    let next_id = owner.next_object_id_for_snapshot();
    let epoch = owner.view.visual_world_epoch;
    let mut probe = Observe::new(&owner, id, true);
    assert!(
        owner
            .clear_all_objects_with_effects_checked(&mut ScriptPresentationEffects {
                view: Some(&mut probe),
                ..Default::default()
})
            .is_err()
    );
    assert_eq!(probe.calls, 1);
    assert_eq!(owner.objects.failed_retirement_object().unwrap().id, id);
    assert_eq!(owner.next_object_id_for_snapshot(), next_id);
    assert_eq!(owner.view.visual_world_epoch, epoch);
    assert!(
        owner
            .clear_all_objects_with_effects_checked(&mut ScriptPresentationEffects {
                view: Some(&mut probe),
                ..Default::default()
})
            .is_err()
    );
    assert_eq!(probe.calls, 1);
}

#[test]
fn reset_callbacks_see_empty_id_lookup_while_registered_objects_remain_ordered() {
    struct ResetLookupProbe {
        parent: ObjectId,
        child: ObjectId,
        observed_nested_child: bool,
    }
    impl NativeViewEffects for ResetLookupProbe {
        #[cfg(feature = "game_client")]
        fn body_visual_changed(
            &mut self,
            change: &crate::game_logic::NativeBodyVisualChange,
            audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        ) -> Result<bool, String> {
            let _ = (change, audio);
            Ok(false)
        }

        fn local_player_id(&self) -> u32 {
            1
        }
        fn host_epoch(&self) -> u64 {
            1
        }
        fn sample_slave(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: &str,
        ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
            panic!("reset teardown does not sample a camera")
        }
        fn admit_factory_drawable(
            &mut self,
            _: crate::game_logic::NativeFactoryDrawableSource,
            _: game_client::core::game_client::NativeDrawableBirthContext,
            _: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            panic!("reset teardown does not admit drawables")
        }
        fn retire_physical_object_drawable(
            &mut self,
            source: &NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            let id = source.object.id;
            if id == self.parent {
                assert!(
                    source.live_objects.lookup(&self.child).is_none(),
                    "C++ GameLogic::reset clears m_objVector before onDestroy"
                );
                assert!(
                    source
                        .live_objects
                        .registered()
                        .any(|(key, _)| *key == self.child),
                    "the linked Object list remains available to ordered teardown"
                );
                assert!(
                    source
                        .live_objects
                        .get(&self.child)
                        .is_some_and(|child| child.status.destroyed),
                    "nested child onDestroy ran through stable teardown storage"
                );
                self.observed_nested_child = true;
            }
            Ok(())
        }
    }

    let (mut owner, first) = world();
    let second = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::new(4., 5., 6.))
        .unwrap();
    let parent = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::new(7., 8., 9.))
        .unwrap();
    owner
        .objects
        .get_mut(&parent)
        .unwrap()
        .template_mut()
        .transport.contain_module
        .kind = crate::game_logic::thing::ContainModuleKind::Transport;
    owner
        .objects
        .get_mut(&parent)
        .unwrap()
        .transit.occupants
        .push(second);
    owner.set_fixture_object_contained_by(second, Some(parent));
    let mut probe = ResetLookupProbe {
        parent,
        child: second,
        observed_nested_child: false,
    };
    owner
        .reset_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut probe),
            ..Default::default()
})
        .unwrap();
    assert!(probe.observed_nested_child);
    assert!(owner.host_object(first).is_none());
    assert!(owner.host_object(second).is_none());

    owner.add_player(Player::new(1, Team::USA, "PhysicalOwner", true));
    let next = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    assert!(
        owner.host_object(next).is_some(),
        "lookup resumes after reset"
    );
}

#[test]
fn checked_reset_drains_only_receiving_world_before_reusing_object_ids() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "checked_reset_drains_only_receiving_world_before_reusing_object_ids",
        || {
            let (mut owner, id) = world();
            let (mut peer, peer_id) = world();
            assert_eq!(id, peer_id, "fixture exercises same numeric ObjectId");
            owner.require_native_drawable_owner();
            let old_epoch = owner.view.visual_world_epoch;
            let particle_manager = |name: &str| {
                let mut manager = ParticleSystemManager::new();
                let mut template = ParticleSystemTemplate::new(name.into());
                template.info_mut().system_lifetime = 10;
                manager.register_template(Arc::new(template));
                manager
            };
            let mut actual_particles = particle_manager("ResetOwnedParticle");
            // FXList.cpp:580-584 creates the client system at the source point.
            let host = owner.combat_particles_mut().spawn_named(
                crate::game_logic::CombatParticleKind::DeathExplosion,
                "ResetOwnedParticle",
                Vec3::ZERO,
                0,
                None,
                None,
                &mut actual_particles,
            );
            let particle_id = owner
                .combat_particles()
                .get(host)
                .unwrap()
                .client_system_id
                .unwrap();

            // The explicit Main reset API rejects before any callbacks or reset
            // state changes if the native particle manager wasn't lent to this call.
            assert!(
                owner
                    .reset_with_effects_checked(&mut ScriptPresentationEffects::default())
                    .is_err()
            );
            assert!(owner.objects.contains_key(&id));
            assert!(!owner.objects[&id].status.destroyed);
            assert_eq!(owner.view.visual_world_epoch, old_epoch);

            let mut peer_receiver = Observe::new(&owner, id, false);
            peer_receiver.particles = Some(particle_manager("ResetOwnedParticle"));
            assert!(
                owner
                    .reset_with_effects_checked(&mut ScriptPresentationEffects {
                        view: Some(&mut peer_receiver),
                        ..Default::default()
})
                    .is_err()
            );
            assert_eq!(peer_receiver.calls, 0);
            assert!(owner.objects.contains_key(&id));
            assert!(!owner.objects[&id].status.destroyed);
            assert!(
                !actual_particles
                    .find_particle_system(particle_id)
                    .unwrap()
                    .is_destroyed()
            );
            assert_eq!(
                peer_receiver
                    .particles
                    .as_ref()
                    .unwrap()
                    .active_system_count(),
                0
            );

            {
                let mut receiver = Observe::new(&owner, id, false);
                receiver.particles = Some(actual_particles);
                owner
                    .reset_with_effects_checked(&mut ScriptPresentationEffects {
                        view: Some(&mut receiver),
                        ..Default::default()
})
                    .unwrap();
                assert_eq!(receiver.calls, 1);
                assert!(
                    receiver
                        .particles
                        .as_ref()
                        .unwrap()
                        .find_particle_system(particle_id)
                        .unwrap()
                        .is_destroyed()
                );
            }
            assert!(owner.objects.registered_is_empty());
            assert!(!owner.has_pending_object_removals());
            assert_eq!(owner.next_object_id_for_snapshot(), ObjectId(1));
            assert_ne!(owner.view.visual_world_epoch, old_epoch);

            // Numeric identity reuse in one world cannot act on its same-ID peer.
            assert!(peer.objects.contains_key(&peer_id));
            assert!(!peer.objects[&peer_id].status.destroyed);
            // Reset clears the sides (PlayerList::reset); the next game admits
            // them again before any Object exists (GameLogic.cpp:1468).
            owner.add_player(Player::new(1, Team::USA, "PhysicalOwner", true));
            // A world that requires its native Drawable owner lends it to
            // every birth too (ThingFactory::newObject creates the Drawable),
            // so the next birth receives the same kind of owner as reset.
            let mut next_receiver = Observe::birth_owner(id);
            let new_id = owner
                .create_object_with_script_effects_checked(
                    "PhysicalOwner",
                    Team::USA,
                    Vec3::ZERO,
                    None,
                    &mut ScriptPresentationEffects {
                        view: Some(&mut next_receiver),
                        ..Default::default()
                    },
                )
                .unwrap()
                .expect("ObjectId");
            assert_eq!(new_id, id);
            assert_eq!(next_receiver.births, Some(1));
            let reborn = &owner.objects[&new_id];
            next_receiver.team_name = reborn.identity.team_instance_name.clone();
            next_receiver.team_id = reborn.identity.team_instance_id;
            owner
                .reset_with_effects_checked(&mut ScriptPresentationEffects {
                    view: Some(&mut next_receiver),
                    ..Default::default()
})
                .unwrap();
            assert_eq!(next_receiver.calls, 1, "each birth is retired exactly once");
            assert!(!peer.objects[&peer_id].status.destroyed);
        },
    );
}

#[test]
fn bulk_retirement_preserves_prior_queue_then_registration_and_containment_order() {
    struct OrderedProbe {
        calls: Vec<(ObjectId, Vec<ObjectId>)>,
        parent: ObjectId,
        child: ObjectId,
    }
    impl NativeViewEffects for OrderedProbe {
        #[cfg(feature = "game_client")]
        fn body_visual_changed(
            &mut self,
            change: &crate::game_logic::NativeBodyVisualChange,
            audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        ) -> Result<bool, String> {
            // This recipient owns no native Drawable; no mixer admission occurs.
            let _ = (change, audio);
            Ok(false)
        }

        fn local_player_id(&self) -> u32 {
            1
        }
        fn host_epoch(&self) -> u64 {
            1
        }
        fn sample_slave(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: &str,
        ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
            panic!("no camera sample during deletion")
        }
        fn admit_factory_drawable(
            &mut self,
            _: crate::game_logic::NativeFactoryDrawableSource,
            _: game_client::core::game_client::NativeDrawableBirthContext,
            _: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            panic!("no births during deletion")
        }
        fn retire_physical_object_drawable(
            &mut self,
            source: &NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            let id = source.object.id;
            assert!(!source.live_objects.contains_key(&id));
            assert!(!source.live_objects.ordered_ids().contains(&id));
            assert_eq!(source.object.team, Team::USA);
            if id == self.parent {
                assert!(
                    source.live_objects.contains_key(&self.child),
                    "child remains installed until its own queued physical turn"
                );
                assert!(source.live_objects[&self.child].status.destroyed);
                assert_eq!(source.live_objects[&self.child].transit.contained_by, None);
                assert!(source.object.contained_units().is_empty());
            }
            self.calls
                .push((id, source.live_objects.ordered_ids().to_vec()));
            Ok(())
        }
    }
    let (mut owner, queued) = world();
    let (peer, peer_id) = world();
    let child = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    let parent = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    let last = owner
        .create_object("PhysicalOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    // Canonical membership fixture: eligibility/INI capacity is covered by
    // containment suites; this exercises ordinary installed onDelete routing.
    owner
        .objects
        .get_mut(&parent)
        .unwrap()
        .template_mut()
        .transport.contain_module
        .kind = crate::game_logic::thing::ContainModuleKind::Transport;
    owner
        .objects
        .get_mut(&parent)
        .unwrap()
        .transit.occupants
        .push(child);
    owner.set_fixture_object_contained_by(child, Some(parent));
    assert_eq!(owner.objects.ordered_ids(), &[last, parent, child, queued]);
    owner.destroy_object(queued).unwrap();
    let mut probe = OrderedProbe {
        calls: Vec::new(),
        parent,
        child,
    };
    owner
        .destroy_all_objects_immediate_with_effects_checked(&mut ScriptPresentationEffects {
            view: Some(&mut probe),
            ..Default::default()
})
        .unwrap();
    assert_eq!(
        probe.calls,
        vec![
            (queued, vec![last, parent, child]),
            (last, vec![parent, child]),
            (parent, vec![child]),
            (child, vec![]),
        ]
    );
    assert!(owner.objects.registered_is_empty());
    assert!(owner.pending_object_removal_snapshot().is_empty());
    assert_eq!(peer_id, queued);
    assert!(!peer.objects[&peer_id].status.destroyed);
}

// Terrain admission may create GenericBridge once. Ordinary footprint refresh
// is observation/classification, never another factory admission.
fn admitted_bridge_retirement_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "bridge-retirement-owner.ini".into(),
            "Object GenericBridge\nKindOf = STRUCTURE BRIDGE IMMOBILE\nBody = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\nEnd\n".into(),
        )]).unwrap(),
    ).unwrap();
    world.pathfinding_system.grid =
        crate::game_logic::pathfinding::PathfindingGrid::new(200.0, 200.0, 10.0);
    world.battle.terrain = Some(crate::game_logic::terrain::TerrainData::flat(
        Vec3::ZERO,
        Vec3::new(200.0, 0.0, 200.0),
    ));
    let mut map = game_engine::map_data::MapData::new();
    map.width = 20;
    map.height = 20;
    map.heightmap = vec![0; 400];
    map.bridges.push(game_engine::map_data::BridgeData {
        polygon: [(10.0, 30.0), (10.0, 10.0), (30.0, 10.0), (30.0, 30.0)]
            .into_iter()
            .map(|(x, y)| game_engine::common::system::geometry::Coord2D::new(x, y))
            .collect(),
        height: 35.0,
        from: glam::Vec3::new(10.0, 20.0, 35.0),
        to: glam::Vec3::new(30.0, 20.0, 35.0),
        width: 20.0,
        template_name: "RetirementDeck".into(),
        properties: Default::default(),
    });
    let ground = world.services.world_services.terrain().clone();
    let spans = ground.write().unwrap().try_load_map_geometry(map).unwrap();
    assert!(world.objects.registered_is_empty());
    world.admit_loaded_bridge_spans(spans, &mut Default::default()).unwrap();
    world.seed_pathfinding_from_terrain_with_effects_checked(&mut Default::default()).unwrap();
    assert_eq!(world.objects.registered_len(), 1);
    let id = *world.objects.registered_keys().next().unwrap();
    assert_eq!(world.objects[&id].identity.template_name, "GenericBridge");
    assert_ne!(world.objects[&id].display.visual_object_generation, 0);
    let next_id = world.next_object_id_for_snapshot();
    world.sync_structure_path_blocks();
    assert_eq!(
        world.objects.registered_len(),
        1,
        "ordinary refresh reuses the originally admitted span"
    );
    assert_eq!(world.next_object_id_for_snapshot(), next_id);
    (world, id)
}

#[test]
fn bridge_actor_deletion_refresh_never_resurrects_or_allocates_a_span() {
    let (mut owner, id) = admitted_bridge_retirement_world();
    let (peer, peer_id) = admitted_bridge_retirement_world();
    assert_eq!(id, peer_id);
    let peer_token = peer.objects[&peer_id].display.visual_draw_identity_token.clone();
    let peer_generation = peer.objects[&peer_id].display.visual_object_generation;
    let peer_next = peer.next_object_id_for_snapshot();
    let next = owner.next_object_id_for_snapshot();
    let original_slots = owner.pathfinding_system.grid.admitted_bridge_states();
    assert_eq!(original_slots.len(), 1);
    assert_eq!(original_slots[0].1, id.0);
    owner.destroy_object(id).unwrap();
    owner
        .process_destroy_list_with_effects_checked(&mut Default::default())
        .unwrap();
    assert!(
        owner.objects.registered_is_empty(),
        "physical deletion cannot create a replacement GenericBridge"
    );
    assert!(!owner.has_pending_object_removals());
    assert_eq!(owner.next_object_id_for_snapshot(), next);
    for _ in 0..2 {
        owner.sync_structure_path_blocks();
        assert!(owner.objects.registered_is_empty());
        assert_eq!(owner.next_object_id_for_snapshot(), next);
        let slots = owner.pathfinding_system.grid.admitted_bridge_states();
        assert_eq!(slots.len(), original_slots.len());
        assert_eq!(
            slots[0].0, original_slots[0].0,
            "reserved layer identity does not change"
        );
        assert_eq!(
            slots[0].1, id.0,
            "a missing original actor is not rebound to a fresh ID"
        );
        assert!(slots[0].2, "missing span is classified destroyed");
    }
    assert!(!peer.objects[&peer_id].status.destroyed);
    assert_eq!(
        peer.objects[&peer_id].display.visual_object_generation,
        peer_generation
    );
    assert!(std::sync::Arc::ptr_eq(
        &peer.objects[&peer_id].display.visual_draw_identity_token,
        &peer_token
    ));
    assert_eq!(peer.next_object_id_for_snapshot(), peer_next);
}

#[test]
fn admitted_bridge_bulk_retirement_finishes_in_one_pass_without_factory_reentry() {
    let (mut owner, id) = admitted_bridge_retirement_world();
    let (peer, peer_id) = admitted_bridge_retirement_world();
    assert_eq!(id, peer_id);
    let next = owner.next_object_id_for_snapshot();
    let peer_next = peer.next_object_id_for_snapshot();
    owner
        .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        .unwrap();
    assert!(owner.objects.registered_is_empty());
    assert!(owner.objects.ordered_ids().is_empty());
    assert!(!owner.has_pending_object_removals());
    assert_eq!(
        owner.next_object_id_for_snapshot(),
        next,
        "one-pass bulk disposal never admits replacement bridge lifetimes"
    );
    owner.sync_structure_path_blocks();
    assert!(owner.objects.registered_is_empty());
    assert_eq!(owner.next_object_id_for_snapshot(), next);
    assert!(!peer.objects[&peer_id].status.destroyed);
    assert_eq!(peer.next_object_id_for_snapshot(), peer_next);
}

#[test]
fn physically_retiring_an_aircraft_releases_only_its_owned_countermeasures() {
    use generals_sim::combat::countermeasures::PendingCountermeasureFlareSpawn;

    let (mut owner, id) = world();
    let (mut peer, peer_id) = world();
    assert_eq!(id, peer_id);
    owner.special_ops.countermeasures.ensure(id).available = 3;
    peer.special_ops.countermeasures.ensure(peer_id).available = 6;
    owner.special_ops.countermeasures.restore_pending_flare_spawns(vec![PendingCountermeasureFlareSpawn {
        aircraft_id: id,
        frame: 40,
        volley_index: 0,
    }]);

    let mut effects = ScriptPresentationEffects::default();
    owner.destroy_object_with_effects(id, &mut effects).unwrap();
    assert!(owner.special_ops.countermeasures.get(id).is_some());
    owner.process_destroy_list_with_effects_checked(&mut effects).unwrap();
    assert!(owner.host_object(id).is_none());
    assert!(owner.special_ops.countermeasures.get(id).is_none());
    assert!(owner.special_ops.countermeasures.pending_flare_spawns().is_empty());
    assert_eq!(peer.special_ops.countermeasures.get(peer_id).unwrap().available, 6);
}
