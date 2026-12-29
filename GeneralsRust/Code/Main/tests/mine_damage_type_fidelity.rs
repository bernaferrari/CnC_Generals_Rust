use game_engine::common::game_common::Relationship;
use generals_main::game_logic::{GameLogic, GameMode, Player, Team};
use glam::Vec3;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "MineDamageOwner.ini".into(),
            "Object StructureArmorMineWitness\n KindOf = STRUCTURE\n Body = ActiveBody BodyTag\n MaxHealth = 10000\n InitialHealth = 10000\n End\n ArmorSet\n Conditions = None\n Armor = StructureArmor\n End\nEnd\n\
             Object TestLandMine\n KindOf = MINE\n Behavior = MinefieldBehavior MineTag\n End\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
             Object TestDemoTrap\n KindOf = STRUCTURE SELECTABLE DEMOTRAP\n BuildCost = 400\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n".into(),
        )])
        .unwrap();
    world.admit_armor_definitions(std::sync::Arc::new(
        generals_sim::armor::ArmorDefinitions::load_from_str(
            "Armor StructureArmor\n Armor = LAND_MINE 0%\n Armor = EXPLOSION 100%\nEnd\n",
        )
        .unwrap(),
    ));
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    let mut china = Player::new(0, Team::China, "China", true);
    china.set_map_relationship(1, Relationship::Enemies);
    let mut usa = Player::new(1, Team::USA, "USA", false);
    usa.set_map_relationship(0, Relationship::Enemies);
    world.add_player(china);
    world.add_player(usa);

    // The fixture admits the two coefficients that distinguish the damage
    // types under test; every unspecified coefficient remains neutral.
    world
}

fn structure_victim(world: &mut GameLogic, position: Vec3) -> generals_main::game_logic::ObjectId {
    world
        .create_object_for_player("StructureArmorMineWitness", 1, position)
        .expect("StructureArmor victim")
}

#[test]
fn land_mine_detonation_uses_land_mine_armor_type() {
    let mut world = world();
    let position = Vec3::ZERO;
    let victim = structure_victim(&mut world, position);
    let mine = world
        .place_land_mine(Team::China, position, None)
        .expect("place land mine");
    world.host_object_mut(mine).unwrap().owner_player_id = Some(0);
    {
        let data = world
            .host_object_mut(mine)
            .unwrap()
            .effects.mine_data
            .as_mut()
            .unwrap();
        data.proximity_enabled = true;
        data.trigger_range = 30.0;
        data.detonation_damage = 500.0;
        data.detonation_radius = 100.0;
    }
    assert!(world.manual_detonate_mine(mine).unwrap());

    assert_eq!(
        world.host_object(victim).unwrap().active_body_ledger.health.current,
        10_000.0,
        "StructureArmor's 0% LAND_MINE coefficient must absorb the real manual mine blast"
    );
    assert_eq!(world.mine_manual_detonations(), 1);
}

#[test]
fn manual_demo_trap_uses_explosion_armor_type() {
    let mut world = world();
    let position = Vec3::ZERO;
    let victim = structure_victim(&mut world, position);
    let trap = world
        .place_demo_trap(Team::China, position, None)
        .expect("place demo trap");

    assert!(world.manual_detonate_mine(trap).unwrap());

    let remaining = world.host_object(victim).unwrap().active_body_ledger.health.current;
    assert_eq!(
        remaining, 9_400.0,
        "Standard DemoTrap's 600 EXPLOSION damage uses StructureArmor's 100% coefficient"
    );
}
