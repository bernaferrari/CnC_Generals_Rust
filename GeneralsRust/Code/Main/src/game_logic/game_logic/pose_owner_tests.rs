//! Ordinary Main pose writes and owner notifications; no fake queue insertion.
use crate::game_logic::TeamFactoryFixture as _;
use super::*;
use crate::game_logic::GameLogic;
use game_engine::common::ascii_string::AsciiString;
use glam::IVec3 as ICoord3D;
use game_engine::polygon_trigger::PolygonTrigger;

fn trigger(id: i32, name: &str) -> PolygonTrigger {
    PolygonTrigger::new(
        id,
        AsciiString::from(name),
        vec![
            ICoord3D::new(100, 0, 0),
            ICoord3D::new(130, 0, 0),
            ICoord3D::new(130, 30, 0),
            ICoord3D::new(100, 30, 0),
        ],
    )
}

fn fixture(area: &PolygonTrigger) -> (GameLogic, ObjectId) {
    // C++ ThingFactory builds Objects only from INI it parsed into module
    // data (ThingFactory.cpp parseObjectDefinition); admit the source as content.
    let source = r#"
Object PoseOwnerProbe
  Draw = W3DModelDraw ModuleTag_Draw
    DefaultConditionState
      Model = PoseOwnerProbe
    End
  End
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([("pose_owner.ini".to_string(), source.to_string())])
        .expect("fixture Object content admitted before NewGame");
    logic
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[area.clone()]);
    logic
        .host_trigger_world
        .lock()
        .unwrap()
        .set_current_frame(37);
    let id = logic
        .create_object("PoseOwnerProbe", Team::USA, Vec3::new(90.0, 0.0, 10.0))
        .unwrap();
    (logic, id)
}

fn trigger_pose(logic: &GameLogic, id: ObjectId) -> (i32, i32) {
    let entries = logic.host_trigger_world.lock().unwrap().capture();
    let entry = entries.iter().find(|e| e.object_id == id.0).unwrap();
    (entry.i_x, entry.i_y)
}

fn pose_translation_keeps_physics_rotation_axes_case() {
    let mut template = ThingTemplate::new("PoseRotationProbe");
    template.add_kind_of(KindOf::Vehicle);
    let mut object = Object::new(template, ObjectId(17), Team::USA);
    object.apply_physics_ypr(0.0, 0.35, 0.25);
    let before = object.get_transform_matrix();
    assert_ne!(
        before.y_axis,
        glam::Mat4::IDENTITY.y_axis,
        "fixture has actual pitch/roll"
    );
    object.set_position(Vec3::new(7.0, 4.0, 11.0));
    let after = object.get_transform_matrix();
    assert_eq!(
        after.x_axis, before.x_axis,
        "C++ Thing::setPosition changes translation only"
    );
    assert_eq!(after.y_axis, before.y_axis);
    assert_eq!(after.z_axis, before.z_axis);
    assert_eq!(object.get_position(), Vec3::new(7.0, 4.0, 11.0));
}

fn pose_physics_translation_notifies_own_trigger_before_census_case() {
    let area_a = trigger(27101, "PoseAreaA");
    let area_b = trigger(27102, "PoseAreaB");
    let (mut a, aid) = fixture(&area_a);
    let (b, bid) = fixture(&area_b);
    assert_eq!(aid, bid, "same allocator-local identity in distinct owners");
    assert_eq!(trigger_pose(&a, aid), (90, 10));
    let frame = a.timing.frame;
    // The owning world's PhysicsBehavior phase: force integration, then the
    // contact step whose pose write goes through this world's partition owner
    // (PhysicsUpdate.cpp update -> Object::setPosition).
    {
        let object = a.host_object_mut(aid).unwrap();
        object.set_velocity_per_tick(Vec3::new(15.0, 0.0, 0.0));
        object.integrate_physics_force_phase(frame);
    }
    let _ = a.drive_owned_contact(
        aid,
        crate::game_logic::object::MotionContact::Start(0.0),
        crate::game_logic::object::Object::step_motion_contact_with_effects,
    );
    let position = a.host_object(aid).unwrap().get_position();
    assert!(
        position.x > 100.0,
        "real physics translation reached the authored polygon"
    );
    assert_eq!(
        trigger_pose(&a, aid),
        (position.x as i32, position.z as i32),
        "physics pose transition must update its owning trigger state immediately"
    );
    assert!(
        a.host_trigger_world
            .lock()
            .unwrap()
            .did_enter(aid.0, &area_a, 37)
    );
    assert_eq!(
        trigger_pose(&b, bid),
        (90, 10),
        "another same-ID world is unaffected"
    );
    // Do not inject a script census here: that would mask the stale transition.
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&a)
        .unwrap();
    let saved = snapshot.objects[&aid].triggers.as_ref().unwrap();
    assert_eq!((saved.i_x, saved.i_y), trigger_pose(&a, aid));
}

