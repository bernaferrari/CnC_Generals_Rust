//! CPP GameLogic.cpp3698-3736: a callback finishes before the next update.
//! No claim about original heap order: roles follow the existing arena encounter.
use super::*;
use crate::game_logic::game_logic::PlayerSideRole;
use crate::game_logic::weapon_bootstrap::{
    HostMissileFlight, HostProjectileFlight, HostProjectileLifecycle,
};

fn configured_world() -> GameLogic {
    let mut world = GameLogic::new();
    world.timing.frame = 100;
    let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    world.add_player(Player::new(1, Team::USA, "Owner", true));
    let mut source = ThingTemplate::new("CallbackSource");
    source.set_health(100.0).add_kind_of(KindOf::Infantry);
    let mut blocker = ThingTemplate::new("CallbackBlocker");
    blocker
        .set_health(100.0)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Structure);
    blocker.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        height: 10.0,
        major_radius: 8.0,
        minor_radius: 8.0,
        authored: true,
        ..Default::default()
    };
    world.definitions.templates.insert(source.name.clone(), source);
    world.definitions.templates.insert(blocker.name.clone(), blocker);
    world
}

fn world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = configured_world();
    let source = world
        .create_object_for_player("CallbackSource", 1, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    let blocker = world
        .create_object_for_player("CallbackBlocker", 1, Vec3::ZERO)
        .unwrap();
    (world, source, blocker)
}

fn shell(id: ObjectId, source: ObjectId) -> Projectile {
    let mut shell = Projectile::new(
        id,
        Vec3::ZERO,
        Vec3::new(1000.0, 0.0, 0.0),
        20.0,
        DamageType::Unresistable,
        source,
        None,
    );
    // Keep this controller-order witness independent of armor selection.
    // CPP UNRESISTABLE applies the specified amount without damage scalar.
    shell.speed = 30.0;
    shell.velocity = Vec3::new(30.0, 0.0, 0.0);
    shell.source_team = Team::USA;
    shell.source_owner_player_id = Some(1);
    shell.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_STRUCTURES;
    shell
}

const DETONATION_CHILD: &str = "DetonationBasisChild";

#[test]
fn admitted_impact_ocl_uses_launch_controller_and_shell_after_launcher_changes() {
    const LIST: &str = "StandaloneImpact";
    let fixture = |child: &str| {
        let mut world = configured_world();
        // Same faction on purpose. Faction defaults cannot identify the owner.
        world.add_player(Player::new(2, Team::USA, "CapturingPlayer", false));
        world
            .admit_object_ini_sources([(
                "impact-ocl-shell.ini".into(),
                format!(
                    r"
Object CallbackSource
 KindOf = INFANTRY
End
Object ImpactOclShell
 KindOf = PROJECTILE
 Behavior = DumbProjectileBehavior Flight
  MaxLifespan = 1
  OrientToFlightPath = No
 End
End
Object {child}
 KindOf = INFANTRY
End
"
                ),
            )])
            .unwrap();
        super::tests::admit_flat_projectile_terrain(&mut world);
        world
            .admit_object_creation_list_sources([format!(
                "ObjectCreationList {LIST}
 CreateObject
  ObjectNames = {child}
  RequiresLivePlayer = Yes
  Disposition = LIKE_EXISTING
  Offset = X:2 Y:0 Z:0
 End
End"
            )])
            .unwrap();
        let muzzle = Vec3::new(10.0, 5.0, 20.0);
        let launcher = world
            .create_object_for_player("CallbackSource", 1, muzzle)
            .unwrap();

        let mut shot = super::tests::lifecycle_test_pending_projectile(
            "ImpactOclShell",
            None,
            muzzle + 40.0 * Vec3::Z,
        );
        shot.shooter_id = launcher;
        shot.shooter_pos = muzzle;
        shot.source_context = None;
        shot.speed = 30.0;
        shot.splash_radius = 0.0;
        shot.detonation_fx_name.clear();
        shot.detonation_ocl_name = LIST.into();
        queue_projectile(&mut world.weapons.combat_system, shot);
        world
            .materialize_owned_queued_projectiles_with_effects(&mut Default::default())
            .unwrap();
        let projectile = world
            .weapons.combat_system
            .get_projectiles()
            .values()
            .next()
            .unwrap();
        assert_eq!(projectile.source_owner_player_id, Some(1));
        assert!(projectile.projectile_actor_birth.is_some());
        let actor = world.host_object(projectile.id).unwrap();
        assert_eq!(actor.work.producer_id, Some(launcher));
        assert_eq!(actor.owner_player_id, Some(1));
        let id = projectile.id;
        (world, launcher, id)
    };
    let (mut captured, launcher, shell) = fixture("CapturedLauncherChild");
    let (mut removed, peer_launcher, peer_shell) = fixture("RemovedLauncherChild");
    assert_eq!((launcher, shell), (peer_launcher, peer_shell));
    assert!(captured.transfer_object_to_player(launcher, 2).unwrap());
    removed.destroy_object(peer_launcher).unwrap();
    removed.process_destroy_list();
    assert!(removed.host_object(peer_launcher).is_none());
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&removed).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _, _) = fixture("RemovedLauncherChild");
    builder
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert!(restored.host_object(peer_launcher).is_none());

    let check = |world: &mut GameLogic, child_name: &str| {
        let expected = world
            .host_object(shell)
            .unwrap()
            .get_transform_matrix()
            .transform_point3(Vec3::X * 2.0);
        world.timing.frame += 1;
        assert_eq!(
            world.update_owned_projectile_impacts(1.0 / 30.0).unwrap(),
            vec![shell]
        );
        let child = world
            .host_objects()
            .registered_values()
            .find(|object| object.identity.template_name == child_name)
            .expect("the shell's impact creates an object even after the launcher changed");
        assert_eq!(child.owner_player_id, Some(1));
        assert_eq!(child.work.producer_id, Some(shell));
        assert!(child.get_position().abs_diff_eq(expected, 1.0e-5));
    };
    check(&mut captured, "CapturedLauncherChild");
    assert!(
        !removed
            .host_objects()
            .registered_values()
            .any(|object| object.identity.template_name == "CapturedLauncherChild")
    );
    check(&mut removed, "RemovedLauncherChild");
    check(&mut restored, "RemovedLauncherChild");
}

