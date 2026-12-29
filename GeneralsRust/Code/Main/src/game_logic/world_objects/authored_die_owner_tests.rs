//! Object.cpp onDie visits authored Die interfaces in order, even after a
//! module queues deletion. These exercise installed native objects and FX.
//! FX, DamageFX, camera shake, and promotion health rules are admitted into
//! each receiving world before construction, including encoded restore targets.
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::DamageHitContext;
use crate::game_logic::{GameLogic, ObjectId, Team};
use game_engine::common::ini::ini_fx_list as fx;
use glam::Vec3 as Coord3D;
use glam::Mat4 as Matrix3D;
use generals_presentation::fx::HostFxObjectPose;
use glam::Vec3;
use std::sync::mpsc::{Receiver, Sender, channel};

#[test]
fn authored_pilot_die_executes_its_named_list_on_the_receiving_air_or_ground_actor() {
    use crate::assets::pristine_bones::{PristineBoneAssets, PristineBoneSource};
    use crate::game_logic::{Player, ScriptPresentationEffects};

    struct EmptyBones;
    impl PristineBoneAssets for EmptyBones {
        fn pristine_bones_for_draws(
            &self,
            _: &PristineBoneSource<'_>,
            _: &str,
            _: i32,
            _: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            Ok(Vec::new())
        }
    }

    let fixture = |height| {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "receiving-ejection.ini".into(),
                "Object Carrier
 KindOf = VEHICLE
 Body = ActiveBody SourceBody
  MaxHealth = 100
  InitialHealth = 100
 End
 UnitSpecificSounds
  VoiceEject = EjectVoice
  SoundEject = EjectSound
 End
 Behavior = EjectPilotDie Eject
  AirCreationList = OCL_ReceivingAir
  GroundCreationList = OCL_ReceivingGround
  InvulnerableTime = 9000
 End
 Behavior = DestroyDie Retire
 End
End
Object AirCrew
 KindOf = INFANTRY
End
Object GroundCrew
 KindOf = INFANTRY
End
Object AuthoredCanopy
 KindOf = PARACHUTE
 Behavior = ParachuteContain Canopy
  AllowInsideKindOf = INFANTRY
 End
End"
                .into(),
            )])
            .unwrap();
        world
            .admit_object_creation_list_sources(["ObjectCreationList OCL_ReceivingAir
 CreateObject
  ObjectNames = AirCrew
  PutInContainer = AuthoredCanopy
  Offset = X:2 Y:3 Z:4
  Disposition = LIKE_EXISTING
  RequiresLivePlayer = Yes
  InvulnerableTime = 1000
 End
End
ObjectCreationList OCL_ReceivingGround
 CreateObject
  ObjectNames = GroundCrew
  Disposition = LIKE_EXISTING
  RequiresLivePlayer = Yes
 End
End"
            .into()])
            .unwrap();
        world.add_player(Player::new(1, Team::USA, "Owner", true).with_script_identity("Owner"));
        let source = world
            .create_object_for_player("Carrier", 1, Vec3::new(30.0, height, 45.0))
            .unwrap();
        (world, source)
    };
    let kill = |world: &mut GameLogic, id| {
        world
            .apply_owned_kill_with_effects(
                id,
                DamageType::Unresistable,
                HostDeathType::Normal,
                &mut ScriptPresentationEffects {
                    pristine_bones: Some(&EmptyBones),
                    ..Default::default()
                },
            )
            .unwrap();
    };

    let (mut air, source) = fixture(60.0);
    let (mut ground, peer) = fixture(0.0);
    assert_eq!(source, peer);
    kill(&mut air, source);
    let pilot = air
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "AirCrew")
        .expect("the source's named air list creates its authored rider");
    let chute = &air.objects[&pilot
        .transit.contained_by
        .expect("the actual parachute contains its rider")];
    assert_eq!(chute.identity.template_name, "AuthoredCanopy");
    assert!(pilot.is_held_disabled());
    assert_eq!(pilot.work.producer_id, Some(source));
    assert_eq!(pilot.owner_player_id, Some(1));
    assert_eq!(pilot.get_position(), Vec3::new(32.0, 64.0, 48.0));
    assert_eq!(chute.get_position(), pilot.get_position());
    assert_eq!(pilot.status.eject_invulnerable_until_frame, air.timing.frame + 30);
    assert_eq!(ground.objects.registered_values().count(), 1);
    let sounds = |world: &GameLogic| {
        world
            .queued_audio_events
            .iter()
            .filter(|event| ["EjectVoice", "EjectSound"].contains(&event.event_type.as_str()))
            .map(|event| (event.event_type.clone(), event.player_index, event.position))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sounds(&air),
        [
            (
                "EjectVoice".into(),
                Some(1),
                Some(Vec3::new(30.0, 60.0, 45.0))
            ),
            ("EjectSound".into(), None, Some(Vec3::new(30.0, 60.0, 45.0))),
        ]
    );
    air.process_destroy_list();
    assert_eq!(sounds(&air).len(), 2);

    kill(&mut ground, peer);
    let pilot = ground
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "GroundCrew")
        .expect("the receiving ground list creates its own rider");
    assert_eq!(pilot.transit.contained_by, None);
    assert_eq!(pilot.get_position(), Vec3::new(30.0, 0.0, 45.0));
    assert_eq!(pilot.status.eject_invulnerable_until_frame, 0);

    let (mut defeated, victim) = fixture(60.0);
    defeated.get_player_mut(1).unwrap().is_alive = false;
    kill(&mut defeated, victim);
    assert_eq!(defeated.objects.registered_values().count(), 1);
    assert_eq!(sounds(&defeated).len(), 2);
}

