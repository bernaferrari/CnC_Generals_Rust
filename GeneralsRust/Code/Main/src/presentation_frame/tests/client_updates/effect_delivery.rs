use super::*;

#[test]
fn presentation_feeds_control_bar_radar_and_queues() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "RadarP", true));
    let mut t = ThingTemplate::new("RadarVan");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("RadarVan".into(), t);
    let id = logic
        .create_object("RadarVan", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("unit");
    if let Some(p) = logic.get_player_mut(0) {
        p.is_alive = true;
        p.selected_objects = vec![id];
        p.radar_count = 3;
        p.radar_disabled = false;
        p.queued_upgrades
            .insert("Upgrade_AmericaAdvancedTraining".into());
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.abilities.powers.special_power_ready = true;
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.local.radar_count, 3);
    assert!(
        frame
            .local.queued_upgrades
            .iter()
            .any(|u| u.contains("AdvancedTraining"))
    );
}

#[test]
fn presentation_feeds_control_bar_sciences() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "SciP", true));
    let mut t = ThingTemplate::new("SciUnit");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("SciUnit".into(), t);
    let id = logic
        .create_object("SciUnit", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("unit");
    if let Some(p) = logic.get_player_mut(0) {
        p.is_alive = true;
        p.selected_objects = vec![id];
        p.unlocked_sciences.insert("SCIENCE_RedGuards".into());
        p.unlocked_sciences.insert("SCIENCE_PaladinTank".into());
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .local.unlocked_sciences
            .iter()
            .any(|s| s == "SCIENCE_RedGuards")
    );
    assert!(frame.local_has_science("SCIENCE_PaladinTank"));
    // Without an authored PurchaseScienceCommandSet no button is made up from
    // the unlocked sciences (ControlBar.cpp:143 populatePurchaseScience).
    assert!(frame.commands.purchase_science.iter().flatten().all(|b| b.command_name.is_empty()));
}

#[test]
fn presentation_feeds_control_bar_garrison_inventory() {
    use crate::game_logic::{
        Player, Team,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // C++ ControlBar.cpp:1716-1778 — non-local selection is CB_CONTEXT_NONE
    // except beacons / neutral garrison peek; the local player owns this bunker.
    // The bunker is garrisonable because it authors a GarrisonContain module
    // (ControlBar.cpp:1850-1865 reads getContain()->isGarrisonable()).
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("GarrisonBunker")
                .kind_of("STRUCTURE SELECTABLE")
                .health(800.0)
                .module("Behavior = GarrisonContain FixtureGarrison\n ContainMax = 5\nEnd"),
            crate::fixture_content::FixtureObject::new("GarrisonRanger")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0),
        ],
        &[],
        // CommandButton.ini rows the StructureInventory context resolves
        // (ControlBar.cpp populateStructureInventory findCommandButton).
        "CommandButton Command_StructureExit\n Command = EXIT_CONTAINER\nEnd\nCommandButton Command_Evacuate\n Command = EVACUATE\nEnd\nCommandButton Command_Stop\n Command = STOP\nEnd\n",
    );
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let bunker = logic
        .create_object("GarrisonBunker", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");
    let ranger = logic
        .create_object("GarrisonRanger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(bunker) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.status.selected = true;
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units.push(ranger);
        o.work.building_data = Some(Box::new(bd));
    }
    logic.host_object_mut(ranger).unwrap().display.appearance.drawable_hidden = true;
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![bunker];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let buttons = frame.unit_command_buttons();
    let exit = buttons.iter().find(|b| b.command_name == "Command_StructureExit").unwrap();
    assert_eq!(exit.exit_object_id, Some(ranger.0));
    assert!(buttons.iter().any(|b| b.command_name == "Command_Evacuate" && b.enabled));
}

