#[cfg(test)]
mod cash_hack_target_tests {
    use super::*;
    use crate::game_logic::host_hero_abilities::CASH_HACK_ACTIVATE_AUDIO;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    fn insert_cc_and_depot(logic: &mut GameLogic) {
        logic
            .roster.players
            .insert(0, Player::new(0, Team::China, "China", true));
        logic
            .roster.players
            .insert(1, Player::new(1, Team::USA, "USA", false));
        logic.roster.players.get_mut(&0).unwrap().resources.supplies = 0;
        logic.roster.players.get_mut(&1).unwrap().resources.supplies = 5_000;

        let mut cc = ThingTemplate::new("ChinaCommandCenter");
        cc.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .set_health(5000.0);
        logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);

        let mut depot = ThingTemplate::new("AmericaSupplyCenter");
        depot
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSupplyCenter)
            .set_health(2000.0);
        depot.capture.capturable = true;
        logic.definitions.templates.insert("AmericaSupplyCenter".into(), depot);

        let mut tank = ThingTemplate::new("AmericaTankCrusader");
        tank.add_kind_of(KindOf::Vehicle).set_health(400.0);
        logic.definitions.templates.insert("AmericaTankCrusader".into(), tank);
    }

    /// C++ ActionManager.cpp:1652-1672 — tank / unfinished / own / hole are no-ops.
    #[test]
    fn cash_hack_rejects_illegal_object_targets() {
        let mut logic = GameLogic::new();
        insert_cc_and_depot(&mut logic);
        let src = logic
            .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
            .expect("cc");
        let tank = logic
            .create_object("AmericaTankCrusader", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .expect("tank");
        let unfinished = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
            .expect("uc");
        if let Some(o) = logic.host_object_mut(unfinished) {
            o.set_status_under_construction(true);
            o.work.construction.percent = 0.4;
        }
        let own = logic
            .create_object(
                "AmericaSupplyCenter",
                Team::China,
                Vec3::new(120.0, 0.0, 0.0),
            )
            .expect("own");
        let hole = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(160.0, 0.0, 0.0))
            .expect("hole");
        if let Some(o) = logic.host_object_mut(hole) {
            o.life.rebuild_hole.present = true;
        }

        logic.queued_audio_events.clear();
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(tank)), None);
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(unfinished)),
            None
        );
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(own)), None);
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(hole)), None);
        assert!(
            !logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == CASH_HACK_ACTIVATE_AUDIO),
            "invalid CashHack must not play activate audio"
        );
        assert_eq!(logic.last_cash_hack_stolen_amount(), 0);
        assert_eq!(logic.roster.players.get(&1).unwrap().effective_supplies(), 5_000);
    }

    /// Empty coffers is still a successful fire (C++ steal min(amount, money)).
    #[test]
    fn cash_hack_empty_coffers_still_fires() {
        let mut logic = GameLogic::new();
        insert_cc_and_depot(&mut logic);
        logic.roster.players.get_mut(&1).unwrap().resources.supplies = 0;
        let src = logic
            .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
            .expect("cc");
        let victim = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
            .expect("depot");
        logic.queued_audio_events.clear();
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(0)
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == CASH_HACK_ACTIVATE_AUDIO)
        );
    }

    /// C++ CashHackSpecialPower::findAmountToSteal (CashHackSpecialPower.cpp:87-102):
    /// INI UpgradeMoneyAmount order is first-match-wins (not hardcoded tier max),
    /// and MoneyAmount is the fallback (default 0 when omitted).
    #[test]
    fn cash_hack_uses_authored_ini_upgrade_order_and_modded_amounts() {
        const SOURCE: &str = "\
Object ModdedChinaCC\n\
  KindOf = STRUCTURE COMMANDCENTER\n\
  Body = ActiveBody ModuleTag_Body\n\
    MaxHealth = 2000\n\
    InitialHealth = 2000\n\
  End\n\
  Behavior = CashHackSpecialPower ModuleTag_CashHack\n\
    SpecialPowerTemplate = SuperweaponCashHack\n\
    MoneyAmount = 750\n\
    UpgradeMoneyAmount = SCIENCE_CashHack2 1500\n\
    UpgradeMoneyAmount = SCIENCE_CashHack3 4500\n\
  End\n\
End\n\
Object TargetDepot\n\
  KindOf = STRUCTURE CAPTURABLE FS_SUPPLY_CENTER\n\
  Body = ActiveBody ModuleTag_Body\n\
    MaxHealth = 1000\n\
    InitialHealth = 1000\n\
  End\n\
End\n";
        let mut logic = GameLogic::new();
        logic
            .admit_object_ini_sources([("ModdedCashHack.ini".into(), SOURCE.into())])
            .expect("admit modded cash hack INI");
        logic.start_new_game(GameMode::SinglePlayer).unwrap();
        let mut china = Player::new(0, Team::China, "China", false);
        china.resources.supplies = 0;
        logic.add_player(china);
        let mut usa = Player::new(1, Team::USA, "USA", false);
        usa.resources.supplies = 10_000;
        logic.add_player(usa);

        let cc_tpl = logic
            .definitions.templates
            .get("ModdedChinaCC")
            .expect("ModdedChinaCC template");
        let ch = cc_tpl
            .powers.cash_hack_module
            .as_ref()
            .expect("authored CashHackSpecialPower metadata");
        assert_eq!(ch.default_amount_to_steal, 750);
        assert_eq!(
            ch.upgrades,
            vec![
                ("SCIENCE_CashHack2".to_string(), 1500),
                ("SCIENCE_CashHack3".to_string(), 4500),
            ]
        );

        let src = logic
            .create_object_for_player("ModdedChinaCC", 0, Vec3::ZERO)
            .expect("cc");
        let victim = logic
            .create_object_for_player("TargetDepot", 1, Vec3::new(80.0, 0.0, 0.0))
            .expect("depot");

        // No upgrade owned -> authored MoneyAmount (750), not hardcoded 1000.
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(750)
        );

        // Both CashHack2 and CashHack3 owned -> first-matching INI row wins (1500),
        // matching C++ forward vector iteration even when a later entry is higher.
        {
            let p = logic.roster.players.get_mut(&0).unwrap();
            p.unlocked_sciences.insert("SCIENCE_CashHack2".to_string());
            p.unlocked_sciences.insert("SCIENCE_CashHack3".to_string());
        }
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(1500)
        );

        // Only CashHack3 owned -> second INI row matches (4500).
        {
            let p = logic.roster.players.get_mut(&0).unwrap();
            p.unlocked_sciences.remove("SCIENCE_CashHack2");
        }
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(4500)
        );
    }
}