const FIRST: &str = "FX_AuthoredDieFirst";
const SECOND: &str = "FX_AuthoredDieSecond";
const CHILD: &str = "FX_AuthoredDieChildTransfer";
const ARMOR: &str = "FX_AuthoredDieVeteranArmor";
struct Observe(&'static str, Sender<(&'static str, Option<u32>)>);
impl game_client::fx_list::FXNugget for Observe {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("authored OrientToObject must retain object dispatch");
    }
    fn do_fx_obj_host(&self, _: &HostFxObjectPose, secondary: Option<&HostFxObjectPose>) {
        self.1.send((self.0, secondary.map(|p| p.id))).unwrap();
    }
}
fn install() -> (
    game_client::fx_list::FXListStore,
    Receiver<(&'static str, Option<u32>)>,
) {
    let (sender, receiver) = channel();
    let mut catalog = game_client::fx_list::FXListStore::new();
    for name in [FIRST, SECOND, CHILD, ARMOR] {
        let mut definition = fx::FXList::new(name.into());
        definition.add_nugget(fx::FXNugget::ViewShake {
            shake_type: fx::CameraShakeType::Normal,
        });
        let mut list = game_client::fx_list::FXList::from_definition(&definition);
        list.add_fx_nugget(Box::new(Observe(name, sender.clone())));
        catalog.add_fx_list(name.into(), list);
    }
    (catalog, receiver)
}
fn world(
    middle: &str,
    catalog: &game_client::fx_list::FXListStore,
) -> (GameLogic, ObjectId, ObjectId) {
    world_with_kind(middle, "INERT IMMOBILE", catalog)
}
fn world_with_kind(
    middle: &str,
    kind: &str,
    catalog: &game_client::fx_list::FXListStore,
) -> (GameLogic, ObjectId, ObjectId) {
    // One immutable authored source feeds the parser witness and the real
    // paired owner. Keep its admitted projection instead of replacing it with
    // a parser-only template that loses receiving constructor identity.
    let source_text = format!(
        "Object AuthoredDieVictim\nKindOf = {kind}\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = FXListDie First\nDeathFX = {FIRST}\nEnd\n{middle}\nBehavior = FXListDie Last\nDeathFX = {SECOND}\nEnd\nEnd\nObject AuthoredDieChild\nBody = ActiveBody ChildBodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject AuthoredSource\nBody = ActiveBody SourceBodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = DestroyDie SourceDeleteTag\nEnd\nEnd\n"
    );
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source_text, "authored-die-owner.ini")
        .unwrap();
    assert!(parser.get_definition("AuthoredDieVictim").is_some());
    assert!(parser.get_definition("AuthoredDieChild").is_some());
    let mut world = GameLogic::new();
    world.admit_receiving_fx_catalog(catalog.clone()).unwrap();
    // ActiveBody reads the receiving GameData health table on promotion,
    // not the standalone retail multipliers (ActiveBody.cpp:1442-1450).
    world
        .admit_combat_bonus_ini_sources([
            "GameData\nHealthBonus_Veteran = 120%\nEnd",
        ])
        .unwrap();
    world
        .admit_camera_application_shake(
            game_engine::common::ini::ini_game_data::CameraShakeRules {
                shake_normal_intensity: 1.,
                max_shake_intensity: 10.,
                max_shake_range: 1000.,
                ..Default::default()
            },
        )
        .unwrap();
    world
        .admit_damage_fx_source(&format!(
            "DamageFX DamageFX_AuthoredDieChild\nMajorFX = UNRESISTABLE {CHILD}\nMinorFX = UNRESISTABLE {CHILD}\nAmountForMajorFX = UNRESISTABLE 0\nEnd\n\
             DamageFX DamageFX_AuthoredDieRank\nMajorFX = UNRESISTABLE {SECOND}\nMinorFX = UNRESISTABLE {SECOND}\nAmountForMajorFX = UNRESISTABLE 0\nVeterancyMajorFX = VETERAN UNRESISTABLE {ARMOR}\nVeterancyMinorFX = VETERAN UNRESISTABLE {ARMOR}\nEnd"
        ))
        .unwrap();
    world
        .admit_ocl_application_sources(&[
            "ObjectCreationList OCL_AuthoredDieChild\nCreateObject\nObjectNames = AuthoredDieChild\nCount = 1\nEnd\nEnd\n"
                .into(),
        ])
        .unwrap();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "authored-die-owner.ini".to_owned(),
                source_text,
            )])
            .unwrap(),
        )
        .unwrap();
    world.add_player(crate::game_logic::Player::new(
        0,
        Team::Neutral,
        "Neutral",
        false,
    ));
    world.add_player(crate::game_logic::Player::new(1, Team::USA, "Owner", true));
    world.add_player(crate::game_logic::Player::new(
        2,
        Team::China,
        "Source",
        false,
    ));
    let victim = world
        .create_object("AuthoredDieVictim", Team::USA, Vec3::ZERO)
        .unwrap();
    world.objects.get_mut(&victim).unwrap().owner_player_id = Some(1);
    // The source participates in encoded continuation too: construct it through
    // the same admitted owner instead of installing an unbound raw Object.
    let source = world
        .create_object("AuthoredSource", Team::China, Vec3::ZERO)
        .unwrap();
    world.objects.get_mut(&source).unwrap().owner_player_id = Some(2);
    {
        let mut shroud = world.services.world_services.shroud().lock().unwrap();
        shroud.init_shroud_grid(128., 128.);
        shroud.reveal_map_for_player_permanently(1).unwrap();
        shroud.set_host_object_shroud_status(
            1,
            victim.0,
            generals_sim::object::ObjectShroudStatus::Clear,
        );
        shroud.set_host_object_shroud_status(
            1,
            source.0,
            generals_sim::object::ObjectShroudStatus::Clear,
        );
    }
    (world, victim, source)
}
fn hit(world: &mut GameLogic, victim: ObjectId, source: Option<ObjectId>, amount: f32) {
    world
        .apply_owned_damage(
            victim,
            amount,
            source,
            DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
}

#[test]
fn queued_destroy_keeps_later_authored_fx_and_receiving_camera() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_destroy_keeps_later_authored_fx_and_receiving_camera",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) =
                world("Behavior = DestroyDie DeleteTag\nEnd", &catalog);
            let (peer, peer_id, _) = world("Behavior = DestroyDie DeleteTag\nEnd", &catalog);
            assert_eq!(peer_id, victim);
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![(FIRST, Some(source.0)), (SECOND, Some(source.0))]
            );
            assert!(
                owner.objects.contains_key(&victim),
                "destroy queues removal until its original phase"
            );
            assert!(owner.objects[&victim].status.destroyed);
            assert!(owner.view.session_view.impulse.intensity > 0.);
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
            assert!(!peer.objects[&peer_id].status.on_die_started);
        },
    );
}

