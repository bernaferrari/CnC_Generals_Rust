use super::*;
use crate::game_logic::Team;

#[test]
fn particle_sys_bones_keep_distinct_saved_systems_for_shared_particle_templates() {
    struct MistBones;

    impl ParticleBindingAccess for MistBones {
        #[cfg(feature = "game_client")]
        fn particle_systems_mut(
            &mut self,
        ) -> Option<&mut game_client::effects::ParticleSystemManager> {
            None
        }
    }

    impl ReceivingParticlePoseAccess for MistBones {
        fn current_bone_transforms(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            bone: &str,
            _: i32,
            _: usize,
        ) -> Result<Option<Vec<glam::Mat4>>, String> {
            let x = match bone {
                "Mist01" => -2.0,
                "Mist02" => 2.0,
                _ => panic!("unexpected bone {bone}"),
            };
            Ok(Some(vec![glam::Mat4::from_translation(Vec3::X * x)]))
        }
    }

    use crate::game_logic::GameLogic;
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    let admit = || {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([(
            "mist-bones.ini".into(),
            "Object MistTransport\n Draw = W3DModelDraw ModuleTag_Draw\n  DefaultConditionState\n   Model = MistModel\n  End\n End\nEnd\n".into(),
        )]).unwrap();
        world
    };
    let origin = Vec3::new(20.0, 0.0, 10.0);
    let mut world = admit();
    let owner = world.create_object("MistTransport", Team::USA, origin).unwrap();
    let sync = |world: &mut GameLogic, frame, bones: &[(String, String)]| {
        let source = world.current_native_slave_source(owner, 0).unwrap();
        world.combat_particles_mut().sync_particle_sys_bones(
            frame, owner, origin, bones,
            BodyAutoParticlePose::new("MistModel", 1.0, 0.0),
            Some(&source),
            &mut MistBones,
        );
    };
    let assert_positions = |world: &GameLogic| {
        let registry = world.combat_particles();
        assert_eq!(registry.get(1).unwrap().position, origin - 2.0 * Vec3::X);
        assert_eq!(registry.get(2).unwrap().position, origin + 2.0 * Vec3::X);
        assert_eq!(registry.systems_of_kind(CombatParticleKind::ParticleSysBone).len(), 2);
    };
    // Retail AmphibiousTransport authors both Mist01 and Mist02 with
    // AmphibMist. W3DModelDraw creates one system per row in source order.
    let mut bones = [
        ("Mist01".into(), "AmphibMist".into()),
        ("Mist02".into(), "AmphibMist".into()),
    ];
    sync(&mut world, 1, &bones);
    assert_positions(&world);

    let builder = SnapshotBuilder::new();
    let bytes = builder.create_world_snapshot(&world).unwrap().to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut receiving = admit();
    builder.restore_from_snapshot(&snapshot, &mut receiving).unwrap();

    // The two systems share one template. The saved bone names identify
    // each system when the receiving Draw reports the rows in reverse order.
    bones.reverse();
    sync(&mut receiving, 2, &bones);
    assert_positions(&receiving);
    sync(&mut receiving, 3, &[]);
    assert!(!receiving.combat_particles().get(1).unwrap().active);
    assert!(!receiving.combat_particles().get(2).unwrap().active);
    assert_eq!(world.combat_particles().active_count(), 2);
}