#[cfg(feature = "game_client")]
#[test]
fn admitted_projectile_die_follows_warhead_body_and_retains_its_producer() {
    use crate::game_logic::{NativeAudioEffects, ScriptPresentationEffects};
    use game_engine::common::audio::{AudioEventRts, AudioSubmissionLocality};

    #[derive(Default)]
    struct Audio(Vec<String>);
    impl NativeAudioEffects for Audio {
        fn add_audio_event(&mut self, event: &AudioEventRts, _: &AudioSubmissionLocality) {
            self.0.push(event.get_event_name().to_owned());
        }
    }

    let mut world = configured_world();
    world.add_player(Player::new(2, Team::China, "Victim", false));
    for cue in ["WarheadImpact", "VictimDied", "ShellDied"] {
        world
            .admit_fx_source(&format!(
                "FXList FX_{cue}\n Sound\n Name = {cue}\n End\nEnd\n"
            ))
            .unwrap();
    }
    world
        .admit_object_ini_sources([(
            "standalone-die.ini".into(),
            r"
Object Launcher
 KindOf = VEHICLE
End
Object ImpactVictim
 KindOf = VEHICLE
 Body = ActiveBody VictimBody
  MaxHealth = 10
  InitialHealth = 10
 End
 Behavior = FXListDie VictimDie
  DeathFX = FX_VictimDied
 End
End
Object ImpactDieShell
 KindOf = PROJECTILE
 Behavior = DumbProjectileBehavior Flight
  MaxLifespan = 1
  DetonateCallsKill = Yes
 End
 Behavior = FXListDie ShellDie
  DeathFX = FX_ShellDied
 End
 Behavior = CreateObjectDie ShellCreates
  CreationList = StandaloneDieObjects
 End
End
Object ShellChild
 KindOf = INFANTRY
End
"
            .into(),
        )])
        .unwrap();
    super::tests::admit_flat_projectile_terrain(&mut world);
    world
        .admit_object_creation_list_sources([r"
ObjectCreationList StandaloneDieObjects
 CreateObject
  ObjectNames = ShellChild
  RequiresLivePlayer = Yes
 End
End
"
        .into()])
        .unwrap();
    let muzzle = Vec3::new(1.0, 0.0, 1.0);
    let impact = muzzle + Vec3::X;
    let launcher = world
        .create_object_for_player("Launcher", 1, muzzle)
        .unwrap();
    let victim = world
        .create_object_for_player("ImpactVictim", 2, impact)
        .unwrap();
    let mut shot =
        super::tests::lifecycle_test_pending_projectile("ImpactDieShell", Some(victim), impact);
    shot.shooter_id = launcher;
    shot.shooter_pos = muzzle;
    shot.source_context = None;
    shot.speed = 30.0;
    // Dumb flight detonates at a position. The warhead needs area damage
    // to hit the separate victim when the lifespan expires.
    shot.splash_radius = 8.0;
    shot.damage_type = DamageType::Unresistable;
    shot.detonation_fx_name = "FX_WarheadImpact".into();
    shot.die_on_detonate = true;
    queue_projectile(&mut world.weapons.combat_system, shot);
    world
        .materialize_owned_queued_projectiles_with_effects(&mut Default::default())
        .unwrap();
    let id = *world.weapons.combat_system.get_projectiles().keys().next().unwrap();

    reveal_ranked_impact(&world);
    let mut audio = Audio::default();
    world.timing.frame += 1;
    assert_eq!(
        world
            .update_owned_projectile_impacts_with_effects(
                1.0 / 30.0,
                &mut ScriptPresentationEffects {
                    audio: Some(&mut audio),
                    ..Default::default()
                },
            )
            .unwrap(),
        vec![id]
    );
    assert!(
        world.host_object(victim).is_none_or(|victim| !victim.active_body_ledger.health.is_alive()),
        "the warhead must kill the admitted Body"
    );
    let cues: Vec<_> = audio
        .0
        .iter()
        .map(String::as_str)
        .filter(|name| ["WarheadImpact", "VictimDied", "ShellDied"].contains(name))
        .collect();
    assert_eq!(cues, ["WarheadImpact", "VictimDied", "ShellDied"]);
    let child = world
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "ShellChild")
        .unwrap();
    assert_eq!(child.owner_player_id, Some(1));
    assert_eq!(child.work.producer_id, Some(id));
}

fn world_with_owned_detonation_ocl() -> (GameLogic, ObjectId, glam::Mat4) {
    const LIST: &str = "OwnedProjectileDetonation";
    let mut world = configured_world();
    world.add_player(Player::new(2, Team::China, "ProjectileController", false));
    world.definitions.templates.insert(DETONATION_CHILD.into(), ThingTemplate::new(DETONATION_CHILD));
    world.admit_object_creation_list_sources([format!(
        "ObjectCreationList {LIST}\nCreateObject\nObjectNames = {DETONATION_CHILD}\nCount = 1\nDisposition = LIKE_EXISTING\nOffset = X:1 Y:2 Z:3\nEnd\nEnd"
    )]).unwrap();
    let shooter = world.create_object_for_player(
        "CallbackSource", 1, Vec3::new(50.0, 0.0, 0.0),
    ).unwrap();
    let position = Vec3::new(20.0, 4.0, 30.0);
    let id = world.create_object_for_player("CallbackSource", 2, position).unwrap();
    let pose = glam::Mat4::from_cols(
        Vec3::Y.extend(0.0),
        Vec3::Z.extend(0.0),
        Vec3::X.extend(0.0),
        position.extend(1.0),
    );
    assert!(world.set_registered_object_transform(id, pose));

    let mut projectile = shell(id, shooter);
    projectile.position = position;
    projectile.velocity = Vec3::ZERO;
    projectile.speed = 0.0;
    projectile.projectile_actor_birth = Some((
        world.objects[&id].display.visual_object_generation,
        world.view.visual_world_epoch,
    ));
    projectile.projectile_lifecycle = Some(HostProjectileLifecycle::DumbProjectile {
        max_lifespan_frames: 1,
        detonate_calls_kill: false,
    });
    projectile.detonation_ocl_name = LIST.into();
    world.weapons.combat_system.projectiles.insert_fixture(id, projectile);
    (world, id, pose)
}

#[test]
fn owned_impact_ocl_inherits_the_projectile_owner_and_basis_before_retirement() {
    let (mut world, id, pose) = world_with_owned_detonation_ocl();
    assert_eq!(world.update_owned_projectile_impacts(1.0 / 30.0).unwrap(), vec![id]);
    assert!(!world.weapons.combat_system.get_projectiles().contains_key(&id));

    let mut expected = pose;
    expected.w_axis = pose.transform_point3(Vec3::new(1.0, 3.0, 2.0)).extend(1.0);
    {
        let mut children = world.host_objects().registered_values()
            .filter(|o| o.identity.template_name == DETONATION_CHILD);
        let child = children.next().expect("the terminal weapon creates an object");
        assert!(children.next().is_none());
        assert_eq!(child.work.producer_id, Some(id));
        assert_eq!(child.owner_player_id, Some(2));
        assert_eq!(child.get_transform_matrix(), expected);
    }
    world.process_destroy_list();
    assert!(world.host_object(id).is_none());
}