#[cfg(test)]
mod sticky_bomb_exact_team_tests {
    use crate::game_logic::TeamFactoryFixture as _;
    use super::*;
    use crate::game_logic::{GameLogic, GameMode, Player, Team};
    use glam::Vec3;

    #[test]
    fn ability_charge_keeps_nondefault_same_player_team_and_xp_sink() {
        const SOURCE: &str = "Object BoobyTrap\n KindOf = IMMOBILE BOOBY_TRAP\n Body = ActiveBody Body\n MaxHealth = 37\n InitialHealth = 19\n End\n Behavior = StickyBombUpdate Sticky\n End\nEnd\nObject Target\n KindOf = STRUCTURE IMMOBILE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\nEnd\nEnd\nObject Planter\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\nEnd\nEnd\n";
        let mut game = GameLogic::new();
        game.admit_object_ini_sources([("ExactSticky.ini".into(), SOURCE.into())])
            .unwrap();
        game.start_new_game(GameMode::SinglePlayer).unwrap();
        game.add_player(Player::new(0, Team::GLA, "GLA", false));
        game.add_player(Player::new(1, Team::USA, "USA", false));
        let planter = game
            .create_object_for_player("Planter", 0, Vec3::ZERO)
            .unwrap();
        let target = game
            .create_object_for_player("Target", 1, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        let (name, identity) = {
            let mut factory = game.team_factory.lock().unwrap();
            factory
                .init_team_owned(
                    "AlternateGLAChargeTeam".into(),
                    "GLA".into(),
                    false,
                    None,
                    Some(0),
                )
                .unwrap();
            let (team, _) = factory
                .create_inactive_team_with_owned_effects("AlternateGLAChargeTeam")
                .unwrap();
            let team = team.read().unwrap();
            (team.get_name().as_str().to_owned(), team.get_id())
        };
        {
            let planter = game.objects.get_mut(&planter).unwrap();
            planter.identity.team_instance_name = name.clone();
            planter.identity.team_instance_id = Some(identity);
        }
        let mut effects = Default::default();
        let charge = game
            .spawn_booby_trap_special_object_with_effects(
                planter,
                Team::GLA,
                target,
                StickyBombInitPosition::Target,
                &mut effects,
            )
            .expect("charge retains exact alternate Team");
        let charge = game.objects.get(&charge).unwrap();
        assert_eq!(charge.identity.team_instance_name, name);
        assert_eq!(charge.identity.team_instance_id, Some(identity));
        assert_eq!(charge.owner_player_id, Some(0));
        assert_eq!(charge.veterancy.experience_sink, Some(planter));
    }
}
