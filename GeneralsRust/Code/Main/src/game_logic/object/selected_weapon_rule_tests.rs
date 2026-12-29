//! Exact immutable receiving rows, including authoritative false/zero values.
use super::*;
use generals_sim::weapon::WeaponDefinition as WeaponTemplate;
use generals_sim::weapon::{WeaponAntiMask, WeaponReloadType};
fn owner(rule: &WeaponTemplate) -> Object {
    let mut template = ThingTemplate::new("ReceivingSelectedRuleOwner");
    template.add_kind_of(KindOf::Infantry);
    template.bind_native_weapon_row([Some(rule), None, None]);
    let mut object = Object::new(template, ObjectId(99001), Team::USA);
    object.armament.weapon = Some(ThingTemplate::weapon_from_template_at(rule, 0).unwrap());
    object
}
fn row() -> WeaponTemplate {
    let mut rule = WeaponTemplate::new("SameReceivingWeapon".into());
    rule.attack_range = 100.0;
    rule.clip_size = 3;
    rule.min_delay_between_shots = 0;
    rule.max_delay_between_shots = 0;
    rule
}

#[test]
fn effective_catalog_controls_target_preview_with_peer_services_active() {
    use crate::game_logic::{AbleToAttackType, CanAttackResult, GameLogic};

    const SOURCE: ObjectId = ObjectId(99011);
    const TARGET: ObjectId = ObjectId(99012);
    let make_world = |definition: WeaponTemplate| {
        let mut world = GameLogic::new();
        world.admit_weapon_content_snapshot(vec![(definition.name.clone(), definition)], &[])
            .unwrap();
        let mut template = ThingTemplate::new("WeaponCatalogPreviewOwner");
        template.add_kind_of(KindOf::Vehicle);
        template.set_primary_weapon_name("sAmErEcEiViNgWeApOn");
        let mut source = Object::new(template, SOURCE, Team::USA);
        source.armament.weapon = Some(Weapon {
            damage: 25.0,
            range: 200.0,
            can_target_ground: true,
            ..Default::default()
        });
        assert!(source.borrow_selected_native_weapon_rule(0).is_none());
        world.objects.insert(SOURCE, source);
        let mut template = ThingTemplate::new("WeaponCatalogPreviewVictim");
        template.add_kind_of(KindOf::Infantry);
        template.add_kind_of(KindOf::Attackable);
        let mut target = Object::new(template, TARGET, Team::GLA);
        target.set_position(glam::Vec3::new(50.0, 40.0, 0.0));
        world.objects.insert(TARGET, target);
        world
    };

    let mut allows = row();
    allows.primary_damage = 25.0;
    allows.anti_mask = WeaponAntiMask::new(WeaponAntiMask::GROUND);
    let mut no_ground = allows.clone();
    no_ground.anti_mask = WeaponAntiMask::new(0);
    let mut low_pitch = allows.clone();
    low_pitch.max_target_pitch = 0.1;
    let mut no_damage = allows.clone();
    no_damage.primary_damage = 0.0;

    let first = make_world(allows);
    let peer = make_world(no_ground);
    let low_pitch = make_world(low_pitch);
    let no_damage = make_world(no_damage);
    let query = |world: &GameLogic| {
        world.get_able_to_use_weapon_against_target(
            SOURCE, Some(TARGET), None, AbleToAttackType::NewTarget,
        )
    };
    peer.with_own_services(|| {
        assert_eq!(query(&first), CanAttackResult::Possible);
        assert_ne!(query(&peer), CanAttackResult::Possible, "catalog anti-mask blocks the ground target");
        assert_ne!(query(&low_pitch), CanAttackResult::Possible, "catalog pitch rejects the loft");
        assert_ne!(query(&no_damage), CanAttackResult::Possible, "catalog damage stays zero");
        assert_eq!(query(&first), CanAttackResult::Possible);
    });
}

