use super::*;

#[test]
fn runtime_host_presentation_query_helpers() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tu = ThingTemplate::new("Ranger");
    tu.set_health(100.0);
    tu.add_kind_of(KindOf::Infantry);
    tu.add_kind_of(KindOf::Selectable);
    tu.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ranger".into(), tu);
    let mut tb = ThingTemplate::new("WarFactory");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("WarFactory".into(), tb);
    let mut te = ThingTemplate::new("RedGuard");
    te.set_health(100.0);
    te.add_kind_of(KindOf::Infantry);
    te.add_kind_of(KindOf::Attackable);
    te.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("RedGuard".into(), te);
    let u = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let p = logic
        .create_object("WarFactory", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let e = logic
        .create_object("RedGuard", Team::China, glam::Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(p) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.first_mobile_friendly_id(Team::USA), Some(u));
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(p));
    assert_eq!(frame.first_enemy_attackable_id(Team::USA), Some(e));
    assert_eq!(frame.friendly_roster(Team::USA).mobile, 1);
    assert_eq!(
        frame.first_local_upgrade_producer(),
        frame.alive_upgrade_producer_structure_ids(frame.local_team()).first().copied(),
    );

    // Same faction does not imply the same controller. The scaffold sample
    // follows faction, while the build position follows local ownership.
    let mut frame = frame;
    let local = frame.local.player_id;
    for row in frame.objects.iter_mut() {
        row.owner_player_id = Some(if row.id == p { local } else { local.wrapping_add(1) });
        row.selected = row.id == u;
        row.construction.under_construction = true;
        row.construction.construction_percent = 0.25;
    }
    assert_eq!(frame.first_selectable_local_mobile(), None);
    assert_eq!(frame.first_local_upgrade_producer(), None);
    let roster = frame.friendly_roster(Team::USA);
    assert_eq!((roster.mobile, roster.selected, roster.under_construction), (1, 1, 2));
    assert_eq!(roster.construction_sample.as_deref(), Some("Ranger:0.250000"));
    assert_eq!(roster.build_position.as_deref(), Some("20.00,0.00"));
    frame.objects.iter_mut().find(|row| row.id == u).unwrap().construction.sold = true;
    let roster = frame.friendly_roster(Team::USA);
    assert_eq!((roster.mobile, roster.selected, roster.under_construction), (0, 0, 1));
    assert_eq!(roster.construction_sample.as_deref(), Some("WarFactory:0.250000"));
}