#[test]
fn owned_impact_ocl_cannot_use_a_replacement_with_the_same_id() {
    let (mut world, id, pose) = world_with_owned_detonation_ocl();
    let impact = world.weapons.combat_system.prepare_projectile_step(
        id,
        ProjectileCallback::Update(1.0 / 30.0),
        ImpactWorld::fixture(&mut world.objects, world.timing.frame, &mut world.events.ownership_events),
        None,
        &mut (),
    );
    assert_eq!(impact.retired, vec![id]);
    let original = world.objects[&id].clone();
    let generation = original.display.visual_object_generation;
    world.destroy_object(id).unwrap();
    world.process_destroy_list();
    world.add_object(original);
    assert_ne!(world.objects[&id].display.visual_object_generation, generation);

    world.flush_projectile_impact_fx().unwrap();
    assert_eq!(world.objects[&id].get_transform_matrix(), pose);
    assert!(!world.host_objects().registered_values()
        .any(|o| o.identity.template_name == DETONATION_CHILD));
}

fn ranked_detonation_world(marker: &str) -> (GameLogic, ObjectId, ObjectId) {
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };
    let mut world = configured_world();
    world.admit_object_ini_sources([("ranked-detonation.ini".into(), format!(
        "Object CallbackSource\n KindOf = INFANTRY\n Body = ActiveBody CallbackBody\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
         Object {marker}\n Draw = W3DModelDraw CallbackDraw\n DefaultConditionState\n Model = DetonationMarkerModel\n End\n End\nEnd\n"
    ))]).unwrap();
    world.admit_object_creation_list_sources([format!(
        "ObjectCreationList OCL_{marker}\nCreateObject\nObjectNames = {marker}\nCount = 1\nEnd\nEnd"
    )]).unwrap();
    let mut rows = std::collections::HashMap::new();
    assert_eq!(parse_weapon_definitions_ini_into(
        &mut rows,
        &format!("Weapon RankedImpact\n VeterancyProjectileDetonationOCL = VETERAN OCL_{marker}\n VeterancyProjectileDetonationFX = VETERAN FX_RankedImpact\n VeterancyProjectileDetonationOCL = ELITE None\n VeterancyProjectileDetonationFX = ELITE None\nEnd\n"),
        WeaponDefinitionLoadType::Normal,
    ), 1);
    world.admit_weapon_content_snapshot(rows.into_iter().collect(), &[]).unwrap();
    #[cfg(feature = "game_client")]
    world.admit_fx_source("FXList FX_RankedImpact\n ViewShake\n Type = NORMAL\n End\nEnd").unwrap();

    let position = Vec3::new(20.0, 4.0, 30.0);
    world.view.session_view.target = position;
    let launcher = world.create_object_for_player(
        "CallbackSource", 1, Vec3::new(50.0, 0.0, 0.0),
    ).unwrap();
    let id = world.create_object_for_player("CallbackSource", 1, position).unwrap();
    world.objects.get_mut(&id).unwrap().veterancy.experience.level = VeterancyLevel::Veteran;
    let mut projectile = shell(id, launcher);
    projectile.historic_weapon_key = "RankedImpact".into();
    projectile.projectile_object_name = "CallbackSource".into();
    projectile.position = position;
    projectile.flight = Some(HostProjectileFlight::Dumb(Default::default()));
    projectile.projectile_actor_birth = Some((
        world.objects[&id].display.visual_object_generation, world.view.visual_world_epoch,
    ));
    projectile.projectile_lifecycle = Some(HostProjectileLifecycle::DumbProjectile {
        max_lifespan_frames: 1,
        detonate_calls_kill: false,
    });
    // Both launch-time names are empty. C++ only reads the weapon slot after
    // the projectile reaches the detonation callback.
    world.weapons.combat_system.projectiles.insert_fixture(id, projectile);
    (world, launcher, id)
}

#[cfg(feature = "game_client")]
fn reveal_ranked_impact(world: &GameLogic) {
    let player = world.local_player_id().expect("the fixture has a local player");
    let mut shroud = world.services.world_services.shroud().lock().unwrap();
    shroud.init_shroud_grid(256.0, 256.0);
    shroud.reveal_map_for_player_permanently(player).unwrap();
}

#[test]
fn detonation_effects_use_projectile_veterancy_and_receiving_weapon_after_restore() {
    let (mut world, launcher, id) = ranked_detonation_world("FirstRankedChild");
    let (mut peer, peer_launcher, peer_id) = ranked_detonation_world("SecondRankedChild");
    assert_eq!((launcher, id), (peer_launcher, peer_id));
    assert_eq!(world.objects[&launcher].veterancy.experience.level, VeterancyLevel::Rookie);
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _, _) = ranked_detonation_world("FirstRankedChild");
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();

    for (world, marker) in [
        (&mut peer, "SecondRankedChild"),
        (&mut world, "FirstRankedChild"),
        (&mut restored, "FirstRankedChild"),
    ] {
        #[cfg(feature = "game_client")]
        reveal_ranked_impact(world);
        assert_eq!(world.objects[&id].veterancy.experience.level, VeterancyLevel::Veteran);
        assert_eq!(world.update_owned_projectile_impacts(1.0 / 30.0).unwrap(), vec![id]);
        let child = world.host_objects().registered_values()
            .find(|object| object.identity.template_name == marker)
            .expect("the receiving definition supplies the projectile's Veteran list");
        assert_eq!(child.work.producer_id, Some(id));
        #[cfg(feature = "game_client")]
        assert!(world.view.session_view.impulse.intensity > 0.0, "the Veteran FX must also run");
    }
}

#[test]
fn detonation_empty_projectile_rank_does_not_use_frozen_launch_effects() {
    let (mut world, _, id) = ranked_detonation_world("ForbiddenRankedChild");
    #[cfg(feature = "game_client")]
    reveal_ranked_impact(&world);
    world.objects.get_mut(&id).unwrap().veterancy.experience.level = VeterancyLevel::Elite;
    let shot = world.weapons.combat_system.projectiles.get_mut(&id).unwrap();
    shot.source_veterancy = VeterancyLevel::Veteran;
    shot.detonation_ocl_name = "OCL_ForbiddenRankedChild".into();
    shot.detonation_fx_name = "FX_RankedImpact".into();
    assert_eq!(world.update_owned_projectile_impacts(1.0 / 30.0).unwrap(), vec![id]);
    assert!(!world.host_objects().registered_values()
        .any(|object| object.identity.template_name == "ForbiddenRankedChild"));
    #[cfg(feature = "game_client")]
    assert_eq!(world.view.session_view.impulse.intensity, 0.0);
}

