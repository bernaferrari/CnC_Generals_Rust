//! Ordinary production-library regression for queued projectileless Direct hits.
//! Real AttackObject admission, Weapon/DamageFX parsers, due frames, XP and FX.
#[path = "common/queued_shot.rs"]
mod queued_shot;
use generals_main::game_logic::{KindOf, ThingTemplate, VeterancyLevel};
use glam::Vec3;
use queued_shot::{FINITE_SHOT_DUE_FRAME, Fixture, WIND_UP_MS};

fn fixture(
    label: &str,
    health: f32,
    sink: bool,
    speed: u32,
    count: usize,
    threshold: f32,
) -> Fixture {
    let rule = format!("LibraryQueuedDirect{label}Weapon");
    let rows = format!("LibraryQueuedDirect{label}Rows");
    // The target is 10 units away. Use a close-range strike so enhanced
    // rifle spread cannot change the exact damage and promotion thresholds.
    let weapon_source = format!(
        r#"
Weapon {rule}
 PrimaryDamage = 100
 PrimaryDamageRadius = 0
 AttackRange = 12
 DamageType = SMALL_ARMS
 RadiusDamageAffects = ENEMIES NEUTRALS
 ProjectileObject = NONE
 WeaponSpeed = {speed}
 DelayBetweenShots = 1000
 ClipSize = 8
 ClipReloadTime = 1000
 PreAttackDelay = {WIND_UP_MS}
 AntiGround = Yes
End
"#
    );
    let (mut world, fx) = queued_shot::setup(label, &rows, &weapon_source, 0.0);
    let make = |name: &str, hp: f32, xp: f32| {
        let mut t = ThingTemplate::new(name);
        t.set_health(hp)
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_primary_weapon_none();
        t.veterancy.is_trainable = true;
        t.veterancy.veterancy_xp_thresholds = [threshold, 100.0, 1000.0];
        t.veterancy.experience_values = [xp; 4];
        t.geometry.geometry_info.authored = true;
        t
    };
    let mut shooter = make("QueuedSource", 500.0, 0.0);
    shooter.set_primary_weapon_name(&rule);
    let mut target = make("QueuedVictim", health, 10.0);
    target
        .body.armor_sets
        .push(generals_main::game_logic::HostArmorSet {
            conditions: 0,
            armor: None,
            damage_fx: Some(rows.clone()),
        });
    for t in [shooter, target, make("QueuedSink", 500.0, 0.0)] {
        world.definitions.templates.insert(t.name.clone(), t);
    }
    let shooters: Vec<_> = (0..count)
        .map(|_| {
            world
                .create_object_for_player("QueuedSource", 0, Vec3::ZERO)
                .unwrap()
        })
        .collect();
    let victim = world
        .create_object_for_player("QueuedVictim", 1, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let sink = sink.then(|| {
        world
            .create_object_for_player("QueuedSink", 0, Vec3::new(-100.0, 0.0, 0.0))
            .unwrap()
    });
    for source in &shooters {
        if let Some(sink) = sink {
            world
                .host_object_mut(*source)
                .unwrap()
                .set_experience_sink(Some(sink));
        }
        assert!(world.host_objects()[source].is_trainable());
        assert_eq!(world.host_objects()[source].owner_player_id, Some(0));
        assert_eq!(world.host_objects()[source].veterancy.experience.current, 0.0);
        assert_eq!(
            world.host_objects()[source].veterancy.experience.level,
            VeterancyLevel::Rookie
        );
        assert_eq!(
            world.host_objects()[source]
                .armament.weapon
                .as_ref()
                .unwrap()
                .splash_radius,
            0.0
        );
        assert_eq!(
            world.get_able_to_attack_specific_object(
                *source,
                victim,
                generals_main::game_logic::AbleToAttackType::NewTarget,
                true
            ),
            generals_main::game_logic::CanAttackResult::Possible
        );
    }
    assert_eq!(world.host_objects()[&victim].owner_player_id, Some(1));
    assert_eq!(world.host_objects()[&victim].kill_experience_value(), 10.0);
    assert_eq!(
        world.player_relationship(0, 1),
        game_engine::common::game_common::Relationship::Enemies
    );
    Fixture {
        world,
        shooters,
        victim,
        intended: victim,
        sink,
        rows,
        fx,
    }
    .queue()
}

fn instant(label: &str, health: f32, sink: bool) {
    let mut f = fixture(label, health, sink, 30000000, 1, 10.0);
    f.accept();
    let lethal = health <= 100.0;
    if lethal {
        assert!(!f.world.host_objects().lookup(&f.victim).is_some());
    } else {
        let v = &f.world.host_objects()[&f.victim];
        assert_eq!(v.active_body_ledger.health.current, health - 100.0);
        assert_eq!(v.active_body_ledger.last_damage_timestamp, Some(100));
        assert_eq!(v.active_body_ledger.next_damage_fx_time, 103);
    }
    let xp = if lethal && !sink { 10.0 } else { 0.0 };
    assert_eq!(f.xp(), xp);
    assert_eq!(
        f.world.host_objects()[&f.shooters[0]].veterancy.experience.level,
        if xp > 0.0 {
            VeterancyLevel::Veteran
        } else {
            VeterancyLevel::Rookie
        }
    );
    if let Some(sink) = f.sink {
        assert_eq!(
            f.world.host_objects()[&sink].veterancy.experience.current,
            if lethal { 10.0 } else { 0.0 }
        );
    }
    f.expect_fx(
        if xp > 0.0 { "Veteran" } else { "Regular" },
        Some(f.shooters[0]),
    );
    f.no_repeat();
}
#[test]
fn ordinary_library_queued_direct_lethal_completes_before_fx() {
    instant("Lethal", 100.0, false);
}
#[test]
fn ordinary_library_queued_direct_nonlethal() {
    instant("Nonlethal", 150.0, false);
}
#[test]
fn ordinary_library_queued_direct_sink_keeps_source_rookie_fx() {
    instant("Sink", 100.0, true);
}
fn delayed(label: &str, remove_source: bool) {
    let mut f = fixture(label, 100.0, false, 30, 1, 10.0);
    let source = f.shooters[0];
    if remove_source {
        // Setup-only promotion: explicit local audio, no receiving UI admission.
        let mut audio = generals_main::game_logic::SessionAudio::default();
        f.world.host_object_mut(source).unwrap().gain_experience(
            10.0,
            &mut generals_main::game_logic::ObjectAudio::queue(&mut audio),
            &mut generals_main::game_logic::VeterancyFeedback::standalone(),
        );
        assert_eq!(
            f.world.host_objects()[&source].veterancy.experience.level,
            VeterancyLevel::Veteran
        );
    }
    f.accept();
    if remove_source {
        f.world.destroy_object(source).unwrap();
        f.world.update();
        assert!(!f.world.host_objects().lookup(&source).is_some());
    }
    while f.world.get_current_frame() <= FINITE_SHOT_DUE_FRAME {
        let frame = f.world.get_current_frame();
        assert_eq!(
            f.world.host_objects()[&f.victim].active_body_ledger.health.current,
            100.0,
            "health before updating due frame {FINITE_SHOT_DUE_FRAME}"
        );
        assert_eq!(f.xp(), 0.0);
        assert!(f.take_fx().is_empty());
        f.world.update();
        if frame < FINITE_SHOT_DUE_FRAME {
            assert!(f.world.host_objects().lookup(&f.victim).is_some());
        }
    }
    assert!(!f.world.host_objects().lookup(&f.victim).is_some());
    assert_eq!(f.xp(), if remove_source { 0.0 } else { 10.0 });
    f.expect_fx(
        if remove_source { "Regular" } else { "Veteran" },
        (!remove_source).then_some(source),
    );
    f.no_repeat();
}
#[test]
fn ordinary_library_queued_direct_finite_speed_due_frame() {
    delayed("Delayed", false);
}
#[test]
fn ordinary_library_queued_direct_missing_source_at_arrival() {
    delayed("MissingSource", true);
}
#[test]
fn ordinary_library_queued_direct_two_accepted_hits_credit_once() {
    // CPP Weapon.cpp998-1075 completes sub-frame hits synchronously. A real
    // finite flight lets both sources accept while the intended target lives.
    let mut f = fixture("TwoHits", 100.0, false, 30, 2, 10.0);
    f.accept();
    while f.world.get_current_frame() <= FINITE_SHOT_DUE_FRAME {
        let frame = f.world.get_current_frame();
        assert_eq!(f.world.host_objects()[&f.victim].active_body_ledger.health.current, 100.0);
        assert_eq!(f.xp(), 0.0);
        assert!(f.take_fx().is_empty());
        f.world.update();
        if frame < FINITE_SHOT_DUE_FRAME {
            assert!(f.world.host_objects().lookup(&f.victim).is_some());
        }
    }
    assert!(!f.world.host_objects().lookup(&f.victim).is_some());
    assert_eq!(f.xp(), 10.0);
    let killer = *f
        .shooters
        .iter()
        .find(|id| f.world.host_objects()[id].veterancy.experience.current == 10.0)
        .unwrap();
    f.expect_fx("Veteran", Some(killer));
    f.no_repeat();
}
#[test]
fn ordinary_library_queued_direct_interleaved_worlds() {
    let mut a = fixture("WorldA", 100.0, false, 30, 1, 10.0);
    a.accept();
    let mut b = fixture("WorldB", 100.0, false, 30, 1, 50.0);
    assert_eq!(a.shooters, b.shooters);
    assert_eq!(a.victim, b.victim);
    assert_eq!(
        a.world.host_objects()[&a.victim].active_body_ledger.health.current,
        100.0,
        "constructing B must not change A"
    );
    b.accept();
    for _ in 101..FINITE_SHOT_DUE_FRAME {
        a.world.update();
        b.world.update();
        assert_eq!(a.xp(), 0.0);
        assert_eq!(b.xp(), 0.0);
        assert!(a.take_fx().is_empty());
        assert!(b.take_fx().is_empty());
    }
    a.world.update();
    assert_eq!(a.xp(), 10.0);
    assert_eq!(b.xp(), 0.0);
    assert_eq!(b.world.host_objects()[&b.victim].active_body_ledger.health.current, 100.0);
    a.expect_fx("Veteran", Some(a.shooters[0]));
    assert!(b.take_fx().is_empty());
    b.world.update();
    assert_eq!(b.xp(), 10.0);
    assert_eq!(
        a.world.host_objects()[&a.shooters[0]].veterancy.experience.level,
        VeterancyLevel::Veteran
    );
    assert_eq!(
        b.world.host_objects()[&b.shooters[0]].veterancy.experience.level,
        VeterancyLevel::Rookie
    );
    b.expect_fx("Regular", Some(b.shooters[0]));
    assert!(a.take_fx().is_empty());
    a.no_repeat();
    assert!(b.take_fx().is_empty());
    b.no_repeat();
    assert!(a.take_fx().is_empty());
}
