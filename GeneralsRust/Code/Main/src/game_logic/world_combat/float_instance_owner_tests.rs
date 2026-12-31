//! Actual receiving World phase; recording view supplements real GameClient owner tests.
use super::*;
struct Receiving {
    identity: crate::assets::LiveDrawPlaybackIdentity,
    matrix: glam::Mat4,
    calls: Vec<&'static str>,
}
impl crate::game_logic::NativeViewEffects for Receiving {
    fn local_player_id(&self) -> u32 {
        0
    }
    fn sample_slave(
        &mut self,
        _: &crate::game_logic::NativeSlaveSource,
        _: &str,
    ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
        crate::presentation_frame::camera::build::SlaveCameraSample::MissingObject
    }
    fn drawable_instance_transform(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
    ) -> Result<Option<glam::Mat4>, String> {
        if source.identity != self.identity {
            return Err("foreign source".into());
        }
        self.calls.push("read");
        Ok(Some(self.matrix))
    }
    fn set_drawable_instance_transform(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        matrix: Option<glam::Mat4>,
    ) -> Result<bool, String> {
        if source.identity != self.identity {
            return Err("foreign source".into());
        }
        self.calls.push("set");
        self.matrix = matrix.unwrap_or(glam::Mat4::IDENTITY);
        Ok(true)
    }
    #[cfg(feature = "game_client")]
    fn host_epoch(&self) -> u64 {
        1
    }
    #[cfg(feature = "game_client")]
    fn retire_physical_object_drawable(
        &mut self,
        _: &crate::game_logic::NativeObjectRetirement<'_>,
    ) -> Result<(), String> {
        Err("recording view cannot retire".into())
    }
    #[cfg(feature = "game_client")]
    fn admit_factory_drawable(
        &mut self,
        _: crate::game_logic::NativeFactoryDrawableSource,
        _: game_client::core::game_client::NativeDrawableBirthContext,
        _: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<(), String> {
        Err("recording view cannot create".into())
    }

    #[cfg(feature = "game_client")]
    fn body_visual_changed(
        &mut self,
        _: &crate::game_logic::NativeBodyVisualChange,
        _: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
    ) -> Result<bool, String> {
        Ok(false)
    }
}
fn fixture() -> (GameLogic, ObjectId) {
    // C++ ThingFactory creates Objects only from parsed INI module data.
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "float-instance.ini".to_string(),
            "Object OwnedFloat
 KindOf = VEHICLE
 Behavior = FloatUpdate ModuleTag_Float
  Enabled = No
 End
 Draw = W3DModelDraw ModuleTag_Draw
  DefaultConditionState
   Model = FloatModel
  End
 End
End
"
            .to_string(),
        )])
        .expect("fixture Object content admitted before NewGame");
    let id = world
        .create_object("OwnedFloat", Team::USA, Vec3::new(3., 4., 5.))
        .unwrap();
    let state = world.host_object(id).unwrap().display.collapse.float_update.as_ref().expect("authored FloatUpdate");
    assert!(!state.enabled);
    world.timing.frame = 100;
    (world, id)
}
#[test]
fn source_float_update_uses_receiving_instance_and_no_same_id_peer() {
    let (mut world, id) = fixture();
    let (peer, other) = fixture();
    assert_eq!(id, other);
    let identity = world.live_draw_playback_identity(world.objects.get(&id).unwrap());
    let original = glam::Mat4::from_rotation_y(0.35);
    let mut recipient = Receiving {
        identity,
        matrix: original,
        calls: Vec::new(),
    };
    drop(peer);
    world
        .update_float_update_with_effects(&mut crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut recipient),
            ..Default::default()
})
        .unwrap();
    let data = world
        .objects
        .get(&id)
        .unwrap()
        .display.collapse.float_update
        .as_ref()
        .unwrap();
    assert_eq!(recipient.calls, vec!["read", "set"]);
    assert_eq!(
        recipient.matrix,
        crate::game_logic::host_float_update::rebuild_receiving_instance(
            original, data.yaw, data.pitch
        )
    );
}
#[test]
fn source_float_missing_receiving_birth_is_reported() {
    let (mut world, id) = fixture();
    let (peer, other) = fixture();
    let mut recipient = Receiving {
        identity: peer.live_draw_playback_identity(peer.objects.get(&other).unwrap()),
        matrix: glam::Mat4::IDENTITY,
        calls: Vec::new(),
    };
    assert!(
        world
            .update_float_update_with_effects(&mut crate::game_logic::ScriptPresentationEffects {
                view: Some(&mut recipient),
                ..Default::default()
})
            .is_err()
    );
    assert!(recipient.calls.is_empty());
    assert!(world.objects.get(&id).unwrap().display.collapse.float_update.is_some());
}