#[test]
#[cfg(feature = "game_client")]
fn detonation_fx_uses_projectile_pose_and_only_gates_the_visual_effect() {
    use game_client::effects::particle_manager::{
        EmissionVolume, EmissionVolumeType, ParticleSystemManager, ParticleSystemTemplate,
    };

    struct DetonationView {
        particles: ParticleSystemManager,
        bone: Option<glam::Mat4>,
        draw_calls_with_fx: Vec<bool>,
        completed_draw_calls: usize,
    }
    impl crate::game_logic::NativeViewEffects for DetonationView {
        fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
            Some(&mut self.particles)
        }
        fn begin_detonation_draw(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: Option<glam::Mat4>,
            has_fx: bool,
            _: f32,
            _: f32,
            _: f32,
        ) -> Option<crate::game_logic::NativeDetonationFx> {
            self.draw_calls_with_fx.push(has_fx);
            self.bone.filter(|_| has_fx).map(|pose| crate::game_logic::NativeDetonationFx {
                pose,
                module_index: 0,
                condition_bits: None,
            })
        }
        fn finish_detonation_draw(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: crate::game_logic::NativeDetonationFx,
        ) {
            assert_eq!(self.particles.all_particle_systems().count(), 1);
            self.completed_draw_calls += 1;
        }
        fn local_player_id(&self) -> u32 {
            1
        }
        fn host_epoch(&self) -> u64 {
            1
        }
        fn body_visual_changed(
            &mut self,
            _: &crate::game_logic::NativeBodyVisualChange,
            _: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        ) -> Result<bool, String> {
            Ok(false)
        }
        fn sample_slave(
            &mut self,
            _: &crate::game_logic::NativeSlaveSource,
            _: &str,
        ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
            unreachable!("the FX callback does not sample a camera")
        }
        fn retire_physical_object_drawable(
            &mut self,
            _: &crate::game_logic::NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            unreachable!("the FX callback does not retire drawables")
        }
        fn admit_factory_drawable(
            &mut self,
            _: crate::game_logic::NativeFactoryDrawableSource,
            _: game_client::core::game_client::NativeDrawableBirthContext,
            _: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    let pose = glam::Mat4::from_cols(
        Vec3::Y.extend(0.0),
        Vec3::Z.extend(0.0),
        Vec3::X.extend(0.0),
        Vec3::new(10.0, 4.0, 12.0).extend(1.0),
    );
    let impact_position = Vec3::new(40.0, 4.0, 32.0);
    let installed_fx_bone = glam::Mat4::from_translation(Vec3::new(80.0, 9.0, 60.0));
    for (range, has_drawable, delay, empty_fx, bone, expected_position) in [
        (100, true, 0, false, None, Some(Vec3::new(12.0, 15.0, 5.0))),
        (5, true, 0, false, None, Some(Vec3::new(42.0, 35.0, 5.0))),
        (5, true, 0, false, Some(installed_fx_bone), Some(Vec3::new(81.0, 62.0, 12.0))),
        (100, false, 0, false, Some(installed_fx_bone), None),
        (100, true, 1000, false, Some(installed_fx_bone), None),
        (100, true, 0, true, Some(installed_fx_bone), None),
    ] {
        let (mut world, _, id) = ranked_detonation_world("DetonationFxChild");
        world.apply_receiving_weapon_overrides(&[format!(
            "Weapon RankedImpact\n AttackRange = {range}\n SuspendFXDelay = {delay}\n PrimaryDamageRadius = 20\nEnd\n"
        )]).unwrap();
        let mut catalog = game_engine::common::ini::ini_fx_list::FXListStore::new();
        assert_eq!(catalog.apply_source(
            "FXList FX_RankedImpact\n ParticleSystem\n Name = DetonationFxParticle\n Offset = X:1 Y:2 Z:3\n UseCallersRadius = Yes\n End\nEnd\n"
        ).unwrap(), 1);
        world.admit_fx_catalog(catalog);
        reveal_ranked_impact(&world);
        world.objects.get_mut(&id).unwrap().display.visuals.has_drawable = has_drawable;
        if empty_fx {
            world.objects.get_mut(&id).unwrap().veterancy.experience.level = VeterancyLevel::Elite;
        }
        let projectile = world.weapons.combat_system.projectiles.get_mut(&id).unwrap();
        projectile.explosion_radius = 40.0;
        let impact = ProjectileImpactFx::weapon_detonation(projectile, impact_position, None, Some(pose)).unwrap();
        world.weapons.combat_system.impact_fx.push(impact);

        let mut view = DetonationView {
            particles: ParticleSystemManager::new(),
            bone,
            draw_calls_with_fx: Vec::new(),
            completed_draw_calls: 0,
        };
        let mut template = ParticleSystemTemplate::new("DetonationFxParticle".into());
        template.info_mut().emission_volume_type = EmissionVolumeType::Sphere;
        template.info_mut().emission_volume = EmissionVolume::Sphere { radius: 2.0 };
        template.info_mut().is_emission_volume_hollow = true;
        view.particles.register_template(std::sync::Arc::new(template));
        view.particles.finish_definition_admission();
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut view),
            ..Default::default()
        };
        world.flush_projectile_impact_fx_with_effects(&mut effects).unwrap();
        let expected_draw_calls: Vec<_> = has_drawable.then_some(delay == 0 && !empty_fx).into_iter().collect();
        assert_eq!(view.draw_calls_with_fx, expected_draw_calls);
        assert_eq!(view.completed_draw_calls, usize::from(bone.is_some() && expected_position.is_some()));
        let positions: Vec<_> = view.particles.all_particle_systems().map(|system| system.position()).collect();
        assert_eq!(positions, Vec::from_iter(expected_position), "range={range}, drawable={has_drawable}, delay={delay}");
        if let Some(expected) = expected_position {
            let system_id = view.particles.all_particle_systems().next().unwrap().system_id();
            let system = view.particles.find_particle_system_mut(system_id).unwrap();
            // Observe the authored burst before capacity and LOD admission.
            system.begin_frame_emit(1, 1, &mut game_engine::common::random_value::RandomState::default());
            let emissions = system.take_pending_emissions();
            let particle = emissions.first().expect("the first emission");
            assert!((particle.position.distance(expected) - 40.0).abs() < 0.001);
        }
        assert_eq!(
            world.host_objects().registered_values().any(|object|
                object.identity.template_name == "DetonationFxChild" && object.work.producer_id == Some(id)
            ),
            !empty_fx,
            "the Elite rank's explicit None also removes its OCL",
        );
    }
}

