//! Regression coverage for world-pinned object resolution in the legacy
//! FXList ID-entry compatibility path.

use super::*;
use gamelogic::common::DefaultThingTemplate;
use generals_presentation::fx::HostFxObjectPose;
use generals_sim::object::ObjectStatusMaskType;
use std::sync::mpsc;

#[derive(Debug, PartialEq)]
enum ResolutionObservation {
    Live {
        primary_template: String,
        primary_pos: Coord3D,
        secondary_template: String,
        secondary_pos: Coord3D,
    },
    Host {
        primary_pos: Coord3D,
        secondary_pos: Option<Coord3D>,
    },
}

struct ResolutionNugget(mpsc::Sender<ResolutionObservation>);

impl FXNugget for ResolutionNugget {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("object-resolution regression must retain the object route");
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        let primary = primary.expect("live primary object");
        let secondary = secondary.expect("live secondary object");
        self.0
            .send(ResolutionObservation::Live {
                primary_template: primary.get_template().get_name().as_str().to_owned(),
                primary_pos: *primary.get_position(),
                secondary_template: secondary.get_template().get_name().as_str().to_owned(),
                secondary_pos: *secondary.get_position(),
            })
            .unwrap();
    }

    fn do_fx_obj_host(
        &self,
        primary: &HostFxObjectPose,
        secondary: Option<&HostFxObjectPose>,
    ) {
        self.0
            .send(ResolutionObservation::Host {
                primary_pos: primary.position,
                secondary_pos: secondary.map(|pose| pose.position),
            })
            .unwrap();
    }
}

fn install_resolution_fx(name: &str) -> mpsc::Receiver<ResolutionObservation> {
    let (sender, receiver) = mpsc::channel();
    let mut fx = FXList::new();
    fx.add_fx_nugget(Box::new(ResolutionNugget(sender)));
    with_fx_list_store_mut(|store| store.add_fx_list(name.into(), fx));
    receiver
}

fn live_object(id: u32, template: &str, position: Coord3D) -> Arc<RwLock<Object>> {
    let mut template_data = DefaultThingTemplate::new(template.into());
    // Visibility is intentionally neutralized: this regression isolates object
    // identity resolution, while partition/shroud behavior is covered elsewhere.
    template_data.add_kind_of(generals_sim::kind_of::classic::KindOf::AlwaysVisible);
    let object = Arc::new(RwLock::new(Object::new_raw(
        Arc::new(template_data),
        id,
        ObjectStatusMaskType::none(),
        None,
    )));
    object.write().unwrap().set_position(&position).unwrap();
    object
}

fn admit_object(world: &Arc<WorldServices>, object: &Arc<RwLock<Object>>) {
    gamelogic::system::engine_stores::with_world_services(world, || {
        gamelogic::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
    });
}