#[test]
fn authored_die_uses_incoming_null_or_self_not_retained_damage_history() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_die_uses_incoming_null_or_self_not_retained_damage_history",
        || {
            let (catalog, events) = install();
            for self_source in [false, true] {
                let (mut owner, victim, source) =
                    world("Behavior = KeepObjectDie KeepTag\nEnd", &catalog);
                hit(&mut owner, victim, Some(source), 1.);
                assert_eq!(owner.objects[&victim].condition.damage.last_damage_source, Some(source));
                hit(&mut owner, victim, self_source.then_some(victim), 1000.);
                let expected = self_source.then_some(victim.0);
                assert_eq!(
                    events.try_iter().collect::<Vec<_>>(),
                    vec![(FIRST, expected), (SECOND, expected)]
                );
                assert!(
                    owner
                        .objects_to_destroy
                        .iter()
                        .all(|event| event.id != victim),
                    "Keep does not synthesize DestroyDie"
                );
            }
        },
    );
}

#[test]
fn instant_death_does_not_skip_later_die_interfaces() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "instant_death_does_not_skip_later_die_interfaces",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) =
                world("Behavior = InstantDeathBehavior InstantTag\nEnd", &catalog);
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![(FIRST, Some(source.0)), (SECOND, Some(source.0))]
            );
            assert!(owner.objects[&victim].status.destroyed);
        },
    );
}