#[test]
fn impact_callback_error_cannot_replay_retired_shells() {
    use generals_sim::object_creation_list::{
        GenericObjectCreationNugget, ObjectCreationList, ObjectCreationNugget,
    };

    const IMPACT_OCL: &str = "TestImpactSequence";
    const FIRST_CHILD: &str = "TestImpactChild";
    const REJECTED_CHILD: &str = "TestInvalidImpactChild";
    let (mut owner, source, target) = world();
    let mut nuggets = Vec::new();
    for name in [FIRST_CHILD, REJECTED_CHILD] {
        owner.definitions.templates.insert(name.into(), ThingTemplate::new(name));
        nuggets.push(ObjectCreationNugget::Generic(GenericObjectCreationNugget {
            names: vec![name.into()],
            ..Default::default()
        }));
    }
    owner
        .definitions.templates
        .get_mut(REJECTED_CHILD)
        .unwrap()
        .body.body_definition_error = Some("injected impact OCL factory failure".into());
    owner
        .admit_weapon_ocl_definition(IMPACT_OCL, ObjectCreationList::new(nuggets))
        .unwrap();
    for id in [ObjectId(9001), ObjectId(9002)] {
        let mut projectile = shell(id, source);
        projectile.target_position = Vec3::ZERO;
        projectile.target_id = Some(target);
        owner.weapons.combat_system.projectiles.insert_fixture(id, projectile);
    }
    let order = owner.weapons.combat_system.projectile_update_ids();
    owner.weapons.combat_system.projectiles.get_mut(&order[1]).unwrap().detonation_ocl_name =
        IMPACT_OCL.into();

    let count_children = |world: &GameLogic, name: &str| {
        world.host_objects().registered_values().filter(|o| o.identity.template_name == name).count()
    };
    let error = owner.update_owned_projectile_impacts(0.0).unwrap_err();
    assert!(error.to_string().contains("injected impact OCL factory failure"));
    assert_eq!(count_children(&owner, FIRST_CHILD), 1);
    assert_eq!(count_children(&owner, REJECTED_CHILD), 0);
    assert_eq!(owner.host_object(target).unwrap().active_body_ledger.health.current, 80.0);
    assert_eq!(owner.weapons.combat_system.projectile_count(), 0, "both impacts already started");

    owner.definitions.templates.get_mut(REJECTED_CHILD).unwrap().body.body_definition_error = None;
    assert!(owner.update_owned_projectile_impacts(0.0).unwrap().is_empty());
    assert_eq!(count_children(&owner, FIRST_CHILD), 1);
    assert_eq!(count_children(&owner, REJECTED_CHILD), 0);
    assert_eq!(owner.host_object(target).unwrap().active_body_ledger.health.current, 80.0);
}

#[test]
fn first_body_callback_neutralizes_controller_before_next_incidental_collision() {
    let (mut owner, source, blocker) = world();
    let (peer, peer_source, peer_blocker) = world();
    assert_eq!((source, blocker), (peer_source, peer_blocker));
    let order = [ObjectId(9001), ObjectId(9002)];
    for id in order.into_iter().rev() {
        owner
            .weapons.combat_system
            .projectiles
            .insert_fixture(id, shell(id, source));
    }
    assert_eq!(owner.weapons.combat_system.projectile_update_ids(), order);
    let first = owner.weapons.combat_system.projectiles.get_mut(&order[0]).unwrap();
    first.target_id = Some(blocker);
    first.target_position = Vec3::ZERO;
    first.damage = 1.0;
    first.damage_type = DamageType::KillPilot;
    let retired = owner.update_owned_projectile_impacts(0.0).unwrap();
    assert_eq!(owner.host_object(blocker).unwrap().owner_player_id, Some(0));
    assert_eq!(
        owner.host_object(blocker).unwrap().active_body_ledger.health.current,
        80.0,
        "second STRUCTURES-only shell must observe first callback's neutral controller"
    );
    assert_eq!(retired, order);
    assert_eq!(owner.weapons.combat_system.projectile_count(), 0);
    assert_eq!(
        peer.host_object(peer_blocker).unwrap().owner_player_id,
        Some(1)
    );
    assert_eq!(
        peer.host_object(peer_blocker).unwrap().active_body_ledger.health.current,
        100.0
    );
}

#[test]
fn registered_dead_target_is_not_missile_target_disappearance() {
    let (mut owner, source, target) = world();
    let (target_object, fixture_partition_target_object) =
        owner.host_object_and_partition_mut(target).unwrap();
    target_object.set_position_with_partition_owner(
        Vec3::new(1000.0, 0.0, 0.0),
        0,
        &mut Default::default(),
        fixture_partition_target_object,
    );
    target_object.active_body_ledger.health.current = 0.0;
    assert!(!target_object.is_alive());
    let id = ObjectId(9001);
    let mut missile = shell(id, source);
    missile.target_id = Some(target);
    missile.target_position = Vec3::new(1234.0, 0.0, 0.0);
    missile.is_homing = true;
    missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
    missile.projectile_lifecycle = Some(HostProjectileLifecycle::Missile {
        try_to_follow_target: true,
        fuel_lifetime_frames: 0,
        detonate_on_no_fuel: false,
        detonate_calls_kill: false,
        kill_self_delay_frames: 30,
    });
    owner.weapons.combat_system.projectiles.insert_fixture(id, missile);
    assert!(owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap().is_empty());
    let missile = &owner.weapons.combat_system.projectiles.as_map()[&id];
    assert_eq!(
        missile.missile_kill_self_started_frame, None,
        "CPP getGoalObject returns a registered pointer, not an isAlive filter"
    );
    assert_eq!(missile.target_position.x, 1000.0);
    assert!(missile.position.x > 0.0);
    owner.objects.remove(&target);
    assert!(owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap().is_empty());
    assert!(
        owner.weapons.combat_system.projectiles.as_map()[&id]
            .missile_kill_self_started_frame
            .is_some()
    );
}

#[test]
fn authored_projectile_vertical_extent_controls_intervening_structure_collision_per_world() {
    let text = "Object VerticalShell\n Geometry = SPHERE\n GeometryMajorRadius = 2\n \
                Behavior = DumbProjectileBehavior Flight\n End\nEnd\n";
    let mut parser = crate::assets::ini_parser::IniParser::new();
    parser.parse_ini_content(text, "vertical-shell.ini").unwrap();
    let definitions = crate::game_logic::projectile_definitions::ProjectileDefinitions::from_effective_definitions(
        parser.get_all_definitions().iter().map(|(name, row)| (name.as_str(), row)),
        -64.0,
    ).unwrap();
    let mut worlds = Vec::new();
    for height in [12.1, 12.0] {
        let (mut owner, source, blocker) = world();
        let object = owner.objects.get_mut(&blocker).unwrap();
        object.owner_player_id = Some(0);
        let mut pending = super::tests::lifecycle_test_pending_projectile(
            "VerticalShell", None, Vec3::new(1000.0, height, 0.0),
        );
        pending.shooter_id = source;
        pending.shooter_pos = Vec3::new(-1.0, height, 0.0);
        pending.speed = 30.0;
        pending.damage_type = DamageType::Unresistable;
        // DumbProjectileBehavior detonates at its current position. A zero
        // radius would retire the projectile without damaging the contact.
        pending.splash_radius = 20.0;
        pending.radius_damage_affects |= generals_sim::weapon::WeaponAffectsMask::ALLIES;
        pending.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_STRUCTURES;
        queue_projectile(&mut owner.weapons.combat_system, pending);
        super::tests::drain_pending_projectiles(
            &mut owner.weapons.combat_system, owner.objects.read(), owner.timing.frame, &definitions,
        );
        let id = owner.weapons.combat_system.projectiles.as_map().keys().copied().next().unwrap();
        assert_eq!(owner.weapons.combat_system.projectiles.as_map()[&id].collision_geometry.unwrap().major_radius, 2.0);
        worlds.push((owner, blocker, id));
    }
    assert_eq!(worlds[0].2, worlds[1].2);
    let (mut above, above_blocker, above_id) = worlds.remove(0);
    let (mut touching, touching_blocker, touching_id) = worlds.remove(0);
    assert!(above.update_owned_projectile_impacts(1.0 / 30.0).unwrap().is_empty());
    assert!(above.weapons.combat_system.projectiles.as_map().contains_key(&above_id));
    assert!(!touching.update_owned_projectile_impacts(1.0 / 30.0).unwrap().is_empty());
    assert!(!touching.weapons.combat_system.projectiles.as_map().contains_key(&touching_id));
    assert!(above.weapons.combat_system.projectiles.as_map().contains_key(&above_id));
    assert_eq!(above.host_object(above_blocker).unwrap().active_body_ledger.health.current, 100.0);
    assert!(touching.host_object(touching_blocker).unwrap().active_body_ledger.health.current < 100.0);
}