fn host_pose(id: u32, position: Coord3D) -> HostFxObjectPose {
    HostFxObjectPose {
        id,
        position,
        transform: Matrix3D::IDENTITY,
        player_index: 0,
        bounding_circle_radius: 10.0,
        is_shrouded: false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn receiving_world_resolves_live_objects_instead_of_foreign_active_world() {
    crate::test_support::ensure_ambient_host();
    const MARKER: &str = "GENERALS_FX_OBJECT_RESOLUTION_OWNER_CHILD";
    const TEST: &str = "fx_list::object_resolution_owner_tests::receiving_world_resolves_live_objects_instead_of_foreign_active_world";
    if std::env::var_os(MARKER).is_none() {
        super::borrowed_owner_tests::run_child(TEST, MARKER);
        return;
    }

    const PRIMARY_ID: u32 = 0x00F8_0B20;
    const SECONDARY_ID: u32 = 0x00F8_0B21;
    const FX: &str = "FX_ReceivingWorldLiveObjectResolution";
    gamelogic::player::player_list()
        .write()
        .unwrap()
        .set_local_player_index(0);

    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(10.0, 20.0, 0.0);
    let owner_secondary_pos = Coord3D::new(30.0, 40.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-10.0, -20.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-30.0, -40.0, 0.0);

    admit_object(
        &owner,
        &live_object(PRIMARY_ID, "FX_OwnerPrimary", owner_primary_pos),
    );
    admit_object(
        &owner,
        &live_object(SECONDARY_ID, "FX_OwnerSecondary", owner_secondary_pos),
    );
    admit_object(
        &foreign,
        &live_object(PRIMARY_ID, "FX_ForeignPrimary", foreign_primary_pos),
    );
    admit_object(
        &foreign,
        &live_object(SECONDARY_ID, "FX_ForeignSecondary", foreign_secondary_pos),
    );

    let observations = install_resolution_fx(FX);
    // The foreign world is deliberately active at the callback point. A legacy
    // TheGameLogic lookup would resolve these same IDs to the foreign objects.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        // The legacy visibility gate still reads the active world's local-player
        // slot. Keep that orthogonal gate open so this test isolates object
        // identity resolution rather than repartitioning FX visibility.
        gamelogic::player::player_list()
            .write()
            .unwrap()
            .set_local_player_index(0);
        assert!(do_named_fx_obj_in_world(
            FX,
            Some(PRIMARY_ID),
            Some(SECONDARY_ID),
            None,
            Some(&owner),
        ));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Live {
            primary_template: "FX_OwnerPrimary".into(),
            primary_pos: owner_primary_pos,
            secondary_template: "FX_OwnerSecondary".into(),
            secondary_pos: owner_secondary_pos,
        }],
        "both primary and secondary live-object resolution must use the receiving world"
    );
}


struct PositionalNugget(mpsc::Sender<()>);

impl FXNugget for PositionalNugget {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        self.0.send(()).unwrap();
    }
}

fn install_positional_fx(name: &str) -> mpsc::Receiver<()> {
    let (sender, receiver) = mpsc::channel();
    let mut fx = FXList::new();
    fx.add_fx_nugget(Box::new(PositionalNugget(sender)));
    with_fx_list_store_mut(|store| store.add_fx_list(name.into(), fx));
    receiver
}

fn shrouded_positional_world(local_index: i32, reveal_mask: u32, pos: Coord3D) -> Arc<WorldServices> {
    let world = gamelogic::system::engine_stores::new_world_services();
    world
        .players()
        .write()
        .unwrap()
        .set_local_player_index(local_index);
    let shroud = world.shroud_control();
    shroud.init_grid(500.0, 500.0).expect("shroud grid");
    shroud.reveal(&pos, 75.0, reveal_mask).expect("shroud reveal");
    world
}

fn run_positional_fx_in_owner(fx_name: &str, owner: &Arc<WorldServices>, pos: &Coord3D) {
    let fx = with_fx_list_store(|store| store.find_fx_list(fx_name)).expect("positional fx");
    fx.do_fx_pos_with_visibility_in_world(
        Some(pos),
        None,
        0.0,
        None,
        0.0,
        &owner.shroud_visibility(),
        Some(owner),
    );
}

#[test]
fn fx_visibility_exact_world_uses_owner_local_player_with_foreign_active() {
    const FX: &str = "FX_OwnerLocalPlayerVisibility";
    let pos = Coord3D::new(100.0, 100.0, 0.0);
    // Owner viewer is player 1 (mask bit 1); the foreign active viewer is
    // player 0 and cannot see this cell. The legacy process-active read would
    // incorrectly suppress the owner-world FX.
    let owner = shrouded_positional_world(1, 0b10, pos);
    let foreign = shrouded_positional_world(0, 0b01, pos);
    let observations = install_positional_fx(FX);

    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        run_positional_fx_in_owner(FX, &owner, &pos);
    });

    assert_eq!(
        observations.try_iter().count(),
        1,
        "world-bound positional FX must use the owner world's local-player index"
    );
}