#[test]
fn money_crate_identity_freezes_for_click_routing() {
    // C++ CommandXlat.cpp:116-149 / 1921-1937 — crate click needs salvage vs
    // ordinary crate identity on the live presentation path.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut salvage = ThingTemplate::new("SalvageCrate");
    salvage
        .add_kind_of(KindOf::Crate)
        .add_kind_of(KindOf::Selectable)
        .set_health(1.0);
    logic.definitions.templates.insert("SalvageCrate".into(), salvage);
    let mut heal = ThingTemplate::new("HealCrate");
    heal.add_kind_of(KindOf::Crate)
        .add_kind_of(KindOf::Selectable)
        .set_health(1.0);
    logic.definitions.templates.insert("HealCrate".into(), heal);

    let salvage_id = logic
        .create_object(
            "SalvageCrate",
            Team::Neutral,
            glam::Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("salvage");
    let heal_id = logic
        .create_object("HealCrate", Team::Neutral, glam::Vec3::new(15.0, 0.0, 0.0))
        .expect("heal");
    logic
        .economy.income.host_money_crates
        .register_salvage_crate(salvage_id, 40);
    logic.economy.income.host_money_crates.register_heal_crate(heal_id);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let salvage_obj = frame
        .objects
        .iter()
        .find(|o| o.id == salvage_id)
        .expect("salvage freeze");
    let heal_obj = frame
        .objects
        .iter()
        .find(|o| o.id == heal_id)
        .expect("heal freeze");
    assert!(salvage_obj.selection.is_crate && salvage_obj.selection.is_salvage_crate);
    assert!(heal_obj.selection.is_crate && !heal_obj.selection.is_salvage_crate);
}

#[test]
fn player_roster_frozen_from_host() {
    let mut logic = GameLogic::new();
    let cfg = crate::skirmish_config::golden_skirmish_config("PlayerRosterFreeze");
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    let pid = logic.get_players().keys().copied().min().expect("player");
    let (host_name, host_team) = {
        let host = logic.get_player(pid).expect("p");
        (host.name.clone(), host.team)
    };
    let frame = PresentationFrame::try_build_from_logic(&mut logic, pid).unwrap();
    assert!(
        !frame.players.is_empty(),
        "roster must include skirmish players"
    );
    let info = frame.player_info(pid).expect("roster entry");
    assert_eq!(info.name, host_name);
    assert_eq!(info.team, host_team);
    assert_eq!(frame.player_name(pid), Some(host_name.as_str()));
    assert_eq!(frame.player_team(pid), Some(host_team));
    assert!(frame.player_info(99999).is_none());
}

#[test]
fn local_team_frozen_from_host_player() {
    let mut logic = GameLogic::new();
    let cfg = crate::skirmish_config::golden_skirmish_config("LocalTeamFreeze");
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    let pid = logic.get_players().keys().copied().min().expect("player");
    let host_team = logic.get_player(pid).expect("p").team;
    let frame = PresentationFrame::try_build_from_logic(&mut logic, pid).unwrap();
    assert_eq!(frame.local.player_id, pid);
    assert_eq!(frame.local.team, host_team);
    assert_eq!(frame.local_team(), host_team);
}

#[test]
fn centroid_of_ids_from_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let a = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(10.0, 0.0, 6.0))
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let c = frame.centroid_of_ids(&[a, b]).expect("c");
    assert!((c.x - 5.0).abs() < 0.01);
    assert!((c.z - 3.0).abs() < 0.01);
    assert!(frame.centroid_of_ids(&[]).is_none());
    assert!(frame.centroid_of_ids(&[ObjectId(99999)]).is_none());
}

#[test]
fn first_alive_position_for_template_from_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("HeroJet");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Aircraft);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("HeroJet".into(), t);
    let id = logic
        .create_object("HeroJet", Team::USA, glam::Vec3::new(42.0, 5.0, -7.0))
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let pos = frame
        .first_alive_position_for_template("herojet")
        .expect("pos");
    assert!((pos.x - 42.0).abs() < 0.01);
    assert!((pos.z + 7.0).abs() < 0.01);
    // Move live after snapshot — presentation still returns frozen pose.
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(900.0, 0.0, 900.0),
            0,
            &mut Default::default(),
            fixture_partition,
        );
    }
    let pos2 = frame.first_alive_position_for_template("HeroJet").unwrap();
    assert!((pos2.x - 42.0).abs() < 0.01);
    assert!(frame.first_alive_position_for_template("Missing").is_none());
}

