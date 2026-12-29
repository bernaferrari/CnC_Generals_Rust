//! CPP PhysicsUpdate: returned falling hit -> current effective death/SPLATTED;
//! clear FREEFALL -> resting Object::kill (max health + m_kill).
use crate::game_logic::{GameLogic, ObjectId, Player, Team};
use game_engine::common::ini::ini_fx_list as fx;
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use glam::Mat4 as Matrix3D;
use gamelogic::helpers::HostFxObjectPose;
use glam::Vec3;
use std::sync::mpsc::{Receiver, Sender, channel};

const DIE: &str = "FX_LandingPhaseDie";
const ARMOR: &str = "FX_LandingPhaseArmor";
const RULES: &str = "DamageFX_LandingPhase";
const ZERO_ARMOR: &str = "Armor_LandingPhaseUnresistableZero";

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
        panic!("landing Die/Armor must retain receiving object-form dispatch");
    }
    fn do_fx_obj_host(&self, _: &HostFxObjectPose, secondary: Option<&HostFxObjectPose>) {
        self.1
            .send((self.0, secondary.map(|pose| pose.id)))
            .unwrap();
    }
}
fn install() -> (Receiver<(&'static str, Option<u32>)>, game_client::fx_list::FXListStore) {
    let (send, receive) = channel();
    let mut catalog = game_client::fx_list::FXListStore::new();
    for name in [DIE, ARMOR] {
        let mut definition = fx::FXList::new(name.into());
        definition.add_nugget(fx::FXNugget::ViewShake {
            shake_type: fx::CameraShakeType::Normal,
        });
        let mut list = game_client::fx_list::FXList::from_definition(&definition);
        list.add_fx_nugget(Box::new(Observe(name, send.clone())));
        catalog.add_fx_list(name.into(), list);
    }
    (receive, catalog)
}
fn world() -> (GameLogic, ObjectId) {
    world_fx(None)
}
/// C++ FXList.ini is session content: the receiving world admits its
/// catalog before any Object exists.
fn world_fx(catalog: Option<&game_client::fx_list::FXListStore>) -> (GameLogic, ObjectId) {
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "physics_landing_phase.ini".into(),
        format!(
            r#"
Object LandingPhaseVictim
  KindOf = VEHICLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  ArmorSet
    Conditions = None
    Armor = {ZERO_ARMOR}
    DamageFX = {RULES}
  End
  Behavior = PhysicsBehavior Physics
    KillWhenRestingOnGround = Yes
  End
  Behavior = FXListDie FX
    DeathFX = {DIE}
  End
  Behavior = KeepObjectDie Keep
  End
End
"#
        ),
    )])
    .unwrap();
    let mut armor = generals_sim::armor::ArmorTemplate::new();
    armor.set_default(1.);
    armor.set_coefficient(generals_sim::damage::DamageType::Unresistable, 0.);
    let mut definitions = generals_sim::armor::ArmorDefinitions::new();
    definitions.register_template(ZERO_ARMOR, armor);
    let mut world = GameLogic::new();
    // DamageFX.ini is receiving-world content: ActiveBody::doDamageFX reads
    // the armor set's DamageFX row from this session (ActiveBody.cpp:307-315).
    assert_eq!(
        world
            .admit_damage_fx_source(&format!(
                r#"
DamageFX {RULES}
  AmountForMajorFX = FALLING 1
  MajorFX = FALLING {ARMOR}
  MinorFX = FALLING {ARMOR}
  AmountForMajorFX = UNRESISTABLE 1
  MajorFX = UNRESISTABLE {ARMOR}
  MinorFX = UNRESISTABLE {ARMOR}
End
"#
            ))
            .expect("receiving DamageFX rows"),
        1
    );
    if let Some(catalog) = catalog {
        world.admit_fx_catalog(catalog.clone());
    }
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    world.add_player(Player::new(1, Team::USA, "Local", true));
    world.admit_receiving_module_content(content).unwrap();
    world.admit_armor_definitions(std::sync::Arc::new(definitions));
    let id = world
        .create_object_for_player("LandingPhaseVictim", 1, Vec3::ZERO)
        .unwrap();
    let mut shroud = world.services.world_services.shroud().lock().unwrap();
    shroud.init_shroud_grid(128., 128.);
    shroud.reveal_map_for_player_permanently(1).unwrap();
    shroud.set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Clear);
    drop(shroud);
    (world, id)
}
fn resting(world: &mut GameLogic, id: ObjectId) {
    let object = world.objects.get_mut(&id).unwrap();
    object.active_body_ledger.health.current = 40.;
    assert!(
        object.motion.collision.kill_when_resting_on_ground,
        "receiving authored PhysicsBehavior, not snapshot-only fixture mutation"
    );
    object.motion.physics_motion.is_in_freefall = true;
    object.set_status_disabled_freefall(true);
    object.movement.velocity = Vec3::ZERO;
    object.model_condition_bits |=
        1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_FREEFALL;
}
fn assert_dead_owner(world: &GameLogic, id: ObjectId) {
    let object = &world.objects[&id];
    assert_eq!(object.active_body_ledger.health.current, 0.);
    assert!(
        object.status.on_die_started,
        "actual installed onDie, not standalone peel"
    );
    for tag in ["FX", "Keep"] {
        let declaration = object
            .thing()
            .template
            .modules.native_die_declarations
            .as_ref()
            .unwrap()
            .iter()
            .find(|declaration| declaration.module_tag.as_deref() == Some(tag))
            .expect("authored Die slot");
        assert!(
            object
                .life.native_die_runtime
                .completed
                .contains(&declaration.source_index),
            "authored {tag} slot must complete"
        );
    }
    assert_eq!(
        world.objects.registered_len(),
        1,
        "KeepObjectDie leaves identity installed"
    );
    assert_eq!(world.objects_to_destroy.len(), 0);
    assert!(!object.status.disabled_freefall);
}