#[test]
fn slow_initial_fx_is_inline_and_cannot_revoke_prior_destroy_slot() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "slow_initial_fx_is_inline_and_cannot_revoke_prior_destroy_slot",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) = world(&format!(
                "Behavior = DestroyDie DeleteTag\nEnd\nBehavior = SlowDeathBehavior SlowTag\nDestructionDelay = 1000\nFX = INITIAL {CHILD}\nEnd"
            ), &catalog);
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![
                    (FIRST, Some(source.0)),
                    (CHILD, None),
                    (SECOND, Some(source.0))
                ],
                "INITIAL executes before the next authored Die callback"
            );
            assert!(owner.objects[&victim].life.slow_death.is_some());
            assert!(
                owner.objects[&victim].status.destroyed,
                "Slow cannot undo an earlier destroy request"
            );
            assert_eq!(
                owner
                    .objects_to_destroy
                    .iter()
                    .filter(|event| event.id == victim)
                    .count(),
                1
            );
        },
    );
}

#[test]
fn authored_jet_on_elevated_ground_uses_receiving_ground_effect_before_delete() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_jet_on_elevated_ground_uses_receiving_ground_effect_before_delete",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) = world(&format!(
                "Behavior = JetSlowDeathBehavior JetTag\nDeathTypes = NONE\nFXOnGroundDeath = {CHILD}\nFXInitialDeath = {ARMOR}\nEnd"
            ), &catalog);
            let (object, fixture_partition_object) =
                owner.host_object_and_partition_mut(victim).unwrap();
            object.set_position_with_partition_owner(
                Vec3::new(0., 100., 0.),
                0,
                &mut Default::default(),
                fixture_partition_object,
            );
            object.motion.surface.ground_height = 100.;
            assert!(!object.is_significantly_above_terrain());
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![
                    (FIRST, Some(source.0)),
                    (CHILD, None),
                    (SECOND, Some(source.0))
                ],
                "Jet ground override bypasses the Slow mux and name heuristics"
            );
            assert!(owner.objects[&victim].life.demise.jet_slow_death.is_none());
            assert!(owner.objects[&victim].life.slow_death.is_none());
            assert!(owner.objects[&victim].status.destroyed);
            assert!(owner.objects.contains_key(&victim));
        },
    );
}