#[test]
fn hotkey_selection_helpers_from_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let a = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    let enemy = logic
        .create_object("Ranger", Team::China, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    // Destroy b on host after snapshot? Filter uses snapshot destroyed flag.
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let all = frame.alive_selectable_friendly_ids(Team::USA);
    assert_eq!(all, {
        let mut v = vec![a, b];
        v.sort_by_key(|id| id.0);
        v
    });
    let filtered = frame.filter_alive_selectable_ids(&[a, b, enemy, ObjectId(99999)], Team::USA);
    assert!(filtered.contains(&a) && filtered.contains(&b));
    assert!(!filtered.contains(&enemy));
    // Mark destroyed in a rebuilt frame.
    if let Some(o) = logic.host_object_mut(b) {
        o.status.destroyed = true;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let filtered2 = frame2.filter_alive_selectable_ids(&[a, b], Team::USA);
    assert_eq!(filtered2, vec![a]);
}

#[test]
fn control_group_recall_drops_enclosed_unselectable_and_keeps_live_non_local_like_cpp() {
    // C++ OpenContain::addToContain -> Object::onContainedBy sets UNSELECTABLE;
    // Squad::getLiveObjects filters through Object::isSelectable. Enclosing
    // containment also hides the drawable, while a non-local live object stays
    // eligible for ADD_TEAM but not SELECT_TEAM.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let local = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let garrisoned = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    let captured = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(local) {
        o.owner_player_id = Some(0);
    }
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(garrisoned) {
        o.set_contained_by_with_partition_owner(Some(ObjectId(50)), true, fixture_partition);
        o.status.masked = true;
        o.owner_player_id = Some(0);
    }
    if let Some(o) = logic.host_object_mut(captured) {
        o.owner_player_id = Some(7);
        o.team = Team::China;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let stored = [local, garrisoned, captured];
    let click = frame.filter_alive_selectable_ids(&stored, Team::USA);
    assert_eq!(click, vec![local], "click path still peels contained");
    let enclosed = frame
        .objects
        .iter()
        .find(|object| object.id == garrisoned)
        .expect("enclosed actor remains in the simulation roster");
    assert_eq!(enclosed.occupants.contained_by, Some(ObjectId(50)));
    assert!(enclosed.drawable_hidden);
    assert!(!frame.renderable_object_ids().contains(&garrisoned));
    let select_team = frame.filter_live_squad_ids(&stored, true);
    assert_eq!(
        select_team,
        vec![local],
        "SELECT_TEAM keeps local live member"
    );
    let add_team = frame.filter_live_squad_ids(&stored, false);
    assert_eq!(
        add_team,
        vec![local, captured],
        "ADD_TEAM / double-tap keep non-local selectable member"
    );
    assert_eq!(
        *add_team.last().unwrap(),
        captured,
        "lookAt centers on last getLiveObjects member"
    );
}

#[test]
fn box_select_unit_ids_from_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tu = ThingTemplate::new("Ranger");
    tu.set_health(100.0);
    tu.add_kind_of(KindOf::Infantry);
    tu.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), tu);
    let mut ts = ThingTemplate::new("WarFactory");
    ts.set_health(1000.0);
    ts.add_kind_of(KindOf::Structure);
    ts.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("WarFactory".into(), ts);
    let u1 = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let u2 = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(5.0, 0.0, 5.0))
        .unwrap();
    let s = logic
        .create_object("WarFactory", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .unwrap();
    let enemy = logic
        .create_object("Ranger", Team::China, glam::Vec3::new(1.0, 0.0, 1.0))
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut ids = frame.box_select_unit_ids(Team::USA, -1.0, 10.0, -1.0, 10.0);
    ids.sort_by_key(|id| id.0);
    let mut expect = vec![u1, u2];
    expect.sort_by_key(|id| id.0);
    assert_eq!(ids, expect);
    assert!(!ids.contains(&s));
    // C++ SelectionXlat.cpp:634 — exactly one locally-owned building in the
    // region is selected. Mass-drag still refuses extra structures.
    let only_s = frame.box_select_unit_ids(Team::USA, 1.5, 2.5, 1.5, 2.5);
    assert_eq!(only_s, vec![s]);
    let only_enemy = frame.box_select_unit_ids(Team::USA, 0.5, 1.5, 0.5, 1.5);
    assert_eq!(only_enemy, vec![enemy]);
}