fn water_map(root: &std::path::Path, name: &str, water_y: i32) -> std::path::PathBuf {
    use game_engine::common::system::DataChunkOutput;

    let directory = root.join(name);
    std::fs::create_dir(&directory).unwrap();
    let mut map = DataChunkOutput::new();
    // Omitting HeightMapData forces FloatUpdate to use the receiving Core
    // TerrainLogic fallback rather than the host-side TerrainData cache.
    map.open_data_chunk("PolygonTriggers", 4);
    map.write_int(1);
    map.write_ascii_string("FloatOwnerWater");
    map.write_ascii_string("FloatOwnerLayer");
    map.write_int(1);
    map.write_byte(1);
    map.write_byte(0);
    map.write_int(0);
    map.write_int(4);
    for (x, z) in [(0, 0), (200, 0), (200, 200), (0, 200)] {
        map.write_int(x);
        map.write_int(z);
        map.write_int(water_y);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let path = directory.join("FloatOwner.map");
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();
    path
}

fn water_fixture(path: &std::path::Path) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    // The ferry is authored content like every C++ Object (ThingFactory).
    world
        .admit_object_ini_sources([(
            "float-ferry.ini".to_string(),
            "Object OwnedFloat\n KindOf = VEHICLE\n Behavior = FloatUpdate ModuleTag_Float\n Enabled = Yes\n End\nEnd\n\
             Object CivilianVehicleFerry\n KindOf = VEHICLE\nEnd\n".to_string(),
        )])
        .unwrap();
    world.start_new_game(crate::game_logic::GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(path.to_str().unwrap()));
    assert!(
        world.battle.terrain.is_none(),
        "fixture must use the Core fallback"
    );
    let id = world
        .create_object(
            "OwnedFloat",
            crate::game_logic::Team::USA,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    let state = world.host_object(id).unwrap().display.collapse.float_update.as_ref().expect("authored FloatUpdate");
    assert!(state.enabled);
    let ferry = world.create_object(
        "CivilianVehicleFerry",
        Team::USA,
        Vec3::new(120.0, 0.0, 120.0),
    ).unwrap();
    assert!(world.host_object(ferry).unwrap().display.collapse.float_update.is_none());
    (world, id)
}

fn observed_y(world: &GameLogic, id: ObjectId) -> f32 {
    world.objects.get(&id).unwrap().get_position().y
}

#[test]
fn float_update_uses_receiving_water_when_foreign_core_services_are_published() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "float_update_uses_receiving_water_when_foreign_core_services_are_published",
        || {
            let temp = tempfile::tempdir().unwrap();
            let high_map = water_map(temp.path(), "high", 80);
            let low_map = water_map(temp.path(), "low", 30);
            let (mut high, high_id) = water_fixture(&high_map);
            let (mut low, low_id) = water_fixture(&low_map);
            assert_eq!(high_id, low_id, "same-ID worlds are required");

            let foreign = gamelogic::system::engine_stores::new_for_world();
            {
                let terrain_owner = foreign.services().terrain();
                let mut terrain = terrain_owner.write().unwrap();
                let mut water = game_engine::polygon_trigger::PolygonTrigger::new(
                    99,
                    "ForeignFloatWater".into(),
                    vec![
                        glam::IVec3::new(0, 0, 120),
                        glam::IVec3::new(200, 0, 120),
                        glam::IVec3::new(200, 200, 120),
                        glam::IVec3::new(0, 200, 120),
                    ],
                );
                water.set_water_area(true);
                terrain.add_trigger_area(water);
            }

            // If FloatUpdate used `active_services()`, it would snap both
            // objects to this foreign 120-unit water surface. The receiving
            // Core TerrainLogic owners instead dictate 80 and 30 respectively.
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                high.update_float_update();
                assert!((observed_y(&high, high_id) - 80.0).abs() < 0.01);
                assert_eq!(observed_y(&low, low_id), 0.0);

                low.update_float_update();
                assert!((observed_y(&low, low_id) - 30.0).abs() < 0.01);
                high.update_float_update();
                assert!((observed_y(&high, high_id) - 80.0).abs() < 0.01);

                low.reset();
                high.update_float_update();
                assert!((observed_y(&high, high_id) - 80.0).abs() < 0.01);
            });
        },
    );
}