#[test]
fn walls_bit_hits_authored_fences_independently_of_structure_and_controller() {
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };

    // CrusaderTankGun has this mask in the mounted Zero Hour Weapon.ini.
    let mut weapons = std::collections::HashMap::new();
    parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon CrusaderTankGun\n  ProjectileCollidesWith = STRUCTURES WALLS\nEnd\n\
         Weapon WallsOnly\n  ProjectileCollidesWith = WALLS\nEnd\n",
        WeaponDefinitionLoadType::Normal,
    );

    let blockers = r#"
Object CollisionSource
    KindOf = INFANTRY
    Body = ActiveBody BodyTag
        MaxHealth = 100
        InitialHealth = 100
    End
End
Object AmericaWall
    KindOf = IMMOBILE STRUCTURE DEFENSIVE_WALL
    FenceWidth = 19
    Body = StructureBody BodyTag
        MaxHealth = 1000
        InitialHealth = 1000
    End
    Geometry = BOX
    GeometryMajorRadius = 10
    GeometryMinorRadius = 2
    GeometryHeight = 10
End
Object ChainLinkFence01
    KindOf = IMMOBILE FORCEATTACKABLE
    FenceWidth = 27.35
    Body = ActiveBody BodyTag
        MaxHealth = 1
        InitialHealth = 1
    End
    Geometry = BOX
    GeometryMajorRadius = 14
    GeometryMinorRadius = 1
    GeometryHeight = 10
End
Object PlainBuilding
    KindOf = IMMOBILE STRUCTURE
    Body = StructureBody BodyTag
        MaxHealth = 1000
        InitialHealth = 1000
    End
    Geometry = BOX
    GeometryMajorRadius = 10
    GeometryMinorRadius = 2
    GeometryHeight = 10
End
"#;

    for (weapon, template, blocker_owner, expected_hit) in [
        ("crusadertankgun", "AmericaWall", 1, true),
        ("crusadertankgun", "ChainLinkFence01", 1, true),
        ("wallsonly", "PlainBuilding", 2, false),
    ] {
        let mut owner = GameLogic::new();
        owner
            .admit_object_ini_sources([("collision-blockers.ini".into(), blockers.into())])
            .unwrap();
        owner.timing.frame = 100;
        let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        owner.add_player(neutral);
        owner.add_player(Player::new(1, Team::USA, "Owner", true));
        owner.add_player(Player::new(2, Team::GLA, "Other", true));
        let source = owner
            .create_object_for_player("CollisionSource", 1, Vec3::new(-50.0, 0.0, 0.0))
            .unwrap();
        let blocker = owner
            .create_object_for_player(template, blocker_owner, Vec3::ZERO)
            .unwrap();
        let actual_width = owner.host_object(blocker).unwrap().get_template().geometry.fence_width;
        assert_eq!(actual_width > 0.0, template != "PlainBuilding");

        let id = ObjectId(9001);
        let mut projectile = shell(id, source);
        projectile.position = Vec3::new(-1.0, 1.0, 0.0);
        projectile.target_position = Vec3::new(1000.0, 1.0, 0.0);
        projectile.projectile_collides = weapons[weapon].collide_mask.bits();
        // This fixture observes the collision itself. Body damage is covered
        // by the intended-victim and STRUCTURES callback tests above.
        projectile.no_damage = true;
        owner.weapons.combat_system.projectiles.insert_fixture(id, projectile);

        let retired = owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
        assert_eq!(retired.contains(&id), expected_hit, "{weapon} crossing {template}");
    }
}

const SWEPT_FLIGHT_INI: &str = r#"
Object SweptShooter
    KindOf = VEHICLE
    Body = ActiveBody BodyTag
        MaxHealth = 200
        InitialHealth = 200
    End
End
Object SweptThinWall
    KindOf = IMMOBILE STRUCTURE DEFENSIVE_WALL
    FenceWidth = 20
    Body = StructureBody BodyTag
        MaxHealth = 500
        InitialHealth = 500
    End
    Geometry = BOX
    GeometryMajorRadius = 2
    GeometryMinorRadius = 15
    GeometryHeight = 12
End
Object SweptSlowMissile
    KindOf = PROJECTILE SMALL_MISSILE
    Body = ActiveBody BodyTag
        MaxHealth = 100
        InitialHealth = 100
    End
    Behavior = MissileAIUpdate Flight
        UseWeaponSpeed = Yes
    End
    Behavior = PhysicsBehavior PhysTag
        Mass = 1
    End
    Geometry = SPHERE
    GeometryMajorRadius = 1
End
Object CrossingAircraft
    KindOf = AIRCRAFT VEHICLE
    Body = ActiveBody BodyTag
        MaxHealth = 500
        InitialHealth = 500
    End
    Geometry = SPHERE
    GeometryMajorRadius = 2
End
Object SweptFlatShell
    KindOf = PROJECTILE
    Body = ActiveBody BodyTag
        MaxHealth = 100
        InitialHealth = 100
    End
    Behavior = DumbProjectileBehavior DumbTag
        FirstHeight = 0
        SecondHeight = 0
        FirstPercentIndent = 30%
        SecondPercentIndent = 70%
    End
    Behavior = PhysicsBehavior PhysTag
        Mass = 0.01
    End
    Geometry = SPHERE
    GeometryIsSmall = Yes
    GeometryMajorRadius = 1.0
End
Object SweptArcShell
    KindOf = PROJECTILE
    Body = ActiveBody BodyTag
        MaxHealth = 100
        InitialHealth = 100
    End
    Behavior = DumbProjectileBehavior DumbTag
        FirstHeight = 40
        SecondHeight = 40
        FirstPercentIndent = 30%
        SecondPercentIndent = 70%
    End
    Behavior = PhysicsBehavior PhysTag
        Mass = 0.01
    End
    Geometry = SPHERE
    GeometryIsSmall = Yes
    GeometryMajorRadius = 1.0