fn explicit_pose_uses_receiving_trigger_and_team_owners_case() {
    let area_a = trigger(27111, "PoseOwnerReceivingArea");
    let area_b = PolygonTrigger::new(
        27112,
        AsciiString::from("PoseOwnerForeignArea"),
        vec![
            ICoord3D::new(200, 0, 0),
            ICoord3D::new(230, 0, 0),
            ICoord3D::new(230, 30, 0),
            ICoord3D::new(200, 30, 0),
        ],
    );
    let (mut receiving, id) = fixture(&area_a);
    let (foreign, foreign_id) = fixture(&area_b);
    assert_eq!(id, foreign_id, "world-local IDs collide by construction");

    let mut effects = crate::game_logic::ScriptPresentationEffects::default();
    {
        let GameLogic {
            objects,
            partition_manager,
            host_trigger_world,
            team_factory,
            ..
        } = &mut receiving;
        objects
            .get_mut(&id)
            .unwrap()
            .set_position_with_effects(
                Vec3::new(110.0, 0.0, 10.0),
                37,
                &mut effects.reborrow_for_world(partition_manager, host_trigger_world, team_factory),
            );
    }
    assert!(receiving
        .host_trigger_world
        .lock()
        .unwrap()
        .did_enter(id.0, &area_a, 37));
    assert!(
        !foreign
            .host_trigger_world
            .lock()
            .unwrap()
            .did_enter(foreign_id.0, &area_b, 37),
        "same-ID foreign world must not receive this synchronous edge"
    );
}

fn owned_position_completion_uses_receiving_trigger_world_case() {
    let area_a = trigger(27121, "OwnedPositionReceivingArea");
    let area_b = PolygonTrigger::new(
        27122,
        AsciiString::from("OwnedPositionForeignArea"),
        vec![
            ICoord3D::new(200, 0, 0),
            ICoord3D::new(230, 0, 0),
            ICoord3D::new(230, 30, 0),
            ICoord3D::new(200, 30, 0),
        ],
    );
    let (mut receiving, id) = fixture(&area_a);
    let (foreign, foreign_id) = fixture(&area_b);
    assert_eq!(id, foreign_id, "world-local IDs collide by construction");

    assert!(receiving.set_owned_object_position_with_effects(
        id,
        Vec3::new(110.0, 0.0, 10.0),
        37,
        &mut crate::game_logic::ScriptPresentationEffects::default(),
    ));
    assert!(
        receiving
            .host_trigger_world
            .lock()
            .unwrap()
            .did_enter(id.0, &area_a, 37)
    );
    assert!(
        !foreign
            .host_trigger_world
            .lock()
            .unwrap()
            .did_enter(foreign_id.0, &area_b, 37),
        "owner completion after presentation must use the driving world"
    );
}

#[test]
fn owned_position_marks_same_id_teams_through_the_receiving_factory_after_trigger_edge() {
    isolated_at(
        module_path!(),
        "owned_position_marks_same_id_teams_through_the_receiving_factory_after_trigger_edge",
        owned_position_marks_same_id_teams_case,
    );
}

fn owned_position_marks_same_id_teams_case() {
    use game_engine::common::dict::Dict;
    use game_engine::common::well_known_keys::{
        key_team_is_singleton, key_team_name, key_team_owner,
    };

    let area_a = trigger(27201, "BorrowedTeamEdge");
    let area_b = trigger(27201, "BorrowedTeamEdge");
    let (mut world_a, id_a) = fixture(&area_a);
    let (mut world_b, id_b) = fixture(&area_b);
    assert_eq!(id_a, id_b, "world-local ObjectIds intentionally collide");

    let install_team = |world: &GameLogic| {
        let mut definition = Dict::new();
        definition.set_ascii_string(key_team_name(), "BorrowedEdgeTeam");
        definition.set_ascii_string(key_team_owner(), "");
        definition.set_bool(key_team_is_singleton(), false);
        let mut factory = world.team_factory.lock().expect("world team factory");
        factory
            .init_team(
                "BorrowedEdgeTeam".into(),
                "".into(),
                false,
                Some(&definition),
            )
            .expect("team definition");
        factory
            .create_inactive_team("BorrowedEdgeTeam")
            .and_then(|team| team.read().ok().map(|team| team.get_id()))
            .expect("team instance")
    };
    let team_a = install_team(&world_a);
    let team_b = install_team(&world_b);
    assert_eq!(team_a, team_b, "world-local team IDs intentionally collide");
    for (world, id) in [(&mut world_a, id_a), (&mut world_b, id_b)] {
        let object = world.host_object_mut(id).expect("admitted object");
        object.identity.team_instance_name = "BorrowedEdgeTeam".into();
        object.identity.team_instance_id = Some(team_a);
    }

    assert!(world_a.set_owned_object_position_with_effects(
        id_a,
        Vec3::new(110.0, 0.0, 10.0),
        37,
        &mut Default::default(),
    ));
    assert_eq!(
        world_a.team_factory.read(|factory| factory.instances().find_by_id(team_a).map(|team| team.read().unwrap().did_enter_or_exit())).unwrap(),
        true,
        "the trigger edge sets its owning world's Team bit synchronously"
    );
    assert_eq!(
        world_b.team_factory.read(|factory| factory.instances().find_by_id(team_b).map(|team| team.read().unwrap().did_enter_or_exit())).unwrap(),
        false,
        "same ObjectId and TeamId in a peer world remain untouched"
    );
}