#[test]
fn screen_box_select_uses_the_camera_pixel_region_not_a_world_xz_aabb() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::{Mat4, Vec2, Vec3};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut unit = ThingTemplate::new("ScreenBoxUnit");
    unit.set_health(100.0);
    unit.add_kind_of(KindOf::Infantry);
    unit.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("ScreenBoxUnit".into(), unit);

    let center = logic
        .create_object("ScreenBoxUnit", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("center unit");
    // Under a rotated camera this point falls in the world X/Z AABB between
    // the two drag-ray ground hits, but projects outside the actual pixel
    // rectangle.  The screen-space routine must not select it.
    let outside_screen = logic
        .create_object("ScreenBoxUnit", Team::USA, Vec3::new(36.0, 0.0, 0.0))
        .expect("off-rectangle unit");
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    // Retail W3DView drag selection projects drawable centers; unlike a
    // point-click ray cast, it does not inflate the screen region by geometry
    // or selection radius. Keep this intentionally huge value out of the
    // region to prevent a future convenience radius test from changing the
    // observable C++ marquee behavior.
    frame
        .objects
        .iter_mut()
        .find(|object| object.id == outside_screen)
        .expect("frozen off-rectangle unit")
        .bounds.selection_radius = 10_000.0;
    let view = Mat4::look_at_rh(Vec3::new(70.0, 90.0, 110.0), Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(60.0_f32.to_radians(), 1.0, 1.0, 2_000.0);

    let selected = frame.box_select_unit_ids_in_screen_rect(
        Team::USA,
        view,
        projection,
        Vec2::new(470.0, 470.0),
        Vec2::new(530.0, 530.0),
        Vec2::splat(1_000.0),
    );
    assert_eq!(selected, vec![center]);
    assert!(!selected.contains(&outside_screen));
}

#[test]
fn unit_render_inputs_keep_distinct_source_draw_modules() {
    use crate::assets::AuthoredDrawModel;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut unit = ThingTemplate::new("MultiDrawPresentationProbe");
    unit.set_health(100.0);
    unit.add_kind_of(KindOf::Infantry);
    logic
        .definitions.templates
        .insert("MultiDrawPresentationProbe".into(), unit);
    let id = logic
        .create_object("MultiDrawPresentationProbe", Team::USA, glam::Vec3::ZERO)
        .expect("probe object");

    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter_mut()
        .find(|object| object.id == id)
        .expect("frozen object");
    object.visual.model_key = Some("ProbeBody".to_string());
    object.visual.draw_models = vec![
        AuthoredDrawModel {
            module_index: 0,
            model_key: "ProbeBody".to_string(),
            ..Default::default()
        },
        AuthoredDrawModel {
            module_index: 2,
            model_key: "ProbeDoor".to_string(),
            ..Default::default()
        },
    ]
    .into();

    // Exercise the ordinary frozen-row handoff with its authored models.
    // A resident drawable supplies its own immutable visual template instead.
    frame
        .poses.direct_host_drawables
        .retain(|direct| direct.object.id != id);
    let inputs = frame.unit_render_inputs();
    let input = inputs
        .iter()
        .find(|input| input.id == id)
        .expect("unit render input");
    assert_eq!(input.model_key, "ProbeBody");
    assert_eq!(
        input.draw_models.as_ref(),
        &[
            AuthoredDrawModel {
                module_index: 0,
                model_key: "ProbeBody".to_string(),
                ..Default::default()
            },
            AuthoredDrawModel {
                module_index: 2,
                model_key: "ProbeDoor".to_string(),
                ..Default::default()
            },
        ],
        "snapshot hand-off must preserve module order and independent identity"
    );
}

#[test]
fn alive_selectable_friendly_aircraft_ids_residual() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut air = ThingTemplate::new("AmericaJetRaptor");
    air.add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), air);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let _r = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    let a = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("raptor");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ids = frame.alive_selectable_friendly_aircraft_ids(Team::USA);
    assert_eq!(ids, vec![a], "only aircraft selectable: {:?}", ids);
}

#[test]
fn similar_unit_ids_from_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let mut tb = ThingTemplate::new("MissileDefender");
    tb.set_health(100.0);
    tb.add_kind_of(KindOf::Infantry);
    tb.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("MissileDefender".into(), tb);
    let a = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let _c = logic
        .create_object(
            "MissileDefender",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    let d = logic
        .create_object("Ranger", Team::China, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut ids = frame.similar_unit_ids(a, Team::USA);
    ids.sort_by_key(|id| id.0);
    let mut expect = vec![a, b];
    expect.sort_by_key(|id| id.0);
    assert_eq!(ids, expect);
    assert!(!ids.contains(&d));
    assert!(frame.is_enemy_attackable(d, Team::USA));
    assert!(!frame.is_enemy_attackable(a, Team::USA));
}

#[test]
fn similar_unit_ids_use_equivalent_to_and_skip_contained() {
    // C++ InGameUI.cpp:163-172 — leftover ThingTemplate::isEquivalentTo + !isContained.
    // Prefix-stem (AirF_) is not enough without ObjectReskin / BuildVariations.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut stock = ThingTemplate::new("AmericaInfantryRanger");
    stock.set_health(100.0);
    stock.add_kind_of(KindOf::Infantry);
    stock.add_kind_of(KindOf::Selectable);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), stock);
    let mut airf = ThingTemplate::new("AirF_HostTypeSelectRanger");
    airf.set_health(100.0);
    airf.add_kind_of(KindOf::Infantry);
    airf.add_kind_of(KindOf::Selectable);
    logic
        .definitions.templates
        .insert("AirF_HostTypeSelectRanger".into(), airf);
    let a = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let same = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let stem_only = logic
        .create_object(
            "AirF_HostTypeSelectRanger",
            Team::USA,
            glam::Vec3::new(15.0, 0.0, 0.0),
        )
        .unwrap();
    let contained = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    if let Some((obj, fixture_partition)) = logic.host_object_and_partition_mut(contained) {
        obj.set_contained_by_with_partition_owner(Some(a), true, fixture_partition);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut ids = frame.similar_unit_ids(a, Team::USA);
    ids.sort_by_key(|id| id.0);
    let mut expect = vec![a, same];
    expect.sort_by_key(|id| id.0);
    assert_eq!(ids, expect);
    assert!(
        !ids.contains(&stem_only),
        "AirF_ stem without leftover isEquivalentTo must not type-select"
    );
    assert!(!ids.contains(&contained));
    assert!(frame.similar_unit_ids(contained, Team::USA).is_empty());
}

