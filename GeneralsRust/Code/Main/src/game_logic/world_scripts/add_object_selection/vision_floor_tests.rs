use super::*;

/// Retail FactionBuilding.ini VisionRange / ShroudClearingRange pairs the
/// host AI catalog must carry. A blind entry (sight 0) can never register
/// a shroud looker, so with fog-of-war on every AI build dies on
/// LBC_SHROUD and the skirmish economy freezes (live start_game evidence).
#[test]
fn ai_faction_templates_carry_retail_vision() {
    let cases: &[(Team, &[(&str, f32)])] = &[
        (
            Team::USA,
            &[
                ("USA_CommandCenter", 300.0),
                ("AmericaCommandCenter", 300.0),
                ("USA_SupplyCenter", 200.0),
                ("AmericaSupplyCenter", 200.0),
                ("USA_PowerPlant", 200.0),
                ("AmericaPowerPlant", 200.0),
                ("USA_Barracks", 200.0),
                ("AmericaBarracks", 200.0),
                ("USA_WarFactory", 200.0),
                ("AmericaWarFactory", 200.0),
                ("USA_Ranger", 100.0),
                ("AmericaInfantryRanger", 100.0),
                ("USA_Humvee", 150.0),
                ("AmericaVehicleHumvee", 150.0),
                ("AmericaVehicleChinook", 300.0),
            ],
        ),
        (
            Team::China,
            &[
                ("China_CommandCenter", 300.0),
                ("ChinaCommandCenter", 300.0),
                ("China_SupplyCenter", 200.0),
                ("ChinaSupplyCenter", 200.0),
                ("China_PowerPlant", 200.0),
                ("ChinaPowerPlant", 200.0),
                ("China_Barracks", 200.0),
                ("ChinaBarracks", 200.0),
                ("China_WarFactory", 200.0),
                ("ChinaWarFactory", 200.0),
                ("China_RedGuard", 100.0),
                ("ChinaInfantryRedguard", 100.0),
                ("ChinaVehicleSupplyTruck", 150.0),
            ],
        ),
        (
            Team::GLA,
            &[
                ("GLA_CommandCenter", 300.0),
                ("GLACommandCenter", 300.0),
                ("GLA_SupplyStash", 200.0),
                ("GLASupplyStash", 200.0),
                ("GLA_ArmsDealer", 200.0),
                ("GLAArmsDealer", 200.0),
                ("GLA_Barracks", 200.0),
                ("GLABarracks", 200.0),
                ("GLA_Soldier", 150.0),
                ("GLAInfantryRebel", 150.0),
                ("GLA_Technical", 150.0),
                ("GLAVehicleTechnical", 150.0),
            ],
        ),
    ];
    for (team, entries) in cases {
        let mut logic = GameLogic::new();
        logic.ensure_ai_faction_templates(*team);
        for (name, vision) in *entries {
            let template = logic
                .definitions.templates
                .get(*name)
                .unwrap_or_else(|| panic!("{team:?} catalog entry {name} missing"));
            assert_eq!(
                template.vision.sight_range, *vision,
                "{team:?} {name} must carry its retail VisionRange"
            );
            let resolved = template.resolved_shroud_clearing_range();
            assert_eq!(
                resolved, *vision,
                "{team:?} {name} must clear shroud out to its vision"
            );
        }
    }
}

