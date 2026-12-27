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
                ("USA_Dozer", 200.0),
                ("AmericaVehicleDozer", 200.0),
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
                ("GLAInfantryWorker", 100.0),
            ],
        ),
    ];
    for (team, entries) in cases {
        let mut logic = GameLogic::new();
        logic.ensure_ai_faction_templates(*team);
        for (name, vision) in *entries {
            let template = logic
                .templates
                .get(*name)
                .unwrap_or_else(|| panic!("{team:?} catalog entry {name} missing"));
            assert_eq!(
                template.sight_range, *vision,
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

/// A curated starter that already exists keeps every host binding but, when
/// still blind, gains the retail vision floor; an authored non-zero vision
/// is never overridden.
#[test]
fn blind_existing_entry_gains_vision_floor_authored_value_wins() {
    let mut logic = GameLogic::new();
    let mut blind = ThingTemplate::new("GLACommandCenter");
    blind.set_health(1800.0);
    logic.templates.insert("GLACommandCenter".into(), blind);
    let mut authored = ThingTemplate::new("GLASupplyStash");
    authored.sight_range = 123.0;
    logic.templates.insert("GLASupplyStash".into(), authored);

    logic.ensure_ai_faction_templates(Team::GLA);

    let cc = logic.templates.get("GLACommandCenter").expect("cc");
    assert_eq!(cc.sight_range, 300.0, "blind entry gains retail vision");
    assert_eq!(cc.resolved_shroud_clearing_range(), 300.0);
    let stash = logic.templates.get("GLASupplyStash").expect("stash");
    assert_eq!(stash.sight_range, 123.0, "authored vision wins");
}