#[test]
fn similar_unit_ids_skip_off_map() {
    // C++ InGameUI.cpp:170-175 — !object->isOffMap() (playable extent).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let on_map = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let (wmin, wmax) = logic.world_bounds();
    let off_pos = glam::Vec3::new(wmax.x + 80.0, 40.0, wmax.z + 80.0);
    let off_map = logic.create_object("Ranger", Team::USA, off_pos).unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        crate::game_logic::host_deliver_payload::is_off_map_residual(
            off_pos, wmin.x, wmin.z, wmax.x, wmax.z
        )
    );
    let ids = frame.similar_unit_ids(on_map, Team::USA);
    assert!(ids.contains(&on_map));
    assert!(
        !ids.contains(&off_map),
        "jets/helis/gunships past playable extent must not type-select"
    );
}

#[test]
fn box_select_firebase_propagates_occupant_to_container() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut fb = ThingTemplate::new("AmericaFireBase");
    fb.set_health(1000.0);
    fb.add_kind_of(KindOf::Structure);
    fb.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaFireBase".into(), fb);
    let mut ranger = ThingTemplate::new("Ranger");
    ranger.set_health(100.0);
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), ranger);
    let container = logic
        .create_object("AmericaFireBase", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let occupant = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(0.5, 0.0, 0.5))
        .unwrap();
    if let Some((obj, fixture_partition)) = logic.host_object_and_partition_mut(occupant) {
        obj.set_contained_by_with_partition_owner(Some(container), true, fixture_partition);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut ids = frame.box_select_unit_ids(Team::USA, -1.0, 1.0, -1.0, 1.0);
    ids.sort_by_key(|id| id.0);
    assert_eq!(ids, vec![container]);
    assert!(!ids.contains(&occupant));
}

#[test]
fn select_similar_is_structure_aware_and_alt_selects_across_map() {
    // C++ SelectionXlat.cpp:466,475,498-501 + Object.cpp:3024 isMassSelectable.
    // Double-click matches ThingTemplate, refuses structures, and is screen-only
    // unless ALT (selectMatchingAcrossMap).
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::{Mat4, Vec2, Vec3};

    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut ranger = ThingTemplate::new("Ranger");
    ranger.set_health(100.0);
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Ranger".into(), ranger);
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks.set_health(1000.0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);

    let on_screen = logic
        .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("on-screen ranger");
    // Off-camera but within GameLogic's default playable bounds (-256..256).
    // x=40 is outside the view frustum below, while C++ Object::isOffMap stays
    // false, so ALT's map-wide pass must include it.
    let off_screen = logic
        .create_object("Ranger", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("off-screen ranger");
    let distant = logic
        .create_object("Ranger", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .expect("distant ranger");
    let barracks_a = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::new(2.0, 0.0, 2.0))
        .expect("barracks a");
    let _barracks_b = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::new(4.0, 0.0, 4.0))
        .expect("barracks b");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(60.0_f32.to_radians(), 1.0, 1.0, 2_000.0);
    let viewport = Vec2::splat(1_000.0);

    let mut screen = frame.similar_unit_ids_for_double_click(
        on_screen,
        Team::USA,
        false,
        view,
        projection,
        viewport,
    );
    screen.sort_by_key(|id| id.0);
    assert_eq!(
        screen,
        vec![on_screen],
        "plain double-click is on-screen only"
    );

    let mut across_map = frame.similar_unit_ids_for_double_click(
        on_screen,
        Team::USA,
        true,
        view,
        projection,
        viewport,
    );
    across_map.sort_by_key(|id| id.0);
    // The distant ranger is close to off_screen, but outside the radius
    // of the original click. Do not flood-fill through the second ranger.
    let mut nearby = frame.similar_unit_ids_nearby(on_screen, Team::USA);
    nearby.sort_by_key(|id| id.0);
    let mut expected_nearby = vec![on_screen, off_screen];
    expected_nearby.sort_by_key(|id| id.0);
    assert_eq!(nearby, expected_nearby);
    let mut expect_map = vec![on_screen, off_screen, distant];
    expect_map.sort_by_key(|id| id.0);
    assert_eq!(
        across_map, expect_map,
        "ALT double-click selects the same template across the map"
    );

    assert!(
        frame.similar_unit_ids(barracks_a, Team::USA).is_empty(),
        "structures are not mass-selectable (C++ isMassSelectable)"
    );
    assert!(
        frame
            .similar_unit_ids_for_double_click(
                barracks_a,
                Team::USA,
                true,
                view,
                projection,
                viewport,
            )
            .is_empty(),
        "ALT must not type-select buildings either"
    );
}