#[test]
fn retained_authored_die_receipts_survive_encoded_world_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "retained_authored_die_receipts_survive_encoded_world_restore",
        || {
            let (catalog, events) = install();
            let modules = "Behavior = KeepObjectDie KeepTag\nEnd";
            let (mut owner, victim, source) = world(modules, &catalog);
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(events.try_iter().count(), 2);
            let builder = crate::save_load::SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let (mut restored, restored_id, _) = world(modules, &catalog);
            assert_eq!(restored_id, victim);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.objects[&victim].life.native_die_runtime.completed,
                owner.objects[&victim].life.native_die_runtime.completed
            );
            assert!(restored.objects[&victim].status.on_die_started);
            for world in [&mut owner, &mut restored] {
                let _ = world.mark_object_for_destruction(victim, Some(Team::China));
                assert!(
                    events.try_recv().is_err(),
                    "saved onDie must not replay effects"
                );
            }
        },
    );
}

#[test]
fn bridge_repair_starts_a_new_authored_die_episode() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "bridge_repair_starts_a_new_authored_die_episode",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) = world_with_kind(
                "Behavior = BridgeBehavior BridgeTag\nEnd",
                "BRIDGE STRUCTURE IMMOBILE",
                &catalog,
            );
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![(FIRST, Some(source.0)), (SECOND, Some(source.0))]
            );
            assert!(owner.objects[&victim].status.on_die_started);
            assert!(
                !owner.objects[&victim]
                    .life.native_die_runtime
                    .completed
                    .is_empty()
            );
            assert!(
                owner
                    .objects_to_destroy
                    .iter()
                    .all(|event| event.id != victim)
            );
            owner.apply_owned_healing(victim, 100., None).unwrap();
            assert_eq!(owner.objects[&victim].active_body_ledger.health.current, 100.);
            assert!(!owner.objects[&victim].status.on_die_started);
            assert!(!owner.objects[&victim].status.effectively_dead);
            assert!(
                owner.objects[&victim]
                    .life.native_die_runtime
                    .completed
                    .is_empty()
            );
            assert!(
                events.try_recv().is_err(),
                "repair does not replay Die effects"
            );
            hit(&mut owner, victim, Some(source), 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![(FIRST, Some(source.0)), (SECOND, Some(source.0))],
                "the next actual death delivers each authored callback again"
            );
            assert!(
                !owner.objects[&victim]
                    .life.native_die_runtime
                    .completed
                    .is_empty()
            );
        },
    );
}

#[test]
fn duplicate_create_slots_interleave_with_fx_and_transfer_previous_body_history() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "duplicate_create_slots_interleave_with_fx_and_transfer_previous_body_history",
        || {
            let (catalog, events) = install();
            let (mut owner, victim, source) = world(&format!(
                "Behavior = CreateObjectDie CreateFirst\nCreationList = OCL_AuthoredDieChild\nTransferPreviousHealth = Yes\nEnd\nBehavior = FXListDie Between\nDeathFX = {SECOND}\nEnd\nBehavior = CreateObjectDie CreateLast\nCreationList = OCL_AuthoredDieChild\nTransferPreviousHealth = Yes\nEnd"
            ), &catalog);
            // Retain this fixture's exact Body/armor-FX override on the
            // already admitted child; do not erase its paired constructor data.
            let child = owner.definitions.templates.get_mut("AuthoredDieChild").unwrap();
            child.set_health(100.);
            child.body.armor_sets.push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: None,
                damage_fx: Some("DamageFX_AuthoredDieChild".into()),
            });
            hit(&mut owner, victim, Some(source), 1.);
            hit(&mut owner, victim, None, 1000.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![
                    (FIRST, None),
                    (CHILD, Some(source.0)),
                    (SECOND, None),
                    (CHILD, Some(source.0)),
                    (SECOND, None),
                ],
                "OCL transfer uses historical source; surrounding Die FX uses incoming null"
            );
            let children: Vec<_> = owner
                .objects
                .registered_values()
                .filter(|o| o.identity.template_name == "AuthoredDieChild")
                .collect();
            assert_eq!(children.len(), 2, "each authored Create slot executes once");
            assert!(children.iter().all(|o| o.active_body_ledger.health.current == 99.));
        },
    );
}

