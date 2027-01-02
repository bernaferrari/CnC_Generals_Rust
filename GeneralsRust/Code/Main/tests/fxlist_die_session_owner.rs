use game_engine::common::common_services::CommonServicesScope;
use generals_main::assets::ini_template_loader::register_weapons_from_ini_text;
use generals_main::game_logic::{GameLogic, Player, Team};
use glam::Vec3;

#[test]
fn missing_session_death_fx_does_not_play_a_foreign_global_sound() {
    let _services = CommonServicesScope::new();
    // Offer a same-named Sound list through the GameClient store accessor.
    // C++ FXListDie.cpp:41-70 only invokes its authored list; an absent
    // receiving list must never synthesize a sound from any other catalog.
    // The explicit-catalog migration removed the ambient global store: a
    // foreign catalog now only exists when a test constructs one locally.
    // Keep it alive but never wire it into the receiving world - the death
    // FX path must not consult foreign catalogs either way.
    let mut foreign_catalog = game_engine::common::ini::ini_fx_list::FXListStore::new();
    foreign_catalog
        .apply_source("FXList FX_ForeignDieSession\n Sound\n Name = ForeignDieSound\n End\nEnd\n")
        .expect("foreign global FX list");

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Attacker", true));
    world.add_player(Player::new(1, Team::China, "Victim", false));
    world.admit_object_ini_sources([("FXDieOwner.ini".into(),
        "Object FXDieOwner\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = FXListDie DieFx\n DeathFX = FX_ForeignDieSession\n End\nEnd\n\nObject FXDieAttacker\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n WeaponSet\n Conditions = None\n Weapon = PRIMARY FXDieLethalShot\n End\nEnd\n".into(),
    )]).unwrap();
    const LETHAL_SHOT: &str = "FXDieLethalShot";
    gamelogic::initialize_weapon_store().unwrap();
    assert_eq!(
        register_weapons_from_ini_text(
            "Weapon FXDieLethalShot\n PrimaryDamage = 200\n AttackRange = 100\n DamageType = EXPLOSION\n AntiGround = Yes\n WeaponSpeed = 999999\n ProjectileObject = NONE\nEnd\n",
        ),
        1
    );
    let weapon = gamelogic::weapon::with_weapon_store(|store| {
        store.find_weapon_template(LETHAL_SHOT).unwrap().shared_definition().as_ref().clone()
    })
    .unwrap();
    world
        .admit_receiving_weapon_snapshot(vec![(LETHAL_SHOT.into(), weapon)])
        .unwrap();
    let source = world
        .create_object_for_player("FXDieAttacker", 0, Vec3::ZERO)
        .unwrap();
    let victim = world
        .create_object_for_player("FXDieOwner", 1, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let shot = world.attack_fire_weapon_update(source, victim, 1.0);
    let object = world
        .host_object(victim)
        .expect("onDie retains the victim until cleanup");
    assert!(
        !object.is_alive(),
        "the actual lethal shot must reach the victim, got {shot:?}"
    );
    assert!(
        object
            .life.death_effects.pending_transition_damage_fx
            .iter()
            .all(|event| event.audio_name.as_deref() != Some("ForeignDieSound"))
    );
    assert!(
        world
            .queued_audio_events
            .iter()
            .all(|event| event.event_type != "ForeignDieSound")
    );
}