#[test]
fn same_name_receiving_rows_keep_authoritative_zero_false_and_opposing_eligibility() {
    let mut first = row();
    first.primary_damage = 0.0;
    first.anti_mask = WeaponAntiMask::new(0);
    first.aim_delta = 0.0;
    first.is_shows_ammo_pips = false;
    first.capable_of_following_waypoint = false;
    let mut second = first.clone();
    second.primary_damage = 25.0;
    second.anti_mask = WeaponAntiMask::new(WeaponAntiMask::GROUND);
    second.aim_delta = 1.0;
    second.is_shows_ammo_pips = true;
    second.capable_of_following_waypoint = true;
    let a = owner(&first);
    let b = owner(&second);
    let mut target_template = ThingTemplate::new("ReceivingSelectedRuleTarget");
    target_template.add_kind_of(KindOf::Infantry);
    let target = Object::new(target_template, ObjectId(99002), Team::China);
    assert!(!a.weapon_allows_target_anti_mask(
        a.armament.weapon.as_ref().unwrap(),
        Some(0),
        WeaponAntiMask::GROUND
    ));
    assert!(b.weapon_allows_target_anti_mask(
        b.armament.weapon.as_ref().unwrap(),
        Some(0),
        WeaponAntiMask::GROUND
    ));
    assert_eq!(a.aim_delta_for_slot(0), 0.0);
    assert_eq!(b.aim_delta_for_slot(0), 1.0);
    assert_eq!(a.get_ammo_pip_showing_info(), None);
    assert_eq!(b.get_ammo_pip_showing_info(), Some((3, 3)));
    assert_eq!(a.find_waypoint_following_capable_weapon_slot(), None);
    assert_eq!(b.find_waypoint_following_capable_weapon_slot(), Some(0));
    assert_eq!(a.estimated_slot_damage_vs(0, &target), 0.0);
    assert_eq!(b.estimated_slot_damage_vs(0, &target), 25.0);
    // Mutating the caller's draft after admission cannot change either world.
    first.primary_damage = 500.0;
    first.aim_delta = 2.0;
    assert_eq!(a.estimated_slot_damage_vs(0, &target), 0.0);
    assert_eq!(b.aim_delta_for_slot(0), 1.0);
}
#[test]
fn receiving_reload_policy_and_idle_deadline_do_not_adopt_same_name_peer() {
    let mut manual = row();
    manual.reload_type = WeaponReloadType::NoReload;
    manual.auto_reload_when_idle_frames = 0;
    let mut auto = manual.clone();
    auto.reload_type = WeaponReloadType::AutoReload;
    auto.clip_reload_time = 9;
    auto.auto_reload_when_idle_frames = 7;
    let mut a = owner(&manual);
    let mut b = owner(&auto);
    for object in [&mut a, &mut b] {
        let weapon = object.armament.weapon.as_mut().unwrap();
        weapon.ammo = Some(0);
        weapon.last_fire_time = 0.0;
        weapon.reloading_clip = true;
    }
    assert!(!a.selected_slot_has_ammo_for_shot(0, a.armament.weapon.as_ref().unwrap()));
    assert!(b.selected_slot_has_ammo_for_shot(0, b.armament.weapon.as_ref().unwrap()));
    assert!(!a.complete_elapsed_auto_reload_clips(1.0));
    assert_eq!(a.armament.weapon.as_ref().unwrap().ammo, Some(0));
    assert!(b.complete_elapsed_auto_reload_clips(1.0));
    assert_eq!(b.armament.weapon.as_ref().unwrap().ammo, Some(3));
    a.stamp_auto_reload_when_idle_from_slot(0, 100);
    b.armament.weapon.as_mut().unwrap().ammo = Some(2);
    b.stamp_auto_reload_when_idle_from_slot(0, 100);
    assert_eq!(a.armament.discharge.frame_to_force_reload, 0);
    assert_eq!(b.armament.discharge.frame_to_force_reload, 107);
}
#[test]
fn selected_pitch_limits_override_same_name_contact_inference() {
    let mut constrained = row();
    constrained.name = "RangerMachineGun".into();
    constrained.min_target_pitch = 0.0;
    constrained.max_target_pitch = 0.0;
    let mut open = constrained.clone();
    open.min_target_pitch = -std::f32::consts::FRAC_PI_2;
    open.max_target_pitch = std::f32::consts::FRAC_PI_2;
    let a = owner(&constrained);
    let b = owner(&open);
    let mut target = Object::new(
        ThingTemplate::new("PitchOwnerTarget"),
        ObjectId(99002),
        Team::China,
    );
    target.set_position(Vec3::new(10.0, 100.0, 0.0));
    assert!(!a.is_slot_within_target_pitch(0, &target));
    assert!(b.is_slot_within_target_pitch(0, &target));
}

#[test]
fn factory_binds_firing_tracker_from_each_receiving_catalog() {
    use crate::game_logic::GameLogic;

    fn world(rule: WeaponTemplate, include: bool) -> GameLogic {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("TrackerCatalogOwner");
        template.weapons.primary_weapon_name = Some(rule.name.clone());
        world.definitions.templates.insert(template.name.clone(), template);
        let rules = if include {
            vec![(rule.name.clone(), rule)]
        } else {
            Vec::new()
        };
        world.admit_receiving_weapon_snapshot(rules).unwrap();
        world
    }

    let mut first = row();
    first.continuous_fire_one_shots_needed = 2;
    first.continuous_fire_two_shots_needed = 5;
    first.continuous_fire_coast_frames = 12;
    first.auto_reload_when_idle_frames = 25;
    let mut second = first.clone();
    second.continuous_fire_one_shots_needed = 3;
    second.continuous_fire_two_shots_needed = i32::MAX;
    second.continuous_fire_coast_frames = 0;
    second.auto_reload_when_idle_frames = 19;

    let mut a = world(first, true);
    let mut b = world(second.clone(), true);
    let mut missing = world(second, false);
    let spawn = |world: &mut GameLogic| {
        world
            .create_object("TrackerCatalogOwner", Team::USA, Vec3::ZERO)
            .unwrap()
    };
    let a_id = spawn(&mut a);
    let b_id = spawn(&mut b);
    let missing_id = spawn(&mut missing);
    assert_eq!(a_id, b_id);
    assert_eq!(a_id, missing_id);

    for (world, id, expected) in [
        (&a, a_id, (2, 5, 12, 25)),
        (&b, b_id, (3, u32::MAX, 0, 19)),
        (&missing, missing_id, (u32::MAX, u32::MAX, 0, 0)),
    ] {
        let object = world.host_object(id).unwrap();
        assert_eq!(
            (
                object.armament.discharge.continuous_fire_one_shots,
                object.armament.discharge.continuous_fire_two_shots,
                object.armament.discharge.continuous_fire_coast_frames,
                object.armament.discharge.auto_reload_when_idle_frames,
            ),
            expected,
        );
    }
    assert!(missing.host_object(missing_id).unwrap().armament.weapon.is_none());
}