#[test]
fn standalone_body_create_receipt_resolves_against_the_receiving_world() {
    let (mut owner, victim, _) = world(
        "Behavior = CreateObjectDie CreateTag\nCreationList = OCL_AuthoredDieChild\nEnd",
        &game_client::fx_list::FXListStore::new(),
    );
    let frame = owner.timing.frame;
    {
        let object = owner.host_object_mut(victim).unwrap();
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let _ = object.take_damage_from_immediate(1000.0, None, frame, &mut health_events);
        let pending = object.life.native_die_runtime.pending_create.expect("pending Create receipt");
        let declaration = object
            .thing()
            .template
            .modules.native_die_declarations
            .as_ref()
            .unwrap()
            .iter()
            .find(|declaration| declaration.source_index == pending)
            .expect("receipt resolves to an authored declaration");
        assert_eq!(declaration.module_tag.as_deref(), Some("CreateTag"));
        match &declaration.kind {
            crate::game_logic::native_die_definition::NativeDieKind::Create {
                config: Some(config),
            } => assert_eq!(config.ocl_name, "OCL_AuthoredDieChild"),
            _ => panic!("pending receipt must identify the authored CreateObjectDie"),
        }
        assert!(object.life.death_effects.pending_create_object_die_spawns.is_empty());
    }
    // Deliver the real bounded-body pending receipt through the receiving
    // owner's continuation. It must resolve the admitted list at this point.
    owner.apply_pending_create_object_die(victim).unwrap();
    assert!(owner
        .host_objects()
        .registered_values()
        .any(|object| object.identity.template_name == "AuthoredDieChild"));
    assert_eq!(
        owner
            .host_object(victim)
            .unwrap()
            .life.native_die_runtime
            .pending_create,
        None
    );
}

#[test]
fn actual_death_weapon_runs_after_kill_credit_before_outer_armor_fx() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_death_weapon_runs_after_kill_credit_before_outer_armor_fx",
        || {
            use crate::game_logic::{HostArmorSet, Player, VeterancyLevel};
            let (catalog, events) = install();
            for blast in [110, 200] {
                let name = format!("AuthoredDieBlast{blast}");
                let mut rows = std::collections::HashMap::new();
                assert_eq!(
                    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
                        &mut rows,
                        &format!(
                            "Weapon {name}\nPrimaryDamage = {blast}\nPrimaryDamageRadius = 100\nDamageType = EXPLOSION\nRadiusDamageAffects = ALLIES ENEMIES NEUTRALS\nProjectileObject = NONE\nClipSize = 1\nClipReloadTime = 0\nDelayBetweenShots = 0\nEnd"
                        ),
                        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal
                    ),
                    1
                );
                let (mut owner, victim, source) = world(&format!(
                    "Behavior = FireWeaponWhenDeadBehavior BlastTag\nStartsActive = Yes\nDeathWeapon = {name}\nEnd\nBehavior = KeepObjectDie KeepTag\nEnd"
                ), &catalog);
                owner
                    .admit_weapon_content_snapshot(rows.into_iter().collect(), &[])
                    .unwrap();
                for (id, team) in [(1, Team::USA), (2, Team::China)] {
                    let mut player = Player::new(id, team, "AuthoredDeathOwner", id == 1);
                    player.alliance_team = id as i32;
                    player.is_alive = true;
                    owner.add_player(player);
                }
                {
                    let object = owner.objects.get_mut(&victim).unwrap();
                    object.owner_player_id = Some(1);
                    object.template_mut().veterancy.experience_value = 100.;
                    object.template_mut().veterancy.experience_values = [100.; 4];
                    object.template_mut().body.armor_sets.push(HostArmorSet {
                        conditions: 0,
                        armor: None,
                        damage_fx: Some("DamageFX_AuthoredDieRank".into()),
                    });
                }
                {
                    let object = owner.objects.get_mut(&source).unwrap();
                    object.owner_player_id = Some(2);
                    object.template_mut().veterancy.is_trainable = true;
                    object.template_mut().veterancy.veterancy_xp_thresholds = [1., 100000., 200000.];
                }
                hit(&mut owner, victim, Some(source), 1000.);
                assert_eq!(
                    owner.objects[&source].veterancy.experience.level,
                    VeterancyLevel::Veteran
                );
                assert_eq!(owner.objects[&source].active_body_ledger.health.maximum, 100.0_f32 * 1.2);
                assert_eq!(
                    owner.objects[&source].active_body_ledger.health.current,
                    (100.0_f32 * 1.2 - blast as f32).max(0.),
                    "kill credit promotes before the synchronous authored blast"
                );
                assert!(
                    owner.objects.contains_key(&source),
                    "dead source remains installed until physical disposal"
                );
                assert_eq!(owner.objects[&source].status.on_die_started, blast == 200);
                assert_eq!(owner.objects[&source].status.destroyed, blast == 200);
                assert_eq!(
                    owner
                        .objects_to_destroy
                        .iter()
                        .filter(|event| event.id == source)
                        .count(),
                    usize::from(blast == 200),
                    "the dead source is queued once while remaining visible to outer ArmorFX"
                );
                assert_eq!(
                    events.try_iter().collect::<Vec<_>>(),
                    vec![
                        (FIRST, Some(source.0)),
                        (SECOND, Some(source.0)),
                        (ARMOR, Some(source.0))
                    ],
                    "outer Armor observes the newly promoted still-resident source after death callbacks"
                );
            }
        },
    );
}