#[test]
fn fx_visibility_exact_world_empty_owner_roster_fails_closed() {
    const FX: &str = "FX_EmptyOwnerLocalPlayerVisibility";
    let pos = Coord3D::new(100.0, 100.0, 0.0);
    // The cell is clear for player 0 and the foreign active viewer is player 0,
    // but the authoritative owner roster has no valid local player. C++'s
    // invalid-viewer shroud result is fail-closed.
    let owner = shrouded_positional_world(-1, 0b01, pos);
    let foreign = shrouded_positional_world(0, 0b01, pos);
    let observations = install_positional_fx(FX);

    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        run_positional_fx_in_owner(FX, &owner, &pos);
    });

    assert_eq!(
        observations.try_iter().count(),
        0,
        "an empty/invalid owner roster must not inherit the foreign active viewer"
    );
}

#[test]
fn receiving_world_resolves_host_poses_instead_of_foreign_active_world() {
    crate::test_support::ensure_ambient_host();
    const PRIMARY_ID: u32 = 0x00F8_0B22;
    const SECONDARY_ID: u32 = 0x00F8_0B23;
    const FX: &str = "FX_ReceivingWorldHostPoseResolution";

    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(110.0, 120.0, 0.0);
    let owner_secondary_pos = Coord3D::new(130.0, 140.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-110.0, -120.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-130.0, -140.0, 0.0);
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(PRIMARY_ID, owner_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(SECONDARY_ID, owner_secondary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(PRIMARY_ID, foreign_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(SECONDARY_ID, foreign_secondary_pos),
    );

    let observations = install_resolution_fx(FX);
    // No live objects are admitted for these IDs. The fallback host-pose
    // resolution must still read the receiving world's publication map rather
    // than the active foreign world's map.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(do_named_fx_obj_in_world(
            FX,
            Some(PRIMARY_ID),
            Some(SECONDARY_ID),
            None,
            Some(&owner),
        ));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Host {
            primary_pos: owner_primary_pos,
            secondary_pos: Some(owner_secondary_pos),
        }],
        "both primary and secondary host-pose resolution must use the receiving world"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn world_registered_damage_fx_runtime_resolves_receiving_world_live_objects() {
    crate::test_support::ensure_ambient_host();
    const MARKER: &str = "GENERALS_FX_DAMAGE_RUNTIME_OWNER_CHILD";
    const TEST: &str = "fx_list::object_resolution_owner_tests::world_registered_damage_fx_runtime_resolves_receiving_world_live_objects";
    if std::env::var_os(MARKER).is_none() {
        super::borrowed_owner_tests::run_child(TEST, MARKER);
        return;
    }

    const PRIMARY_ID: u32 = 0x00F8_0B30;
    const SECONDARY_ID: u32 = 0x00F8_0B31;
    const FX: &str = "FX_WorldRegisteredDamageRuntimeResolution";
    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(50.0, 60.0, 0.0);
    let owner_secondary_pos = Coord3D::new(70.0, 80.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-50.0, -60.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-70.0, -80.0, 0.0);

    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(PRIMARY_ID, owner_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(SECONDARY_ID, owner_secondary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(PRIMARY_ID, foreign_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(SECONDARY_ID, foreign_secondary_pos),
    );

    register_fx_list_manager_bridge_for_world(&owner);
    let runtime = owner
        .common()
        .system
        .fx_list_obj_runtime
        .read()
        .unwrap()
        .clone()
        .expect("receiving world DamageFX runtime");
    let observations = install_resolution_fx(FX);
    // The foreign world is deliberately active when the owner's Common runtime
    // entry is invoked. The runtime object itself must carry the receiving
    // world instead of falling through to the process-active pose registry.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(game_engine::common::ini::FxListObjRuntime::do_fx_obj(
            runtime.as_ref(),
            FX,
            Some(PRIMARY_ID),
            Some(SECONDARY_ID),
        ));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Host {
            primary_pos: owner_primary_pos,
            secondary_pos: Some(owner_secondary_pos),
        }],
        "world-registered DamageFX runtime must resolve both poses in its receiving world"
    );
}