#[test]
fn select_all_uses_locally_controlled_not_faction_team() {
    // C++ kindOfUnitSelection requires isLocallyControlled. Same-faction
    // 2v2 ally units must not enter SELECT_ALL.
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::USA, "USA-Ally", false));
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ranger".into(), t);
    let mine = logic
        .create_object_for_player("Ranger", 0, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("mine");
    let ally = logic
        .create_object_for_player("Ranger", 1, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ids = frame.alive_select_all_unit_ids(Team::USA, false);
    assert_eq!(
        ids,
        vec![mine],
        "SELECT_ALL must skip same-faction ally {ally:?}"
    );
    assert!(
        frame
            .objects
            .iter()
            .any(|o| o.id == ally && o.team == Team::USA && o.owner_player_id == Some(1)),
        "ally must be same-faction but not locally controlled"
    );
}

#[test]
fn screen_box_select_rejects_drawable_centers_outside_camera_frustum_xy() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::{Mat4, Vec2, Vec3};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut unit = ThingTemplate::new("NdcBoundaryBoxUnit");
    unit.set_health(100.0);
    unit.add_kind_of(KindOf::Infantry);
    unit.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("NdcBoundaryBoxUnit".into(), unit);
    let offscreen = logic
        .create_object("NdcBoundaryBoxUnit", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("offscreen unit");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    // A 90-degree perspective camera at (0,0,10) looking at the origin puts
    // world center (40,0,0) far beyond the right edge of a 1000px view.
    // The endpoint is outside the viewport, which the live input path permits.
    // C++ CameraClass::Project returns OUTSIDE_FRUSTUM for x > 1, so
    // W3DView::iterateDrawablesInRegion excludes this center even though the
    // pixel drag region reaches it.
    let selected = frame.box_select_unit_ids_in_screen_rect(
        Team::USA,
        Mat4::look_at_rh(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO, Vec3::Y),
        Mat4::perspective_rh(90.0_f32.to_radians(), 1.0, 1.0, 100.0),
        Vec2::new(950.0, 450.0),
        Vec2::new(3_000.0, 550.0),
        Vec2::splat(1_000.0),
    );
    assert!(!selected.contains(&offscreen));
}

#[test]
fn screen_region_queries_keep_inclusive_frustum_edges_in_both_drag_directions() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::{Mat4, Vec2, Vec3};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut template = ThingTemplate::new("FrustumEdgeGarrison");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Structure);
    template.add_kind_of(KindOf::Selectable);
    template.transport.garrison_contain_max = Some(4);
    logic
        .definitions.templates
        .insert("FrustumEdgeGarrison".into(), template);
    let id = logic
        .create_object("FrustumEdgeGarrison", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.objects.len(), 1);
    assert_eq!(frame.objects[0].occupants.max_garrison, 4);

    // Unit clip-space projection puts the inclusive frustum edges exactly at
    // pixel 0 and 1000; the drag extends beyond each side of the viewport.
    for (x, y, visible) in [
        (-1.01, 0.0, false),
        (1.01, 0.0, false),
        (0.0, -1.01, false),
        (0.0, 1.01, false),
        (-1.0, 0.0, true),
        (1.0, 0.0, true),
        (0.0, -1.0, true),
        (0.0, 1.0, true),
        (-1.0, 1.0, true),
        (1.0, -1.0, true),
    ] {
        frame.objects[0].position = Vec3::new(x, y, 0.5);
        let expected = if visible { vec![id] } else { Vec::new() };
        for (start, end) in [
            (Vec2::splat(-100.0), Vec2::splat(1100.0)),
            (Vec2::splat(1100.0), Vec2::splat(-100.0)),
        ] {
            assert_eq!(
                frame.box_select_unit_ids_in_screen_rect(
                    Team::USA,
                    Mat4::IDENTITY,
                    Mat4::IDENTITY,
                    start,
                    end,
                    Vec2::splat(1000.0),
                ),
                expected,
                "box center ({x}, {y})"
            );
            assert_eq!(
                frame.garrisonable_building_ids_in_screen_rect(
                    Mat4::IDENTITY,
                    Mat4::IDENTITY,
                    start,
                    end,
                    Vec2::splat(1000.0),
                ),
                expected,
                "garrison center ({x}, {y})"
            );
        }
    }
}