/// ShellMapMD has three different sources of ship motion. FloatUpdate.cpp:78–116
/// gates the water snap only. Locomotor.cpp:1862–1887, 2288–2317 handles the
/// transports, and the stationary hulls use their own model animation.
#[test]
#[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_ship_motion_uses_the_authored_modules() {
    use crate::game_logic::GameMode;
    use crate::match_host::RetailWorldDefinitions;
    use generals_sim::object::locomotor_definition::{LocomotorAppearance, LocomotorBehaviorZ};

    let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = definitions.boot_skirmish_world().expect("retail world");
    world.with_own_services_mut(|world| {
        world.start_new_game(GameMode::Shell).expect("start shell");
        assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
        world.update();
    });

    let mut fishing = None;
    let mut transports = 0;
    let mut hulls = Vec::new();
    for (id, object) in world.host_objects().registered() {
        match object.get_template().name.as_str() {
            "BoatAsianFishing" => {
                assert!(fishing.replace((*id, object.get_position())).is_none());
                assert!(!object.display.collapse.float_update.as_ref().expect("fishing boat sway").enabled);
            }
            "AmphibiousTransport" => {
                transports += 1;
                assert!(object.display.collapse.float_update.is_none());
                assert_eq!(object.motion.locomotor.loco_appearance, LocomotorAppearance::Hover);
                assert_eq!(object.motion.locomotor.loco_behavior_z, LocomotorBehaviorZ::SurfaceRelativeHeight);
                assert_eq!(object.motion.locomotor.loco_preferred_height, 4.0);
            }
            "AmericaVehicleBattleShip" => {
                hulls.push(object.get_transform_matrix());
                assert!(object.display.collapse.float_update.is_none());
            }
            _ => {}
        }
    }
    assert_eq!((transports, hulls.len()), (2, 2));
    // Project both authored 200 x 20 half-extents onto each hull's
    // transverse axis. Reversing the yaw sign makes the ships intersect.
    let separation = (hulls[1].w_axis - hulls[0].w_axis).truncate();
    assert!(hulls.iter().any(|hull| {
        let axis = hull.z_axis.truncate().normalize();
        let reach: f32 = hulls.iter().map(|other| {
            200.0 * axis.dot(other.x_axis.truncate()).abs()
                + 20.0 * axis.dot(other.z_axis.truncate()).abs()
        }).sum();
        separation.dot(axis).abs() > reach
    }), "ShellMapMD ship footprints overlap");
    let (id, original) = fishing.expect("ShellMapMD fishing boat");
    for frame in [1, 31, 90, 160] {
        world.timing.frame = frame;
        world.update_float_update();
        let boat = world.host_object(id).unwrap();
        let sway = boat.display.collapse.float_update.as_ref().unwrap();
        assert_eq!(boat.get_position(), original, "disabled water snap");
        assert!((sway.yaw - (frame as f32 * 0.0291).sin() * 0.05).abs() < 1e-6);
        assert!((sway.pitch - (frame as f32 * 0.0515).sin() * 0.05).abs() < 1e-6);
    }
}
