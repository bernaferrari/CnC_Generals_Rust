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
    template_data.add_kind_of(gamelogic::common::KindOf::AlwaysVisible);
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