#[test]
fn borrowed_pose_marks_same_id_team_in_receiving_world() {
    isolated_at(
        module_path!(),
        "borrowed_pose_marks_same_id_team_in_receiving_world",
        borrowed_pose_marks_same_id_team_in_receiving_world_case,
    );
}

fn borrowed_pose_marks_same_id_team_in_receiving_world_case() {
    use game_engine::common::dict::Dict;
    use game_engine::common::well_known_keys::{
        key_team_is_singleton, key_team_name, key_team_owner,
    };

    let area = trigger(27202, "DirectBorrowedTeamEdge");
    let (mut world_a, id_a) = fixture(&area);
    let (mut world_b, id_b) = fixture(&area);
    assert_eq!(id_a, id_b, "world-local ObjectIds intentionally collide");

    let install_team = |world: &GameLogic| {
        let mut definition = Dict::new();
        definition.set_ascii_string(key_team_name(), "DirectBorrowedEdgeTeam");
        definition.set_ascii_string(key_team_owner(), "");
        definition.set_bool(key_team_is_singleton(), false);
        let mut factory = world.team_factory.lock().expect("world team factory");
        factory
            .init_team(
                "DirectBorrowedEdgeTeam".into(),
                "".into(),
                false,
                Some(&definition),
            )
            .expect("team definition");
        factory
            .create_inactive_team("DirectBorrowedEdgeTeam")
            .and_then(|team| team.read().ok().map(|team| team.get_id()))
            .expect("team instance")
    };
    let team_a = install_team(&world_a);
    let team_b = install_team(&world_b);
    assert_eq!(team_a, team_b, "world-local TeamIds intentionally collide");
    for (world, team_id) in [(&mut world_a, team_a), (&mut world_b, team_b)] {
        let object = world.host_object_mut(id_a).expect("admitted object");
        object.identity.team_instance_name = "DirectBorrowedEdgeTeam".into();
        object.identity.team_instance_id = Some(team_id);
    }
    let mut effects = crate::game_logic::ScriptPresentationEffects::default();
    world_a.objects.get_mut(&id_a).expect("admitted object").set_position_with_effects(
        Vec3::new(110.0, 0.0, 10.0),
        37,
        &mut effects.reborrow_for_world(
            &mut world_a.partition_manager,
            &world_a.host_trigger_world,
            &world_a.team_factory,
        ),
    );
    assert_eq!(
        world_a.team_factory.read(|factory| factory.instances().find_by_id(team_a).map(|team| team.read().unwrap().did_enter_or_exit())).unwrap(),
        true,
        "the driving world marks its Team immediately after crossing the trigger"
    );
    assert_eq!(
        world_b.team_factory.read(|factory| factory.instances().find_by_id(team_b).map(|team| team.read().unwrap().did_enter_or_exit())).unwrap(),
        false,
        "the same IDs in a peer world remain untouched"
    );
}

fn pose_setter_clone_and_current_snapshot_are_inert_controls_case() {
    let area = trigger(27103, "PoseControl");
    let (mut logic, id) = fixture(&area);
    {
        // C++ Object::setPosition updates its own PartitionManager entry.
        let (object, partition) = logic.host_object_and_partition_mut(id).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(110.0, 2.0, 10.0),
            0,
            &mut Default::default(),
            partition,
        );
    }
    let before = format!("{:?}", logic.host_trigger_world.lock().unwrap().capture());
    let object = logic.host_object(id).unwrap();
    let cloned = object.clone();
    assert_eq!(cloned.get_position(), object.get_position());
    assert_eq!(cloned.get_transform_matrix(), object.get_transform_matrix());
    let encoded = serde_json::to_vec(object).unwrap();
    let decoded: Object = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(decoded.get_position(), object.get_position());
    assert_eq!(
        format!("{:?}", logic.host_trigger_world.lock().unwrap().capture()),
        before
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&logic).unwrap();
    assert_eq!(
        snapshot.objects.get(&id).unwrap().geometry.position,
        object.get_position()
    );
    assert_eq!(
        format!("{:?}", logic.host_trigger_world.lock().unwrap().capture()),
        before
    );
}