/// Residual: after combat kill, PresentationFrame exposes particle
/// systems from the host registry (observe path for client / HUD).
#[test]
fn presentation_frame_observes_combat_kill_particle_systems() {
    use crate::game_logic::{CombatParticleKind, Weapon};

    // FxTank is authored startup content (GameEngine.cpp:428-458); its gun is
    // an authored WeaponSet PRIMARY (WeaponSet.cpp), never a bare instance field.
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        // A C++ Object leaves the world only through an authored DieModule
        // (Object::onDie -> InstantDeathBehavior.cpp:150 destroyObject).
        &[crate::fixture_content::FixtureObject::new("FxTank")
            .kind_of("VEHICLE SELECTABLE")
            .health(50.0)
            .instant_death()],
    );

    let attacker = logic
        .create_object("FxTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let victim = logic
        .create_object("FxTank", Team::GLA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("victim");

    {
        let (a, attack_events) = logic
            .host_object_and_attack_events_mut(attacker)
            .expect("attacker");
        // Weapon must be bound before attack_target — can_attack()
        // requires weapon.is_some(); ordering weapon-after-order was a no-op.
        crate::fixture_content::arm_with_stats(
            a,
            Weapon {
                damage: 9999.0,
                range: 100.0,
                reload_time: 0.0,
                last_fire_time: 0.0,
                // Instant-hit residual (0 speed) so one update() can kill.
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                ..Weapon::default()
            },
        );
        a.attack_target(
            victim,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let v = logic.host_object_mut(victim).expect("victim");
        v.active_body_ledger.health.current = 5.0;
        v.active_body_ledger.health.maximum = 5.0;
    }

    // Weapon before attack_target; instant-hit; vehicle SlowDeath
    // defers remove (~1s / 30 frames). Advance until destroy list purges.
    {
        let a = logic.host_object(attacker).expect("attacker pre");
        assert!(a.armament.weapon.is_some(), "weapon bound before attack_target");
        assert!(a.can_attack(), "can_attack requires weapon");
        assert_eq!(a.targeting.target, Some(victim), "attack_target must set target");
    }
    for _ in 0..48 {
        logic.update();
        if logic.host_object(victim).is_none() {
            break;
        }
    }
    // SlowDeath residual may leave 0.01 HP until destroy frame; force purge once done.
    if let Some(v) = logic.host_object(victim) {
        if v.active_body_ledger.health.current <= 0.01 {
            logic.process_destroy_list();
        }
    }
    for _ in 0..8 {
        if logic.host_object(victim).is_none() {
            break;
        }
        logic.update();
        logic.process_destroy_list();
    }

    assert!(
        logic.host_object(victim).is_none()
            || logic
                .host_object(victim)
                .is_some_and(|v| v.status.destroyed || v.active_body_ledger.health.current <= 0.01),
        "victim should be lethal after combat (destroyed or SlowDeath residual)"
    );

    assert!(
        logic.combat_particles().active_count() > 0,
        "host particle registry must hold systems after kill"
    );

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        snap.events
            .iter()
            .any(|e| matches!(e, PresentationEvent::ParticleSystemSpawned { .. })),
        "presentation events should include ParticleSystemSpawned"
    );
    assert!(
        snap.events.iter().any(|e| matches!(
            e,
            PresentationEvent::ObjectDestroyed { id, .. } if *id == victim
        )),
        "presentation events should include ObjectDestroyed for victim"
    );
}

/// Residual: presentation freezes InGameUI floating text + MoneyPickUp Anim2D.
#[test]
fn presentation_frame_freezes_floating_text_and_world_anim() {
    use crate::game_logic::host_money_crate::{HostMoneyCrateRegistry, MONEY_PICKUP_ANIM_TEMPLATE};
    use crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Actual private Anim2D parser admission. The CPU fixture owns the image
    // metadata name that resolves this frame; no global collection is installed.
    let image_names = ["FixtureMoneyPickUpFrame"];
    let definitions = crate::game_logic::presentation_definitions::PresentationDefinitions::from_ordered_sources(
        &[], &[],
        &[("fixture-money-animation.ini", "Animation MoneyPickUp\nNumberImages = 1\nImage = FixtureMoneyPickUpFrame\nAnimationMode = LOOP\nAnimationDelay = 1\nEnd\n".to_string())],
        &|name| image_names.contains(&name),
    ).expect("parsed receiving MoneyPickUp template");
    assert_eq!(
        definitions
            .animation_templates()
            .find(MONEY_PICKUP_ANIM_TEMPLATE)
            .expect("resolved receiving template")
            .get_num_frames(),
        1
    );
    logic
        .admit_presentation_definitions(definitions)
        .expect("inert definition admission");
    let cfg = golden_skirmish_config("FloatPres");
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

    // Empty residual when host has no cash events.
    let empty = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let frame = logic.get_frame();
    let oil_ft = HostAutoDepositFloatingText::new(
        ObjectId(11),
        Vec3::new(1.0, 0.0, 2.0),
        100,
        (200, 200, 200),
        frame,
        false,
    );
    logic.push_auto_deposit_floating_text_for_presentation(oil_ft);

    let anim = HostMoneyCrateRegistry::money_pickup_anim(
        ObjectId(21),
        ObjectId(22),
        Vec3::new(5.0, 0.0, 6.0),
        frame,
    );
    let money_ft = HostMoneyCrateRegistry::money_floating_text(
        ObjectId(21),
        ObjectId(22),
        Vec3::new(5.0, 0.0, 6.0),
        125,
        frame,
    );
    logic.push_money_pickup_presentation(anim, money_ft);

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(snap.effects.floating_texts.len(), 2);
    assert_eq!(snap.effects.world_anims.len(), 1);
    assert_eq!(snap.effects.world_anims[0].template, MONEY_PICKUP_ANIM_TEMPLATE);
    assert!(
        snap.effects.floating_texts
            .iter()
            .any(|t| t.kind == PresentationFloatingTextKind::AutoDeposit && t.amount == 100)
    );
    assert!(
        snap.effects.floating_texts
            .iter()
            .any(|t| t.kind == PresentationFloatingTextKind::MoneyCrate
                && t.amount == 125
                && t.color_rgba == (0, 255, 0, 255))
    );

    // Snapshot stays frozen after host clears residual registries.
    let frozen_count = snap.effects.floating_texts.len();
    let frozen_anims = snap.effects.world_anims.len();
    logic.clear_floating_text_for_presentation();
    assert_eq!(snap.effects.floating_texts.len(), frozen_count);
    assert_eq!(snap.effects.world_anims.len(), frozen_anims);
    let after = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let cash = snap
        .floating_texts()
        .iter()
        .find(|text| text.kind == PresentationFloatingTextKind::MoneyCrate)
        .expect("published money crate caption");
    assert_eq!(cash.text_key, "GUI:AddCash");
    assert_eq!(
        cash.timeout_frame,
        frame + PRESENTATION_FLOATING_TEXT_TIMEOUT_FRAMES
    );
    assert_eq!(cash.vanish_alpha_at(frame), 1.0);
    assert_eq!(cash.vanish_alpha_at(frame + 15), 0.5);
    // The client checks fog and projects with X and Y on the ground.
    #[cfg(feature = "game_client")]
    assert_eq!(cash.native().position[..2], [5.0, 6.0]);
    let anim = &snap.world_anims()[0];
    assert_eq!(anim.z_rise_per_second, 15.0);
    assert_eq!(snap.floating_texts().len(), 2);
    assert_eq!(snap.world_anims().len(), 1);
}