#[test]
fn selection_consumers_preserve_player_order_and_fall_back_to_usable_rows() {
    use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("SelectionTest");
    template.set_health(100.0);
    let id = ObjectId(42);
    logic.add_object(Object::new(template, id, Team::USA));
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut primary = frame.objects.by_id(id).unwrap().clone();
    primary.selected = true;
    primary.selection.unselectable = false;
    primary.disables.disabled = true;
    primary.commands.command_set_name.clear();
    primary.commands.command_set_override = "Factory".into();
    let mut masked = primary.clone();
    masked.stealth.masked = true;
    let mut second = primary.clone();
    second.id = ObjectId(43);
    second.commands.command_set_name = "Repair".into();
    let other = second.id;
    frame.objects = vec![masked, second, primary].into();
    frame.selected = vec![id, other, id];
    assert_eq!(frame.selection_ids_for_consumers(), [id, other, id]);
    assert_eq!(frame.selected_command_set_names(), ["Factory", "Repair", "Factory"]);
    assert_eq!(frame.selected_command_set_name(), None);

    frame.selected = vec![ObjectId(99)];
    assert_eq!(frame.selection_ids_for_consumers(), [other, id]);
    frame.objects[1].construction.sold = true;
    assert_eq!(frame.selection_ids_for_consumers(), [id]);
}

#[test]
fn command_strip_uses_first_eligible_context_and_last_selected_display_row() {
    use crate::game_logic::{Object, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("First");
    template.set_health(100.0);
    let id = ObjectId(42);
    logic.add_object(Object::new(template, id, Team::USA));
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut first = frame.objects[0].clone();
    first.owner_player_id = Some(0);
    first.selection.unselectable = false;
    first.construction.under_construction = true;
    let mut last = first.clone();
    last.template_name = "Last".into();
    last.construction.under_construction = false;
    frame.objects = vec![first, last].into();
    frame.selected = vec![id];

    // Cold single lookup, then repeated IDs with the same warmed index.
    assert_eq!(frame.selected_unit_display_infos()[0].name, "Last");
    assert_eq!(
        frame.unit_command_buttons()[0].command_name,
        "Command_CancelConstruction"
    );
    frame.selected.push(id);
    let infos = frame.selected_unit_display_infos();
    assert_eq!(infos.len(), 2);
    assert!(infos.iter().all(|info| info.name == "Last"));

    // A masked last row invalidates the listed ID. Only an explicitly
    // selected fallback can bring the first row back into the strip.
    frame.objects[1].stealth.masked = true;
    assert!(frame.unit_command_buttons().is_empty());
    frame.objects[0].selected = true;
    assert_eq!(
        frame.unit_command_buttons()[0].command_name,
        "Command_CancelConstruction"
    );
}