fn pose_default_public_update_keeps_transform_and_saved_geometry_coherent_case() {
    let area = trigger(27104, "PosePublicUpdate");
    let (mut logic, id) = fixture(&area);

    let _ = logic.update_with_dt(1.0 / 30.0);
    let object = logic.host_object(id).unwrap();
    assert_eq!(
        object.get_position(),
        object.get_transform_matrix().w_axis.truncate()
    );
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&logic)
        .unwrap();
    assert_eq!(
        snapshot.objects.get(&id).unwrap().geometry.position,
        object.get_position()
    );
}

#[test]
fn pose_translation_keeps_physics_rotation_axes() {
    isolated_at(
        module_path!(),
        "pose_translation_keeps_physics_rotation_axes",
        || {
            pose_translation_keeps_physics_rotation_axes_case();
        },
    );
}

#[test]
fn pose_physics_translation_notifies_own_trigger_before_census() {
    isolated_at(
        module_path!(),
        "pose_physics_translation_notifies_own_trigger_before_census",
        || {
            pose_physics_translation_notifies_own_trigger_before_census_case();
        },
    );
}

#[test]
fn pose_setter_clone_and_current_snapshot_are_inert_controls() {
    isolated_at(
        module_path!(),
        "pose_setter_clone_and_current_snapshot_are_inert_controls",
        || {
            pose_setter_clone_and_current_snapshot_are_inert_controls_case();
        },
    );
}

#[test]
fn pose_default_public_update_keeps_transform_and_saved_geometry_coherent() {
    isolated_at(
        module_path!(),
        "pose_default_public_update_keeps_transform_and_saved_geometry_coherent",
        || {
            pose_default_public_update_keeps_transform_and_saved_geometry_coherent_case();
        },
    );
}

#[test]
fn explicit_pose_uses_receiving_trigger_and_team_owners() {
    isolated_at(
        module_path!(),
        "explicit_pose_uses_receiving_trigger_and_team_owners",
        explicit_pose_uses_receiving_trigger_and_team_owners_case,
    );
}

#[test]
fn owned_position_completion_uses_receiving_trigger_world() {
    isolated_at(
        module_path!(),
        "owned_position_completion_uses_receiving_trigger_world",
        owned_position_completion_uses_receiving_trigger_world_case,
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn isolated_at(module_path: &str, test: &str, run: impl FnOnce()) {
    use std::io::Read;
    use std::process::Stdio;

    const CHILD: &str = "GENERALS_OBJECT_POSE_OWNER_CHILD";
    let module = module_path.split_once("::").unwrap().1;
    let exact = format!("{module}::{test}");
    if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
        // Recent CommonServices/MainServices binding requires an owning session
        // for DamageFX stores, ThingFactory, and snapshot capture used by pose
        // owner fixtures. Install ephemeral services for the child process.
        use std::sync::Arc;
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let main = Arc::new(crate::main_services::MainServices::new());
            crate::main_services::with_main_services(&main, run);
        });
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, &exact)
        // Staged worlds can coexist on this libtest thread. Size it before
        // the child binds its services so the fixture stays on that thread.
        .env("RUST_MIN_STACK", crate::parallel_harness::HARNESS_THREAD_STACK.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn exact pose owner regression");
    // Drain both pipes while the child runs; verbose failure output must not
    // fill a pipe and turn an assertion into a misleading watchdog timeout.
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes)
                .expect("drain pose owner child");
            bytes
        })
    });
    // A hang watchdog, not a speed assertion: a full parallel suite on a
    // loaded machine can take well past 30 s to finish one child, and children
    // that boot retail definitions take tens of seconds on their own.
    // POSE_OWNER_CHILD_TIMEOUT_SECS overrides it for slower hosts.
    const CHILD_WATCHDOG_SECS: u64 = 300;
    let limit = std::env::var("POSE_OWNER_CHILD_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(CHILD_WATCHDOG_SECS);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(limit);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll pose owner child") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            child.kill().expect("kill stalled pose owner child");
            break child.wait().expect("reap stalled pose owner child");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output = readers.map(|reader| {
        String::from_utf8_lossy(&reader.join().expect("join pose owner reader")).into_owned()
    });
    assert!(
        !timed_out,
        "pose owner child {exact} exceeded {limit} seconds: {output:?}"
    );
    assert!(
        status.success(),
        "pose owner child {exact} failed: {status}: {output:?}"
    );
    assert!(
        output[0].contains("1 passed; 0 failed"),
        "exact child ran no regression: {exact}: {output:?}"
    );
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn isolated_at(_: &str, _: &str, run: impl FnOnce()) {
    use std::sync::Arc;
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let main = Arc::new(crate::main_services::MainServices::new());
        crate::main_services::with_main_services(&main, run);
    });
}
