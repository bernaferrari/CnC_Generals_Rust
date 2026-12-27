use super::*;

fn noop_dispatch(_: &str, _: Vec3, _: Option<Vec3>, _: f32, _: f32, _: Option<glam::Mat4>) -> bool {
    true
}

fn spawn_weapon_fire_fx_for_test(
    registry: &mut CombatParticleRegistry,
    muzzle_pos: Vec3,
    impact_pos: Option<Vec3>,
    frame: u32,
    shooter: ObjectId,
    target: Option<ObjectId>,
) -> Vec<u32> {
    registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
        muzzle_pos,
        impact_pos,
        frame,
        shooter,
        target,
        "",
        "",
        "",
        "",
        0.0,
        0.0,
        None,
        &mut noop_dispatch,
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_weapon_fire_fx_named_for_test(
    registry: &mut CombatParticleRegistry,
    muzzle_pos: Vec3,
    impact_pos: Option<Vec3>,
    frame: u32,
    shooter: ObjectId,
    target: Option<ObjectId>,
    fire_fx_name: &str,
    detonation_fx_name: &str,
) -> Vec<u32> {
    registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
        muzzle_pos,
        impact_pos,
        frame,
        shooter,
        target,
        fire_fx_name,
        detonation_fx_name,
        "",
        "",
        0.0,
        0.0,
        None,
        &mut noop_dispatch,
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_weapon_fire_fx_named_ocl_for_test(
    registry: &mut CombatParticleRegistry,
    muzzle_pos: Vec3,
    impact_pos: Option<Vec3>,
    frame: u32,
    shooter: ObjectId,
    target: Option<ObjectId>,
    fire_fx_name: &str,
    detonation_fx_name: &str,
    fire_ocl_name: &str,
    detonation_ocl_name: &str,
    primary_speed: f32,
    override_radius: f32,
) -> Vec<u32> {
    registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
        muzzle_pos,
        impact_pos,
        frame,
        shooter,
        target,
        fire_fx_name,
        detonation_fx_name,
        fire_ocl_name,
        detonation_ocl_name,
        primary_speed,
        override_radius,
        None,
        &mut noop_dispatch,
    )
}

#[test]
fn pristine_body_still_resolves_authored_auto_particle_bones() {
    use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
    let mut rules = BodyAutoParticleRules::default();
    rules.fire_small_prefix = "FIRESMALL".into();
    rules.fire_small_system = "PristineFireWitness".into();
    rules.fire_small_max = 1;
    let mut registry = CombatParticleRegistry::new();
    registry.admit_body_auto_particle_baseline(rules);
    let owner = ObjectId(901);
    registry.replace_body_auto_particles_with_bones_core(
        owner,
        Vec3::ZERO,
        7,
        false,
        &[("FIRESMALL".into(), vec![Vec3::new(1.0, 0.0, 0.0)])],
        &mut (),
        &mut Default::default(),
    );
    assert!(
        registry
            .systems_of_kind(CombatParticleKind::BodyFire)
            .iter()
            .any(|entry| entry.source_object == Some(owner)
                && entry.template_name == "PristineFireWitness")
    );
    registry.clear_state();
}

#[test]
fn body_particle_rules_follow_each_registry_and_map_reset_uses_its_baseline() {
    use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
    let mut a_rules = BodyAutoParticleRules::default();
    a_rules.fire_small_prefix = "FIRESMALL".into();
    a_rules.fire_small_system = "WorldAFire".into();
    a_rules.fire_small_max = 1;
    let mut b_rules = BodyAutoParticleRules::default();
    b_rules.fire_small_prefix = "FIRESMALL".into();
    b_rules.fire_small_system = "WorldBFire".into();
    b_rules.fire_small_max = 2;

    let mut a = CombatParticleRegistry::new();
    let mut b = CombatParticleRegistry::new();
    a.admit_body_auto_particle_baseline(a_rules.clone());
    b.admit_body_auto_particle_baseline(b_rules.clone());
    let map_rules = a_rules
        .clone()
        .overlay_ini_text("GameData\nAutoFireParticleSmallSystem = WorldAMapFire\nEnd")
        .unwrap();
    a.apply_body_auto_particle_map_rules(map_rules);

    let a_map = body_auto_particle_specs(false, &a.body_auto_particle_effective);
    let b_live = body_auto_particle_specs(false, &b.body_auto_particle_effective);
    assert_eq!(a_map[0].template, "WorldAMapFire");
    assert_eq!(b_live[0].template, "WorldBFire");
    a.reset_body_auto_particle_map_rules();
    let a_reset = body_auto_particle_specs(false, &a.body_auto_particle_effective);
    assert_eq!(a_reset[0].template, "WorldAFire");
    assert_eq!(b_live[0].template, "WorldBFire");
}

#[test]
fn body_particle_specs_preserve_empty_templates_prefixes_and_nonpositive_counts() {
    use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
    let mut rules = BodyAutoParticleRules::default();
    rules.fire_small_prefix.clear();
    rules.fire_small_system.clear();
    rules.fire_small_max = 0;
    rules.fire_medium_prefix = "AuthoredMediumBone".into();
    rules.fire_medium_system = "None".into();
    rules.fire_medium_max = -3;

    let specs = body_auto_particle_specs(false, &rules);
    assert_eq!(specs[0].prefix, "");
    assert_eq!(specs[0].template, "");
    assert_eq!(specs[0].max_systems, 0);
    assert_eq!(specs[1].prefix, "AuthoredMediumBone");
    assert_eq!(specs[1].template, "None");
    assert_eq!(specs[1].max_systems, -3);
}

#[test]
fn leftover_manager_feed_swizzles_host_y_up_to_z_up() {
    // Host `(x, height, z_ground)` → leftover/C++ `(x, y_ground, z_height)`.
    let leftover = host_local_to_cpp(Vec3::new(10.0, 20.0, 30.0));
    assert!((leftover.x - 10.0).abs() < f32::EPSILON);
    assert!((leftover.y - 30.0).abs() < f32::EPSILON);
    assert!((leftover.z - 20.0).abs() < f32::EPSILON);
}

#[test]
fn registry_spawn_fire_creates_muzzle_entry_only() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_for_test(
        &mut reg,
        Vec3::new(1.0, 0.0, 1.0),
        Some(Vec3::new(50.0, 0.0, 50.0)),
        3,
        ObjectId(1),
        Some(ObjectId(2)),
    );
    // C++ Weapon.cpp:903-939: without an authored DetonationFX list the
    // impact plays nothing — no generic BulletImpact preset spawn.
    assert_eq!(ids.len(), 1);
    assert_eq!(
        reg.systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
            .len(),
        1
    );
    assert_eq!(
        reg.systems_of_kind(CombatParticleKind::WeaponImpact).len(),
        0
    );
    let muzzle = reg.get(ids[0]).unwrap();
    assert_eq!(muzzle.template_name, "MuzzleFlash");
    assert_eq!(muzzle.source_object, Some(ObjectId(1)));
}