End
"#;

#[test]
fn registered_shell_hits_cover_at_the_endpoint_or_before_a_ground_strike() {
    // In both cases the first hull is the wall. One shot ends inside it.
    // The other would cross the ground further downrange in the same tick.
    for end in [Vec3::new(50., 4., 40.), Vec3::new(120., -4., 40.)] {
        verify_swept_cover(ShellStep::Advance(end), None, true);
    }
}

#[test]
fn terrain_strike_does_not_stretch_the_projectile_clock() {
    // x=20..120 in one tick, terrain sampled at x=57.5 (t=.375).
    // A plane at x=40 crosses at .20 or .533. Only the former intercepts.
    let end = Vec3::new(120., -12., 40.);
    verify_swept_cover(ShellStep::Advance(end), Some((20., 120.)), true);
    verify_swept_cover(ShellStep::Advance(end), Some((0., 75.)), false);
}

#[test]
fn terminal_shell_cannot_intercept_an_aircraft_later_in_the_frame() {
    // The shell explodes at x=40 before movement. A plane crosses its
    // position at t=.5 and both endpoints are outside the blast.
    for step in [ShellStep::Expired, ShellStep::Exhausted] {
        verify_swept_cover(step, Some((0., 80.)), false);
    }
}

#[derive(Debug, Copy, Clone)]
enum ShellStep {
    Advance(Vec3),
    Expired,
    Exhausted,
}

fn swept_shell_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("swept-cover.ini".into(), SWEPT_FLIGHT_INI.into())])
        .unwrap();
    super::tests::admit_flat_projectile_terrain(&mut world);
    world.timing.frame = 50;
    world.add_player(Player::new(1, Team::USA, "Attacker", true));
    world.add_player(Player::new(2, Team::GLA, "Defender", true));
    let shooter = world
        .create_object_for_player("SweptShooter", 1, Vec3::new(10., 0., 40.))
        .unwrap();
    world
        .get_player_mut(1)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    (world, shooter)
}

fn swept_shell(
    world: &mut GameLogic,
    shooter: ObjectId,
    launch: Vec3,
    step: ShellStep,
) -> Projectile {
    let id = world
        .create_object_for_player("SweptFlatShell", 1, launch)
        .unwrap();
    let mut shot = Projectile::fired(
        id,
        launch,
        Vec3::new(170., 0., 40.),
        60.,
        8.,
        shooter,
        None,
        600.,
        false,
    );
    shot.source_owner_player_id = Some(1);
    shot.source_team = Team::USA;
    shot.projectile_object_name = "SweptFlatShell".into();
    shot.projectile_actor_birth = Some((
        world.host_object(id).unwrap().display.visual_object_generation,
        world.view.visual_world_epoch,
    ));
    shot.flight = Some(
        world
            .rules.combat_rules.projectile_definitions
            .get("SweptFlatShell")
            .unwrap()
            .flight
            .clone(),
    );
    shot.flight_runtime.path = match step {
        ShellStep::Advance(end) => vec![launch, end],
        ShellStep::Expired => {
            shot.projectile_lifecycle = Some(HostProjectileLifecycle::DumbProjectile {
                max_lifespan_frames: 1,
                detonate_calls_kill: false,
            });
            vec![launch, Vec3::new(80., 4., 40.)]
        }
        ShellStep::Exhausted => vec![launch],
    };
    shot.flight_runtime.step = 1;
    shot.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT;
    shot
}

#[test]
fn later_projectile_can_intercept_a_live_shell_but_not_one_pending_destruction() {
    let launch = Vec3::new(40., 4., 40.);
    for step in [ShellStep::Advance(launch + Vec3::X), ShellStep::Expired] {
        let (mut world, shooter) = swept_shell_world();
        let mut first = swept_shell(&mut world, shooter, launch, step);
        first.no_damage = true;
        let mut interceptor = swept_shell(
            &mut world,
            shooter,
            Vec3::new(20., 4., 40.),
            ShellStep::Advance(Vec3::new(80., 4., 40.)),
        );
        interceptor.projectile_collides = generals_sim::weapon::WeaponCollideMask::PROJECTILE;
        interceptor.no_damage = true;
        let (first_id, interceptor_id) = (first.id, interceptor.id);
        assert!(first_id < interceptor_id);
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        world
            .weapons.combat_system
            .projectiles
            .insert_fixture(first_id, first);
        world
            .weapons.combat_system
            .projectiles
            .insert_fixture(interceptor_id, interceptor);

        let retired = world.update_owned_projectile_impacts(1. / 30.).unwrap();
        if matches!(step, ShellStep::Expired) {
            assert_eq!(retired, vec![first_id]);
            assert_eq!(
                world.weapons.combat_system.get_projectiles()[&interceptor_id].position,
                Vec3::new(80., 4., 40.)
            );
        } else {
            assert_eq!(retired, vec![interceptor_id]);
        }
    }
}

fn verify_swept_cover(step: ShellStep, crossing: Option<(f32, f32)>, expected: bool) {
    let (mut world, shooter) = swept_shell_world();
    let (kind, at) = crossing.map_or(("SweptThinWall", Vec3::new(50., 0., 40.)), |(z, _)| {
        ("CrossingAircraft", Vec3::new(40., 1., z))
    });
    let obstacle = world.create_object_for_player(kind, 2, at).unwrap();
    let launch = match step {
        ShellStep::Advance(_) => Vec3::new(20., 4., 40.),
        ShellStep::Expired | ShellStep::Exhausted => Vec3::new(40., 4., 40.),
    };
    let shot = swept_shell(&mut world, shooter, launch, step);
    let id = shot.id;
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.weapons.combat_system.projectiles.insert_fixture(id, shot);

    let mut motion = crate::game_logic::game_logic::FrameTravel::default();
    if let Some((_, z)) = crossing {
        motion.observe(world.host_object(obstacle).unwrap());
        world.objects.get_mut(&obstacle).unwrap().set_position_with_partition_owner(
            at.with_z(z), world.timing.frame, &mut Default::default(), &mut world.partition_manager,
        );
        motion.finish(&mut world.objects);
    }
    assert_eq!(
        world
            .update_travel_contacts(1. / 30., &mut Default::default(), &motion)
            .unwrap(),
        vec![id]
    );
    let hp = world.host_object(obstacle).unwrap().active_body_ledger.health.current;
    assert_eq!(
        hp < 500.,
        expected,
        "interception on {step:?} with {crossing:?}"
    );
    assert!(
        world
            .update_owned_projectile_impacts(1. / 30.)
            .unwrap()
            .is_empty()
    );
    assert_eq!(world.host_object(obstacle).unwrap().active_body_ledger.health.current, hp);
}