#[test]
fn fallback_starting_builders_spawn_with_their_faction_roles_and_shroud() {
    use crate::game_logic::host_faction_skirmish::find_player_template_by_side;

    for (team, side, alias, sight, shroud) in [
        (Team::USA, "America", "USA_Dozer", 200., 200.),
        (Team::China, "China", "China_Dozer", 150., 300.),
        (Team::GLA, "GLA", "GLA_Worker", 100., 200.),
    ] {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, team, "Local", true));
        logic.ensure_ai_faction_templates(team);
        let starter = find_player_template_by_side(side).unwrap().starting_unit0;
        for (i, name) in [starter, alias].into_iter().enumerate() {
            let template = &logic.definitions.templates[name];
            assert_eq!(template.vision.sight_range, sight, "{name}");
            assert_eq!(template.resolved_shroud_clearing_range(), shroud, "{name}");
            assert!(template.weapons.primary_weapon_name.is_none(), "{name}");
            assert!(template.weapons.secondary_weapon_name.is_none(), "{name}");
            let locomotor = template
                .locomotion.locomotor_name
                .as_deref()
                .expect("builder locomotor");
            assert!(
                logic
                    .rules.combat_rules.locomotor_definitions
                    .store()
                    .find_template(locomotor)
                    .is_some(),
                "{name}: {locomotor}"
            );

            let position = glam::Vec3::new(100. + 80. * i as f32, 0., 100.);
            let id = logic
                .create_skirmish_starter(name, 0, position, false, &mut Default::default())
                .unwrap()
                .unwrap_or_else(|| panic!("failed to spawn {name}"));
            let builder = logic.host_object(id).unwrap();
            assert_eq!(
                logic.unit_owner_if_can_construct(id),
                Some((0, team)),
                "{name}"
            );
            assert!(builder.can_repair(), "{name}");
            assert!(builder.is_kind_of(KindOf::Selectable), "{name}");
            assert_eq!(
                builder.is_kind_of(KindOf::Vehicle),
                team != Team::GLA,
                "{name}"
            );
            assert_eq!(
                builder.is_kind_of(KindOf::Infantry),
                team == Team::GLA,
                "{name}"
            );
            assert_eq!(
                builder.is_kind_of(KindOf::Harvester),
                team == Team::GLA,
                "{name}"
            );
        }
    }
}

#[test]
fn fallback_technical_names_share_weapon_and_movement() {
    use crate::game_logic::{
        locomotor_bootstrap::TECHNICAL_LOCOMOTOR, weapon_bootstrap::TECHNICAL_MACHINE_GUN,
    };

    let mut logic = GameLogic::new();
    logic.ensure_ai_faction_templates(Team::GLA);
    for name in ["GLA_Technical", "GLAVehicleTechnical"] {
        let technical = &logic.definitions.templates[name];
        assert!(technical.is_kind_of(KindOf::Vehicle));
        assert_eq!(
            technical.weapons.primary_weapon_name.as_deref(),
            Some(TECHNICAL_MACHINE_GUN)
        );
        assert_eq!(
            technical.locomotion.locomotor_name.as_deref(),
            Some(TECHNICAL_LOCOMOTOR)
        );
    }
}

#[test]
fn seeding_missing_dozer_alias_preserves_authored_builder() {
    let mut logic = GameLogic::new();
    let mut authored = ThingTemplate::new("ChinaVehicleDozer");
    authored
        .set_health(777.)
        .set_cost(4321, 0)
        .set_locomotor_name("CustomDozer");
    authored.vision.sight_range = 123.;
    authored.vision.shroud_clearing_range = 456.;
    logic.definitions.templates.insert("ChinaVehicleDozer".into(), authored);
    logic.ensure_ai_faction_templates(Team::China);
    logic.ensure_ai_faction_templates(Team::China);

    let existing = &logic.definitions.templates["ChinaVehicleDozer"];
    assert_eq!(existing.body.max_health, 777.);
    assert_eq!(existing.construction.build_cost.supplies, 4321);
    assert_eq!(existing.vision.sight_range, 123.);
    assert_eq!(existing.resolved_shroud_clearing_range(), 456.);
    assert_eq!(existing.locomotion.locomotor_name.as_deref(), Some("CustomDozer"));
    let fallback = &logic.definitions.templates["China_Dozer"];
    assert_eq!(fallback.body.max_health, 250.);
    assert_eq!(fallback.construction.build_cost.supplies, 1000);
    assert_eq!(fallback.construction.build_time, 5.);
}

/// A curated starter that already exists keeps every host binding but, when
/// still blind, gains the retail vision floor; an authored non-zero vision
/// is never overridden.
#[test]
fn blind_existing_entry_gains_vision_floor_authored_value_wins() {
    let mut logic = GameLogic::new();
    let mut blind = ThingTemplate::new("GLACommandCenter");
    blind.set_health(1800.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), blind);
    let mut authored = ThingTemplate::new("GLASupplyStash");
    authored.vision.sight_range = 123.0;
    logic.definitions.templates.insert("GLASupplyStash".into(), authored);

    logic.ensure_ai_faction_templates(Team::GLA);

    let cc = logic.definitions.templates.get("GLACommandCenter").expect("cc");
    assert_eq!(cc.vision.sight_range, 300.0, "blind entry gains retail vision");
    assert_eq!(cc.resolved_shroud_clearing_range(), 300.0);
    let stash = logic.definitions.templates.get("GLASupplyStash").expect("stash");
    assert_eq!(stash.vision.sight_range, 123.0, "authored vision wins");
}