#[test]
fn registry_entries_are_not_just_logs() {
    let mut reg = CombatParticleRegistry::new();
    let id = reg.spawn(
        CombatParticleKind::DeathExplosion,
        Vec3::ZERO,
        0,
        None,
        None,
    );
    // Observable registry entry with stable identity + template.
    let entry = reg.get(id).expect("must exist in registry");
    assert!(entry.active);
    assert!(!entry.template_name.is_empty());
    assert_eq!(reg.system_count(), 1);
    assert_eq!(reg.spawned_this_frame(), &[id]);
}

#[test]
fn restore_from_snapshot_preserves_active_and_retired_systems_in_id_order() {
    let mut reg = CombatParticleRegistry::new();
    let id = reg.spawn(
        CombatParticleKind::WeaponMuzzleFlash,
        Vec3::new(3.0, 0.0, 4.0),
        12,
        Some(ObjectId(1)),
        None,
    );
    let later = reg.spawn(
        CombatParticleKind::DeathExplosion,
        Vec3::ONE,
        13,
        None,
        None,
    );
    reg.deactivate_core(later, &mut ());
    let snap = reg.systems_snapshot();
    let next = reg.next_id();

    let mut loaded = CombatParticleRegistry::new();
    loaded
        .restore_core(next, snap.iter().rev().cloned())
        .unwrap();
    assert_eq!(loaded.active_count(), 1);
    assert_eq!(loaded.system_count(), 2);
    assert_eq!(
        loaded
            .active_systems()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        [id]
    );
    assert!(!loaded.get(later).unwrap().active);
    assert_eq!(loaded.systems_snapshot(), snap);
    let entries: Vec<_> = loaded.systems_in_id_order().collect();
    assert_eq!([entries[0].id, entries[1].id], [id, later]);
    assert!(std::ptr::eq(entries[0], loaded.get(id).unwrap()));
    let entry = loaded.get(id).expect("restored system");
    assert!(entry.active);
    assert_eq!(entry.kind, CombatParticleKind::WeaponMuzzleFlash);
    assert!((entry.position.x - 3.0).abs() < f32::EPSILON);
    assert_eq!(loaded.next_id(), next);
}