#[test]
fn bulk_stamp_kill_bit_runs_installed_die_before_armor_and_survives_encoded_continuation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "bulk_stamp_kill_bit_runs_installed_die_before_armor_and_survives_encoded_continuation",
        || {
            let (events, catalog) = install();
            let (mut owner, id) = world_fx(Some(&catalog));
            let (peer, peer_id) = world_fx(Some(&catalog));
            assert_eq!(id, peer_id);
            resting(&mut owner, id);
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let (mut restored, restored_id) = world_fx(Some(&catalog));
            assert_eq!(id, restored_id);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            for candidate in [&mut owner, &mut restored] {
                candidate.stamp_airborne_targets_from_locomotor(&[id]);
                assert_dead_owner(candidate, id);
                assert!(candidate.view.session_view.impulse.intensity > 0.);
                assert_eq!(
                    events.try_iter().collect::<Vec<_>>(),
                    vec![(DIE, None), (ARMOR, None)]
                );
            }
            // Armor coefficient zero proves Object::kill's m_kill path; merely
            // sending current HP as ordinary UNRESISTABLE damage leaves 40 HP.
            assert_eq!(peer.objects[&id].active_body_ledger.health.current, 100.);
            assert!(!peer.objects[&id].status.on_die_started);
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
            let post = builder.create_world_snapshot(&owner).unwrap();
            let post_bytes = generals_save::codec::encode(&post).unwrap();
            let post =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&post_bytes).unwrap();
            builder.restore_from_snapshot(&post, &mut restored).unwrap();
            restored.stamp_airborne_targets_from_locomotor(&[id]);
            assert!(
                events.try_recv().is_err(),
                "completed saved onDie cannot replay"
            );
            assert_dead_owner(&restored, id);
        },
    );
}

#[test]
fn actual_shock_stun_fall_completes_installed_die_before_self_source_armor() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_shock_stun_fall_completes_installed_die_before_self_source_armor",
        || {
            let (events, catalog) = install();
            let (mut owner, id) = world_fx(Some(&catalog));
            let (peer, peer_id) = world_fx(Some(&catalog));
            assert_eq!(id, peer_id);
            let (object, fixture_partition_object) =
                owner.host_object_and_partition_mut(id).unwrap();
            object.set_position_with_partition_owner(
                Vec3::new(0., 1., 0.),
                0,
                &mut Default::default(),
                fixture_partition_object,
            );
            object.motion.shock.stun_frames = 20;
            object.motion.shock.allow_bounce = false;
            object.motion.shock.was_airborne = true;
            object.motion.physics_motion.was_airborne_last_frame = true;
            object.set_velocity_per_tick(Vec3::new(0., -10., 0.));
            object.motion.physics.physics_mass = 1.;
            object.motion.collision.min_fall_speed_for_damage = 0.;
            object.motion.collision.fall_height_damage_factor = 100.;
            owner.tick_shock_stun_all();
            assert_dead_owner(&owner, id);
            assert!(owner.view.session_view.impulse.intensity > 0.);
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                vec![(DIE, Some(id.0)), (ARMOR, Some(id.0))]
            );
            assert_ne!(
                owner.objects[&id].model_condition_bits
                    & (1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_SPLATTED),
                0
            );
            assert_eq!(peer.objects[&id].active_body_ledger.health.current, 100.);
            assert!(!peer.objects[&id].status.on_die_started);
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
        },
    );
}

#[test]
fn stamp_clears_freefall_before_resting_request_and_rereads_effective_death_for_splatted() {
    use crate::game_logic::object::{ContactStep, StampContact};
    let (mut owner, id) = world();
    resting(&mut owner, id);
    let (object, partition) = owner.host_object_and_partition_mut(id).unwrap();
    let ContactStep::Damage { request, .. } = object.step_stamp_contact_with_effects(
        StampContact::Start(0.),
        false,
        0,
        None,
        None,
        &mut crate::game_logic::ScriptPresentationEffects::default().reborrow_for_object(partition),
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    ) else {
        panic!("resting kill must yield at actual Body boundary");
    };
    assert!(request.kill);
    assert!(request.source.is_none());
    assert_eq!(
        request.kind,
        crate::game_logic::combat::DamageType::Unresistable
    );
    assert!(!object.status.disabled_freefall, "CPP875 precedes kill891");
    assert!(!object.motion.physics_motion.is_in_freefall);
    assert_eq!(
        object.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_FREEFALL),
        0
    );

    // A rejected/dead falling attempt can return nonlethal while current Body
    // is still effectively dead. CPP865 observes the Body after that return.
    object.motion.collision.kill_when_resting_on_ground = false;
    object.active_body_ledger.health.current = 0.;
    object.status.effectively_dead = true;
    object.status.destroyed = false;
    object.motion.physics_motion.was_airborne_last_frame = true;
    object.set_velocity_per_tick(Vec3::new(0., -10., 0.));
    object.motion.collision.min_fall_speed_for_damage = 0.;
    object.motion.collision.fall_height_damage_factor = 100.;
    object.set_status_disabled_freefall(true);
    owner.stamp_airborne_targets_from_locomotor(&[id]);
    assert_ne!(
        owner.objects[&id].model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_SPLATTED),
        0
    );
    assert!(
        !owner.objects[&id].status.on_die_started,
        "already-dead Body cannot invoke onDie again"
    );
}