#[test]
fn authored_neutron_die_dispatches_radius_and_air_filters_after_destroy_die() {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use crate::game_logic::Player;
    use crate::game_logic::game_logic::PlayerSideRole;

    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    admit_fixture_objects(
        &mut world,
        &[
            FixtureObject::new("AuthoredNeutronEmitter")
                .kind_of("PROJECTILE")
                .health(100.0)
                .module("Behavior = DestroyDie Retire\nEnd")
                .module(
                    "Behavior = NeutronBlastBehavior Pulse\nBlastRadius = 20\n\
                     AffectAirborne = No\nAffectAllies = No\nEnd",
                ),
            FixtureObject::new("AuthoredNeutronVictim")
                .kind_of("VEHICLE SELECTABLE")
                .health(100.0)
                .energy(20),
            FixtureObject::new("AuthoredNeutronAircraft")
                .kind_of("VEHICLE AIRCRAFT")
                .health(100.0),
        ],
    );
    for (id, team, alliance) in [(0, Team::China, 0), (1, Team::USA, 0), (2, Team::GLA, 1)] {
        let mut player = Player::new(id, team, "neutron fixture", true);
        player.alliance_team = alliance;
        world.add_player(player);
    }
    let mut neutral = Player::new(9, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    world.add_player(neutral);
    let neutral_team = world.host_default_team_id(9).unwrap();

    let center = Vec3::new(100.0, 0.0, 100.0);
    let spawn = |world: &mut GameLogic, name, owner, x| {
        world
            .create_object_for_player(name, owner, center + Vec3::new(x, 0.0, 0.0))
            .unwrap()
    };
    let emitter = spawn(&mut world, "AuthoredNeutronEmitter", 0, 0.0);
    let victim = spawn(&mut world, "AuthoredNeutronVictim", 2, 19.0);
    let out_of_range = spawn(&mut world, "AuthoredNeutronVictim", 2, 20.0);
    let ally = spawn(&mut world, "AuthoredNeutronVictim", 1, 2.0);
    let aircraft = spawn(&mut world, "AuthoredNeutronAircraft", 2, 1.0);
    assert_eq!(world.get_player(2).unwrap().power_produced, 40);
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    assert!(world.partition_manager.is_registered(victim.0));

    let result = world
        .apply_owned_kill(emitter, DamageType::Unresistable, HostDeathType::Detonated)
        .unwrap()
        .unwrap();
    assert!(result.destroyed());
    let husk = world.host_object(victim).unwrap();
    assert!(husk.is_unmanned(), "authored Die slot must run after DestroyDie");
    assert_eq!(husk.identity.team_instance_id, Some(neutral_team));
    assert_eq!(husk.active_body_ledger.health.current, 100.0);
    assert_eq!(world.get_player(2).unwrap().power_produced, 20);
    for id in [out_of_range, ally, aircraft] {
        assert!(!world.host_object(id).unwrap().is_unmanned());
    }
}