#[test]
fn fire_fx_name_stamped_on_muzzle_and_impact() {
    use glam::Vec3;
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::new(1.0, 0.0, 0.0)),
        3,
        ObjectId(9),
        Some(ObjectId(10)),
        "WeaponFX_GenericTankGunNoTracer",
        "WeaponFX_JetMissileDetonation",
    );
    assert_eq!(ids.len(), 2);
    let muzzle = reg.get(ids[0]).expect("muzzle");
    assert_eq!(muzzle.fx_list_name, "WeaponFX_GenericTankGunNoTracer");
    assert_eq!(muzzle.template_name, "WeaponFX_GenericTankGunNoTracer");
    let impact = reg.get(ids[1]).expect("impact");
    assert_eq!(impact.fx_list_name, "WeaponFX_JetMissileDetonation");
}

#[test]
fn impact_detonation_fx_stamps_name() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::ONE),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "FX_Muzzle",
        "FX_Detonate",
    );
    assert_eq!(ids.len(), 2);
    let impact = reg.get(ids[1]).expect("impact");
    assert_eq!(impact.fx_list_name, "FX_Detonate");
    assert_eq!(impact.template_name, "FX_Detonate");
}

#[test]
fn authored_fire_and_detonation_fx_do_not_mirror_client_presets() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::ONE),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "WeaponFX_GenericTankGunNoTracer",
        "WeaponFX_JetMissileDetonation",
    );
    assert_eq!(ids.len(), 2);
    let muzzle = reg.get(ids[0]).expect("muzzle");
    assert!(
        muzzle.client_system_id.is_none(),
        "FireFX is an FXList; ParticleSystems come from dispatch only"
    );
    let impact = reg.get(ids[1]).expect("impact");
    assert!(
        impact.client_system_id.is_none(),
        "DetonationFX is an FXList; ParticleSystems come from dispatch only"
    );
}

#[test]
fn impact_detonation_ocl_stamps_name() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_ocl_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::ONE),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "FX_Muzzle",
        "FX_Detonate",
        "OCL_FireFieldSmall",
        "OCL_PoisonFieldMedium",
        0.0,
        0.0,
    );
    assert_eq!(ids.len(), 2);
    let muzzle = reg.get(ids[0]).expect("muzzle");
    assert_eq!(muzzle.ocl_list_name, "OCL_FireFieldSmall");
    let impact = reg.get(ids[1]).expect("impact");
    assert_eq!(impact.fx_list_name, "FX_Detonate");
    assert_eq!(impact.ocl_list_name, "OCL_PoisonFieldMedium");
}

#[test]
fn fire_fx_dispatch_accepts_weapon_speed() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_ocl_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::new(30.0, 0.0, 0.0)),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "WeaponFX_HumveeMachineGun",
        "",
        "",
        "",
        600.0,
        0.0,
    );
    assert!(!ids.is_empty());
}

#[test]
fn fire_fx_dispatch_threads_primary_damage_radius() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_ocl_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::new(30.0, 0.0, 0.0)),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "WeaponFX_TomahawkMissile",
        "WeaponFX_TomahawkMissileDetonation",
        "",
        "",
        0.0,
        25.0,
    );
    assert_eq!(ids.len(), 2);
}

#[test]
fn empty_detonation_fx_spawns_no_generic_impact_preset() {
    let mut reg = CombatParticleRegistry::new();
    let ids = spawn_weapon_fire_fx_named_ocl_for_test(
        &mut reg,
        Vec3::ZERO,
        Some(Vec3::ONE),
        1,
        ObjectId(1),
        Some(ObjectId(2)),
        "FX_Muzzle",
        "",
        "",
        "",
        0.0,
        0.0,
    );
    // C++ Weapon.cpp:903-939 plays nothing at the impact without an
    // authored DetonationFX list — never a generic BulletImpact preset.
    assert_eq!(ids.len(), 1, "only the muzzle entry may spawn");
    assert!(
        !reg.active_systems
            .values()
            .any(|entry| entry.kind == CombatParticleKind::WeaponImpact),
    );
}