#[test]
fn particle_sys_bones_and_body_fire_attach() {
    use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
    let mut reg = CombatParticleHost::new();
    let mut rules = BodyAutoParticleRules::default();
    rules.fire_small_prefix = "FIRESMALL".into();
    rules.fire_small_system = "FireSmall".into();
    rules.fire_small_max = 1;
    rules.fire_medium_prefix = "FIREMEDIUM".into();
    rules.fire_medium_system = "FireMedium".into();
    rules.fire_medium_max = 1;
    rules.fire_large_prefix = "FIRELARGE".into();
    rules.fire_large_system = "FireLarge".into();
    rules.fire_large_max = 1;
    rules.smoke_small_prefix = "SMOKESMALL".into();
    rules.smoke_small_system = "SmokeSmall".into();
    rules.smoke_small_max = 1;
    rules.smoke_medium_prefix = "SMOKEMEDIUM".into();
    rules.smoke_medium_system = "SmokeMedium".into();
    rules.smoke_medium_max = 1;
    rules.smoke_large_prefix = "SMOKELARGE".into();
    rules.smoke_large_system = "SmokeLarge".into();
    rules.smoke_large_max = 1;
    rules.aflame_prefix = "AFLAME".into();
    rules.aflame_system = "Aflame".into();
    rules.aflame_max = 1;
    reg.admit_body_auto_particle_baseline(rules);
    let owner = ObjectId(11);
    let pos = Vec3::new(2.0, 0.0, 3.0);
    reg.sync_particle_sys_bones(
        4,
        owner,
        pos,
        &[("None".to_string(), "DieselSmoke".to_string())],
        BodyAutoParticlePose::new("", 1.0, 0.0),
        None,
        &mut (),
    );
    let bones = reg.systems_of_kind(CombatParticleKind::ParticleSysBone);
    assert_eq!(bones.len(), 1);
    assert_eq!(bones[0].template_name, "DieselSmoke");
    assert_eq!(bones[0].source_object, Some(owner));

    let fire_bone = pos + Vec3::new(5.0, 2.0, 1.0);
    let smoke_bone = pos + Vec3::new(-4.0, 3.0, 2.0);
    let large_bone = pos + Vec3::new(7.0, 4.0, -1.0);
    let aflame_bone = pos + Vec3::new(0.0, 5.0, 0.0);
    reg.replace_body_auto_particles_with_bones(
        owner,
        pos,
        5,
        false,
        &[
            ("FIRESMALL".to_string(), vec![fire_bone]),
            ("SMOKESMALL".to_string(), vec![smoke_bone]),
            ("FIRELARGE".to_string(), vec![large_bone]),
        ],
        &mut (),
        &mut Default::default(),
    );
    assert!(reg.has_body_particles(owner));
    let fires: Vec<_> = reg
        .systems_of_kind(CombatParticleKind::BodyFire)
        .into_iter()
        .cloned()
        .collect();
    let smokes: Vec<_> = reg
        .systems_of_kind(CombatParticleKind::BodySmoke)
        .into_iter()
        .cloned()
        .collect();
    assert!(!fires.is_empty());
    assert!(!smokes.is_empty());
    assert!(
        fires
            .iter()
            .any(|e| (e.position - fire_bone).length() < 0.01),
        "small fire must sit on FIRESMALL bone, not origin"
    );
    assert!(
        fires
            .iter()
            .any(|e| (e.position - large_bone).length() < 0.01),
        "large fire tier must spawn when FIRELARGE bones exist"
    );
    assert!(
        smokes
            .iter()
            .any(|e| (e.position - smoke_bone).length() < 0.01),
        "smoke must sit on SMOKESMALL bone, not origin"
    );
    assert!(fires.iter().all(|e| (e.position - pos).length() > 0.5));

    reg.replace_body_auto_particles_with_bones(
        owner,
        pos,
        6,
        true,
        &[
            (
                "FIRESMALL".to_string(),
                vec![fire_bone, fire_bone + Vec3::X],
            ),
            ("SMOKESMALL".to_string(), vec![smoke_bone]),
            ("AFLAME".to_string(), vec![aflame_bone]),
        ],
        &mut (),
        &mut Default::default(),
    );
    let aflame_fires: Vec<_> = reg
        .systems_of_kind(CombatParticleKind::BodyFire)
        .into_iter()
        .cloned()
        .collect();
    assert!(
        aflame_fires
            .iter()
            .any(|e| (e.position - aflame_bone).length() < 0.01),
        "aflame prefix systems must attach at AFLAME bones"
    );
    assert!(
        aflame_fires.len() >= 3,
        "aflame should keep FIRESMALL bones plus AFLAME-prefix systems"
    );
    let aflame_smokes: Vec<_> = reg
        .systems_of_kind(CombatParticleKind::BodySmoke)
        .into_iter()
        .cloned()
        .collect();
    assert!(
        aflame_smokes
            .iter()
            .any(|e| e.template_name == "FireSmall" || e.template_name.contains("FireSmall")),
        "aflame swaps smoke templates to small fire"
    );

    let moved = pos + Vec3::new(10.0, 0.0, 0.0);
    reg.follow_attached_body_particles(owner, moved, 0.0);
    let followed = reg
        .systems_of_kind(CombatParticleKind::BodyFire)
        .into_iter()
        .find(|e| (e.attach_offset - (aflame_bone - pos)).length() < 0.01)
        .expect("aflame entry");
    assert!((followed.position - (moved + (aflame_bone - pos))).length() < 0.01);

    reg.replace_body_auto_particles(
        owner,
        pos,
        7,
        false,
        BodyAutoParticlePose::new("", 1.0, 0.0),
        &mut (),
        &mut Default::default(),
    );
    assert!(!reg.has_body_particles(owner));

    let attached = reg
        .attach_named_to_object(owner, pos, 7, "WreckSmoke", &mut ())
        .expect("ocl particle");
    assert_eq!(
        reg.get(attached).expect("entry").template_name,
        "WreckSmoke"
    );
}

#[test]
fn repair_and_frenzy_markers_have_cloud_bones() {
    let repair = particle_sys_bones_for_template("RepairVehiclesInArea_InvisibleMarker_Level1", 0);
    assert!(repair.iter().any(|(_, system)| system == "RepairCloud"));
    let frenzy = particle_sys_bones_for_template("Frenzy_InvisibleMarker", 0);
    assert!(frenzy.iter().any(|(_, system)| system == "FrenzyCloud"));
}

#[test]
fn disable_fx_is_not_culled_as_particle_sys_bone() {
    let mut reg = CombatParticleHost::new();
    let victim = ObjectId(9);
    let origin = Vec3::new(5.0, 0.0, 5.0);
    let local = Vec3::new(2.0, 0.0, 1.0);
    let id = reg
        .attach_named_to_object_local(
            victim,
            origin,
            0.0,
            local,
            3,
            "DisabledEffectBinaryShower0",
            CombatParticleKind::DisableFx,
            Some(120),
            &mut (),
        )
        .expect("disable fx");
    assert!(reg.get(id).expect("entry").active);
    reg.sync_particle_sys_bones(
        4,
        victim,
        origin,
        &[],
        BodyAutoParticlePose::new("", 1.0, 0.0),
        None,
        &mut (),
    );
    assert!(
        reg.get(id).expect("kept").active,
        "DisableFX must not be culled as a stale ParticleSysBone"
    );
    assert_eq!(
        reg.systems_of_kind(CombatParticleKind::ParticleSysBone)
            .len(),
        0
    );
}