#[test]
fn registered_flights_cross_walls_and_aircraft_only_at_matching_times_and_heights() {
    // Same spatial crossing, different timing or altitude.
    // The flat step goes from -10 to +20. Only the first crossing
    // reaches x=z=0 at t=1/3. The slow flight moves one unit per tick.
    for (shell_name, path, expect_hit) in [
        ("SweptFlatShell", None, true),
        ("SweptArcShell", None, false),
        ("SweptFlatShell", Some((4., -20., 40.)), true),
        ("SweptFlatShell", Some((4., -30., 30.)), false),
        ("SweptFlatShell", Some((4., 0., 0.)), true),
        ("SweptFlatShell", Some((18., -20., 40.)), false),
        ("SweptFlatShell", Some((4., -5., 55.)), false),
        ("SweptFlatShell", Some((4., -30., 0.)), false),
        ("SweptSlowMissile", Some((4., -30., 30.)), true),
        ("SweptSlowMissile", Some((14., -30., 30.)), false),
    ] {
        let mut owner = GameLogic::new();
        owner
            .admit_object_ini_sources([("swept-tunnel.ini".into(), SWEPT_FLIGHT_INI.into())])
            .unwrap();
        owner.timing.frame = 50;
        owner.add_player(Player::new(1, Team::USA, "Attacker", true));
        owner.add_player(Player::new(2, Team::GLA, "Defender", true));

        for (player, other) in [(1, 2), (2, 1)] {
            owner.get_player_mut(player).unwrap().set_map_relationship(
                other, game_engine::common::game_common::Relationship::Enemies,
            );
        }
        let shooter = owner
            .create_object_for_player("SweptShooter", 1, Vec3::new(-12.0, 0.0, 0.0))
            .unwrap();
        let (kind, start) = path.map_or(("SweptThinWall", Vec3::ZERO), |(y, z, _)| {
            ("CrossingAircraft", Vec3::new(0., y, z))
        });
        let obstacle = owner
            .create_object_for_player(kind, 2, start)
            .unwrap();
        let _ = owner.update_owned_partition_with_effects(&mut Default::default());

        let slow = shell_name == "SweptSlowMissile";
        let launch = Vec3::new(if slow { -1.5 } else { -10. }, 4., 0.);
        let speed = if slow { 30. } else { 600. };
        let proj_id = owner
            .create_object_for_player(shell_name, 1, launch)
            .unwrap();
        let birth = (
            owner.host_object(proj_id).unwrap().display.visual_object_generation,
            owner.view.visual_world_epoch,
        );
        let profile = owner.rules.combat_rules.projectile_definitions.get(shell_name).unwrap().clone();
        let mut proj = Projectile::fired(
            proj_id,
            launch,
            Vec3::new(50.0, 4.0, 0.0),
            60.0,
            5.0,
            shooter,
            None,
            speed,
            false,
        );
        proj.source_owner_player_id = Some(1);
        proj.source_team = Team::USA;
        proj.projectile_object_name = shell_name.into();
        proj.projectile_actor_birth = Some(birth);
        proj.collision_geometry = Some(owner.host_object(proj_id).unwrap().geometry_info().clone());
        proj.flight = Some(profile.flight.clone());
        proj.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT;
        proj.bind_authored_flight(
            launch,
            Vec3::new(50.0, 4.0, 0.0),
            speed,
            |_, _| Some(0.0),
        );
        owner.weapons.combat_system.projectiles.insert_fixture(proj_id, proj);

        // Finish launch before moving the other body across the next tick.
        let retired_0 = owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
        let mut motion = crate::game_logic::game_logic::FrameTravel::default();
        if let Some((y, _, end)) = path {
            motion.observe(owner.host_object(obstacle).unwrap());
            owner.objects.get_mut(&obstacle).unwrap().set_position_with_partition_owner(
                Vec3::new(0., y, end), owner.timing.frame, &mut Default::default(), &mut owner.partition_manager,
            );
            motion.finish(&mut owner.objects);
        }
        if let Some((height, _, _)) = path {
            let shot = owner.weapons.combat_system.get_projectiles().get(&proj_id).unwrap();
            let objects = owner.objects.read().with_players(owner.get_players()).with_team_factory(&owner.team_factory);
            assert!(crate::game_logic::combat::accepts_owned_projectile_contact(shot, objects, obstacle, owner.timing.frame),
                "airborne contact eligibility at {height}, pose {:?}", owner.host_object(obstacle).unwrap().get_position());
        }
        let retired_1 = owner.update_travel_contacts(1.0 / 30.0, &mut Default::default(), &motion).unwrap();
        let remaining = owner.weapons.combat_system.get_projectiles().get(&proj_id);
        let contact = retired_0.contains(&proj_id) || retired_1.contains(&proj_id)
            || remaining.is_some_and(|p| p.missile_drawable_hidden());
        assert_eq!(
            contact, expect_hit,
            "{shell_name}: {path:?} expected hit = {expect_hit}, segment {:?}, hp = {}",
            remaining.map(|p| (p.previous_position, p.position)),
            owner.host_object(obstacle).unwrap().active_body_ledger.health.current
        );
        if expect_hit {
            assert!(
                owner.host_object(obstacle).unwrap().active_body_ledger.health.current < 500.0,
                "{shell_name} must affect the body at its crossing position {path:?}"
            );
        }
    }
}

#[test]
fn vapor_screen_interrupts_guidance_without_losing_the_missile_or_victim() {
    use generals_sim::environment::atmosphere::Parcel;
    let (mut owner, source, target) = world();
    let (victim, partition) = owner.host_object_and_partition_mut(target).unwrap();
    victim.set_position_with_partition_owner(
        Vec3::new(1000., 0., 0.), 0, &mut Default::default(), partition,
    );
    let id = ObjectId(9001);
    let mut missile = shell(id, source);
    missile.target_id = Some(target);
    missile.target_position = Vec3::new(950., 0., 0.);
    missile.is_homing = true;
    missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
    owner.weapons.combat_system.projectiles.insert_fixture(id, missile);
    owner.battle.environment.atmosphere.emit(Parcel {
        smoke: 0.,
        center: Vec3::new(500., 2., 0.), radius: 18., heat: 1., vapor: 1.,
        velocity: Vec3::ZERO, ceiling: None,
    });
    owner.update_owned_projectile_impacts(1./30.).unwrap();
    let flight = &owner.weapons.combat_system.projectiles.as_map()[&id];
    assert_eq!(flight.target_id, Some(target));
    assert_eq!(flight.target_position.x, 950.);
    assert!(flight.position.x > 0.);
    for tick in 101..=131 { owner.advance_atmosphere(tick, 0.); }
    owner.update_owned_projectile_impacts(1./30.).unwrap();
    assert_eq!(owner.weapons.combat_system.projectiles.as_map()[&id].target_position.x, 1000.);
}