#[test]
fn one_shot_systems_deactivate_once_system_lifetime_elapses() {
    let mut reg = CombatParticleRegistry::new();
    let explosion = reg.spawn(
        CombatParticleKind::DeathExplosion,
        Vec3::ZERO,
        5,
        Some(ObjectId(1)),
        None,
    );
    let smoke = reg.spawn(
        CombatParticleKind::DeathSmoke,
        Vec3::ZERO,
        5,
        Some(ObjectId(1)),
        None,
    );

    // Registry frame still at 0: lifetime has not elapsed.
    reg.clear_frame_events_core(&mut ());
    assert!(reg.get(explosion).expect("explosion").active);

    // frame - spawned_frame reaches the 2-frame MediumExplosion lifetime.
    reg.sync_projectile_exhausts_core(7, &[], &mut ());
    reg.clear_frame_events_core(&mut ());
    assert!(!reg.get(explosion).expect("explosion").active);
    // SmokePlume residual lives 600 frames — untouched at 7.
    assert!(reg.get(smoke).expect("smoke").active);

    reg.sync_projectile_exhausts_core(605, &[], &mut ());
    reg.clear_frame_events_core(&mut ());
    assert!(!reg.get(smoke).expect("smoke").active);
}

#[test]
fn salvo_keeps_newest_trail_and_observes_repeated_updates_in_order() {
    let mut reg = CombatParticleRegistry::new();
    let shooter = ObjectId(12);
    let mut spawn = |id| {
        reg.spawn_with_template(
            CombatParticleKind::ProjectileExhaust,
            "Jet".into(),
            Vec3::ZERO,
            8,
            Some(shooter),
            id,
        )
    };
    let old = spawn(Some(ObjectId(1)));
    let newest = spawn(Some(ObjectId(1)));
    let stale = spawn(Some(ObjectId(2)));
    let free = spawn(None);
    reg.clear_frame_events_core(&mut ());
    let mut salvo: Vec<_> = (3..1027)
        .map(|i| (ObjectId(i), shooter, Vec3::X, "Jet".to_owned()))
        .collect();
    salvo.extend([
        (ObjectId(1), shooter, Vec3::Y, "Jet".into()),
        (ObjectId(3), shooter, Vec3::ZERO, "None".into()),
        (ObjectId(4), shooter, Vec3::Z, "Smoke".into()),
    ]);
    reg.sync_projectile_exhausts_core(9, &salvo, &mut ());
    let trails = &reg.active_systems;
    assert_eq!(trails.len(), 1025);
    assert!(trails.contains_key(&free));
    assert!(!trails.contains_key(&old));
    assert!(!trails.contains_key(&stale));
    assert_eq!(trails[&newest].position, Vec3::Y);
    assert_eq!(trails.last_key_value().unwrap().1.template_name, "Smoke");
    assert_eq!(reg.spawned_this_frame().len(), 1025);
}

