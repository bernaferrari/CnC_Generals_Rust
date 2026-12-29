use super::*;

mod linebuild_kindof_tests {
    use super::*;

    #[test]
    fn immobile_scenery_is_not_a_selectable_building() {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                "Object SceneryProbe\n KindOf = IMMOBILE\nEnd\n",
                "scenery_probe.ini",
            )
            .unwrap();
        let prop = GameLogic::build_template_from_object_definition(
            "SceneryProbe",
            parser.get_definition("SceneryProbe").unwrap(),
            None,
        );
        assert!(prop.is_kind_of(KindOf::Immobile));
        for kind in [KindOf::Structure, KindOf::Attackable, KindOf::Selectable] {
            assert!(!prop.is_kind_of(kind), "{kind:?}");
        }
    }

    #[test]
    fn parsed_linebuild_definition_preserves_wall_type_without_name_inference() {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                "Object AuthoredWallProbe\n KindOf = STRUCTURE IMMOBILE LINEBUILD\nEnd\nObject OrdinaryWallProbe\n KindOf = STRUCTURE IMMOBILE\nEnd\n",
                "linebuild_kindof_probe.ini",
            )
            .unwrap();
        let parsed = |name| {
            GameLogic::build_template_from_object_definition(
                name,
                parser.get_definition(name).unwrap(),
                None,
            )
        };
        let wall = parsed("AuthoredWallProbe");
        assert!(wall.is_kind_of(KindOf::Structure));
        assert!(wall.is_kind_of(KindOf::Immobile));
        assert!(wall.is_kind_of(KindOf::LineBuild));
        assert!(!parsed("OrdinaryWallProbe").is_kind_of(KindOf::LineBuild));
    }
}

#[test]
fn reveals_enemy_paths_comes_from_the_receiving_object_kind_flags() {
    use crate::game_logic::{Player, Team};
    use glam::Vec3;

    let setup = |flags: &str| {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::China, "Owner", true));
        let ini = format!(
            "Object SameName\n\
             KindOf = STRUCTURE IMMOBILE SELECTABLE {flags}\n\
             Body = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
             VisionRange = 240\nGeometry = Sphere\nGeometryMajorRadius = 2\nEnd\n"
        );
        world
            .admit_object_ini_sources([("waypoint-revealer.ini".into(), ini)])
            .unwrap();
        let id = world
            .create_object_for_player("SameName", 0, Vec3::ZERO)
            .unwrap();
        (world, id)
    };
    let (revealing, id) = setup("REVEALS_ENEMY_PATHS");
    let (peer, peer_id) = setup("");
    assert_eq!(id, peer_id);

    let revealer = revealing.host_object(id).unwrap();
    assert!(revealer.is_kind_of(KindOf::RevealsEnemyPaths));
    assert!(
        !peer
            .host_object(peer_id)
            .unwrap()
            .is_kind_of(KindOf::RevealsEnemyPaths)
    );
    assert_eq!(
        crate::game_logic::host_radar_stealth_vision::live_kind_of_cpp_mask(
            KindOf::RevealsEnemyPaths,
        ),
        1u128 << 96,
    );
}

#[test]
fn duplicate_behaviors_keep_first_parking_provider_but_reject_ambiguous_power_plant() {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            r#"
Object Airfield
 Behavior = ParkingPlaceBehavior First
  NumRows = 2
  NumCols = 3
 End
 Behavior = ParkingPlaceBehavior Next
  NumRows = 4
  NumCols = 5
 End
 Behavior = PowerPlantUpdate Primary
  RodsExtendTime = 100
 End
 Behavior = PowerPlantUpdate Secondary
  RodsExtendTime = 500
 End
End
"#,
            "duplicate-providers.ini",
        )
        .unwrap();
    let mut definition = parser.get_definition("Airfield").unwrap().clone();
    let mut template = ThingTemplate::new("Airfield");
    aircraft_and_ai::apply_authored_parking_place_metadata(&mut template, &definition);
    assert_eq!(
        template.docking.parking_place.as_ref().unwrap().capacity(),
        Some(6)
    );
    production_and_power::apply_authored_power_plant_update_metadata(&mut template, &definition);
    assert!(template.power_plant.power_plant_update.is_none());
    definition.behavior_modules.pop();
    production_and_power::apply_authored_power_plant_update_metadata(&mut template, &definition);
    assert!(template.power_plant.power_plant_update.is_some());
}