#[test]
fn projectile_exhaust_reuses_one_named_system_and_stops_with_projectile() {
    let mut reg = CombatParticleRegistry::new();
    let projectile = ObjectId(700);
    let shooter = ObjectId(42);
    let first_position = Vec3::new(4.0, 2.0, 8.0);

    reg.sync_projectile_exhausts_core(
        10,
        &[(
            projectile,
            shooter,
            first_position,
            "TowMissileExhaust".to_string(),
        )],
        &mut (),
    );
    let exhaust = reg
        .systems_of_kind(CombatParticleKind::ProjectileExhaust)
        .pop()
        .expect("one live projectile exhaust");
    let exhaust_id = exhaust.id;
    assert_eq!(exhaust.template_name, "TowMissileExhaust");
    assert!(exhaust.fx_list_name.is_empty());
    assert_eq!(reg.spawned_this_frame(), &[exhaust_id]);

    let moved_position = Vec3::new(12.0, 3.0, 20.0);
    reg.clear_frame_events_core(&mut ());
    reg.sync_projectile_exhausts_core(
        11,
        &[(
            projectile,
            shooter,
            moved_position,
            "TowMissileExhaust".to_string(),
        )],
        &mut (),
    );
    let exhausts = reg.systems_of_kind(CombatParticleKind::ProjectileExhaust);
    assert_eq!(
        exhausts.len(),
        1,
        "one C++-style attached exhaust per missile"
    );
    assert_eq!(
        exhausts[0].id, exhaust_id,
        "trail keeps its identity while flying"
    );
    assert_eq!(exhausts[0].position, moved_position);
    assert_eq!(
        reg.spawned_this_frame(),
        &[] as &[u32],
        "a position update must not create another particle system"
    );

    let no_projectiles: [(ObjectId, ObjectId, Vec3, String); 0] = [];
    reg.sync_projectile_exhausts_core(12, &no_projectiles, &mut ());
    assert!(
        !reg.get(exhaust_id).expect("retained history entry").active,
        "trail is destroyed when the projectile impacts or expires"
    );
    assert!(
        reg.systems_of_kind(CombatParticleKind::ProjectileExhaust)
            .is_empty()
    );

    reg.sync_projectile_exhausts_core(
        13,
        &[(ObjectId(701), shooter, Vec3::ZERO, "None".to_string())],
        &mut (),
    );
    assert_eq!(
        reg.systems_of_kind(CombatParticleKind::ProjectileExhaust)
            .len(),
        0,
        "the C++ ParticleSystem `None` sentinel must not become a live trail"
    );
}

#[test]
fn particle_sys_bone_sits_on_local_offset_not_origin() {
    let mut reg = CombatParticleRegistry::new();
    let owner = ObjectId(21);
    let origin = Vec3::new(10.0, 0.0, 4.0);
    let local = Vec3::new(3.0, 2.0, 1.0);
    let id = reg
        .attach_named_to_object_local_core(
            owner,
            origin,
            0.0,
            local,
            1,
            "DieselSmoke",
            CombatParticleKind::ParticleSysBone,
            None,
            &mut (),
        )
        .expect("bone system");
    let entry = reg.get(id).expect("entry");
    assert!((entry.attach_offset - local).length() < 0.01);
    assert!((entry.position - (origin + local)).length() < 0.01);
    assert!((entry.position - origin).length() > 0.5);
}

#[test]
fn burst_cleanup_tracks_live_owners_restore_and_reassignment() {
    use CombatParticleKind::*;
    let mut reg = CombatParticleRegistry::new();
    let (a, b) = (ObjectId(1), ObjectId(2));
    let fire = reg.spawn(BodyFire, Vec3::ZERO, 1, Some(a), None);
    let trail = reg.spawn(ProjectileExhaust, Vec3::ZERO, 1, Some(b), Some(a));
    let other = reg.spawn(DisableFx, Vec3::ZERO, 1, Some(b), None);
    assert_eq!(reg.attached_ids(a, |_| true), [fire, trail]);
    let smoke = reg.spawn(BodySmoke, Vec3::ZERO, 1, Some(a), None);
    assert_eq!(reg.attached_ids(a, |_| true), [fire, trail, smoke]);
    reg.retire_system(trail).unwrap();
    assert_eq!(reg.attached_ids(a, |_| true), [fire, smoke]);
    reg.get_active_mut(smoke).unwrap().source_object = Some(b);
    assert_eq!(reg.attached_ids(b, |_| true), [other, smoke]);
    let mut saved = reg.systems_snapshot();
    saved.reverse();
    reg.restore_core(reg.next_id(), saved).unwrap();
    assert_eq!(reg.attached_ids(b, |_| true), [other, smoke]);
    reg.destroy_attached_to_object_core(b, &mut ());
    assert_eq!(reg.active_count(), 1);
    assert_eq!(reg.attached_ids(a, |_| true), [fire]);
    assert!(reg.attached_ids(b, |_| true).is_empty());
}

#[test]
fn attached_fire_follows_parent_times_local_yaw() {
    use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
    let mut reg = CombatParticleRegistry::new();
    let mut rules = BodyAutoParticleRules::default();
    rules.fire_small_prefix = "FIRESMALL".into();
    rules.fire_small_system = "FireSmall".into();
    rules.fire_small_max = 1;
    reg.admit_body_auto_particle_baseline(rules);
    let owner = ObjectId(3);
    let origin = Vec3::new(0.0, 0.0, 0.0);
    let fire_bone = Vec3::new(5.0, 2.0, 0.0);
    reg.replace_body_auto_particles_with_bones_core(
        owner,
        origin,
        1,
        false,
        &[("FIRESMALL".to_string(), vec![fire_bone])],
        &mut (),
        &mut Default::default(),
    );
    let yaw = std::f32::consts::FRAC_PI_2;
    reg.follow_attached_body_particles(owner, origin, yaw);
    let fire = reg
        .systems_of_kind(CombatParticleKind::BodyFire)
        .into_iter()
        .next()
        .expect("fire");
    let expected = rotate_yaw_host(origin, yaw, fire_bone);
    assert!(
        (fire.position - expected).length() < 0.01,
        "fire must rotate with hull, got {:?} expected {:?}",
        fire.position,
        expected
    );
    assert!(
        (fire.position - fire_bone).length() > 0.5,
        "world translation follow would stay at {:?}",
        fire_bone
    );
}

#[test]
fn archived_attachment_retains_exact_coordinates_and_authored_bone() {
    let owner = ObjectId(77);
    let mut registry = CombatParticleRegistry::new();
    let id = registry.spawn(
        CombatParticleKind::ParticleSysBone,
        Vec3::new(91.0, 92.0, 93.0),
        7,
        Some(owner),
        None,
    );
    let attachment = CombatParticleAttachment {
        owner,
        local_offset: Vec3::new(2.5, -3.25, -0.0),
        lifetime: Some(45),
        local_z_rotation: 0.75,
        bone_name: Some("SMOKE01".to_owned()),
    };
    registry.get_active_mut(id).unwrap().attachment = Some(attachment.clone());
    let bytes = generals_save::codec::encode(&registry.snapshot_for_save()).unwrap();
    let saved: CombatParticleRegistrySnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    saved.validate().unwrap();

    let mut receiver = CombatParticleRegistry::new();
    receiver.restore_core(saved.next_id, saved.systems).unwrap();
    let restored = receiver
        .get_active(id)
        .unwrap()
        .attachment
        .as_ref()
        .unwrap();
    assert_eq!(restored, &attachment);
    assert_eq!(restored.local_offset.z.to_bits(), (-0.0f32).to_bits());

    registry.retire_system(id).unwrap();
    assert!(registry.get(id).unwrap().attachment.is_some());
    let retired = registry.snapshot_for_save();
    retired.validate().unwrap();
    assert!(retired.systems[0].attachment.is_none());
}

#[test]
fn active_system_iteration_and_expiry_sweep_follow_id_order() {
    struct RecordingSink(Vec<u32>);

    impl CombatParticleReceiptSink for RecordingSink {
        fn has_receipt(&mut self, id: u32) -> bool {
            self.0.push(id);
            false
        }

        fn stamp_receipt(&mut self, _entry: &CombatParticleSystemEntry) -> Option<u32> {
            None
        }

        fn retire_receipt(&mut self, _id: u32) -> bool {
            true
        }

        fn remove_receipt(&mut self, _id: u32) {}

        fn update_receipt_position(&mut self, _id: u32, _position: Vec3) {}
    }

    let mut source = CombatParticleRegistry::new();
    let ids: Vec<u32> = (0..5)
        .map(|_| {
            source.spawn(
                CombatParticleKind::DeathExplosion,
                Vec3::ZERO,
                0,
                None,
                None,
            )
        })
        .collect();
    let snap = source.systems_snapshot();
    let scrambled = [
        snap[4].clone(),
        snap[1].clone(),
        snap[3].clone(),
        snap[0].clone(),
        snap[2].clone(),
    ];

    let mut reg = CombatParticleRegistry::new();
    reg.restore_core(source.next_id(), scrambled).unwrap();
    assert_eq!(
        reg.active_systems()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        reg.systems_of_kind(CombatParticleKind::DeathExplosion)
            .into_iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        reg.active_system_entries_mut()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        ids
    );

    let mut sink = RecordingSink(Vec::new());
    reg.sweep_expired_systems_core(100, &mut sink);
    // `has_receipt` runs in ascending ID order during both expiry scan (line 403)
    // and retire confirmation (line 1311).
    let expected_calls = [ids.as_slice(), ids.as_slice()].concat();
    assert_eq!(sink.0, expected_calls);
    assert_eq!(reg.active_count(), 0);
}
