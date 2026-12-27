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
    logic.templates.insert("Ranger".into(), tu);
    let mut tb = ThingTemplate::new("WarFactory");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("WarFactory".into(), tb);
    let mut te = ThingTemplate::new("RedGuard");
    te.set_health(100.0);
    te.add_kind_of(KindOf::Infantry);
    te.add_kind_of(KindOf::Attackable);
    te.add_kind_of(KindOf::Selectable);
    logic.templates.insert("RedGuard".into(), te);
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
        o.construction_percent = 1.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.first_mobile_friendly_id(Team::USA), Some(u));
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(p));
    assert_eq!(frame.first_enemy_attackable_id(Team::USA), Some(e));
    assert_eq!(frame.count_mobile_friendlies(Team::USA), 1);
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
    logic.templates.insert("SalvageCrate".into(), salvage);
    let mut heal = ThingTemplate::new("HealCrate");
    heal.add_kind_of(KindOf::Crate)
        .add_kind_of(KindOf::Selectable)
        .set_health(1.0);
    logic.templates.insert("HealCrate".into(), heal);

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
        .host_money_crates
        .register_salvage_crate(salvage_id, 40);
    logic.host_money_crates.register_heal_crate(heal_id);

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
    assert!(salvage_obj.is_crate && salvage_obj.is_salvage_crate);
    assert!(heal_obj.is_crate && !heal_obj.is_salvage_crate);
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
    assert_eq!(frame.local_player_id, pid);
    assert_eq!(frame.local_team, host_team);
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
    logic.templates.insert("Ranger".into(), t);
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
    logic.templates.insert("HeroJet".into(), t);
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
    logic.templates.insert("Ranger".into(), t);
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
    logic.templates.insert("Ranger".into(), t);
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
    assert_eq!(enclosed.contained_by, Some(ObjectId(50)));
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
    logic.templates.insert("Ranger".into(), tu);
    let mut ts = ThingTemplate::new("WarFactory");
    ts.set_health(1000.0);
    ts.add_kind_of(KindOf::Structure);
    ts.add_kind_of(KindOf::Selectable);
    logic.templates.insert("WarFactory".into(), ts);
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
    logic.templates.insert("ScreenBoxUnit".into(), unit);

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
        .selection_radius = 10_000.0;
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
        .templates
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
    object.model_key = Some("ProbeBody".to_string());
    object.draw_models = vec![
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
        .direct_host_drawables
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
    logic.templates.insert("AmericaJetRaptor".into(), air);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .templates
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
    logic.templates.insert("Ranger".into(), t);
    let mut tb = ThingTemplate::new("MissileDefender");
    tb.set_health(100.0);
    tb.add_kind_of(KindOf::Infantry);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("MissileDefender".into(), tb);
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
        .templates
        .insert("AmericaInfantryRanger".into(), stock);
    let mut airf = ThingTemplate::new("AirF_HostTypeSelectRanger");
    airf.set_health(100.0);
    airf.add_kind_of(KindOf::Infantry);
    airf.add_kind_of(KindOf::Selectable);
    logic
        .templates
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
    logic.templates.insert("Ranger".into(), t);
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
    logic.templates.insert("AmericaFireBase".into(), fb);
    let mut ranger = ThingTemplate::new("Ranger");
    ranger.set_health(100.0);
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Selectable);
    logic.templates.insert("Ranger".into(), ranger);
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
    logic.templates.insert("Ranger".into(), ranger);
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks.set_health(1000.0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), barracks);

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
fn kind_of_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tw = ThingTemplate::new("Dozer");
    tw.set_health(200.0);
    tw.add_kind_of(KindOf::Vehicle);
    tw.add_kind_of(KindOf::Worker);
    tw.add_kind_of(KindOf::Selectable);
    logic.templates.insert("Dozer".into(), tw);
    let mut tr = ThingTemplate::new("SupplyDock");
    tr.set_health(1.0);
    tr.add_kind_of(KindOf::Harvestable);
    tr.add_kind_of(KindOf::Resource);
    logic.templates.insert("SupplyDock".into(), tr);
    let did = logic
        .create_object("Dozer", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("d");
    let rid = logic
        .create_object("SupplyDock", Team::Neutral, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("r");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let d = frame.objects.iter().find(|o| o.id == did).expect("dozer");
    assert!(PresentationFrame::object_has_kind(d, KindOf::Worker));
    assert!(PresentationFrame::object_has_kind(d, KindOf::Vehicle));
    assert!(PresentationFrame::object_has_kind(d, KindOf::Selectable));
    // declaration-order residual: Vehicle before Worker before Selectable
    assert!(d.kind_of.windows(2).all(|w| {
        use crate::game_logic::KindOf::*;
        let rank = |k: KindOf| match k {
            Structure => 0,
            Infantry => 1,
            Vehicle => 2,
            Aircraft => 3,
            Projectile => 4,
            Resource => 5,
            Selectable => 6,
            Attackable => 7,
            CommandCenter => 8,
            Worker => 9,
            _ => 99,
        };
        rank(w[0]) <= rank(w[1])
    }));
    let r = frame.objects.iter().find(|o| o.id == rid).expect("res");
    assert!(PresentationFrame::object_has_kind(r, KindOf::Harvestable));
    assert_eq!(frame.worker_objects().len(), 1);
    assert_eq!(frame.harvestable_objects().len(), 1);
}

#[test]
fn upgrades_object_type_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate, Weapon,
        host_mines::{HostMineData, HostMineKind},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Overlord");
    t.set_health(1200.0);
    t.add_kind_of(KindOf::Vehicle);
    logic.templates.insert("Overlord".into(), t);
    let id = logic
        .create_object("Overlord", Team::China, glam::Vec3::new(1.0, 0.0, 2.0))
        .expect("id");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.applied_upgrades.insert("Upgrade_ChinaChainGuns".into());
        obj.applied_upgrades.insert("Upgrade_Nationalism".into());
        obj.secondary_weapon = Some(Weapon {
            damage: 8.0,
            range: 150.0,
            min_range: 0.0,
            reload_time: 0.5,
            last_fire_time: 0.0,
            ammo: None,
            can_target_air: true,
            can_target_ground: true,
            ..Default::default()
        });
        obj.mine_data = Some(Box::new(HostMineData::new(HostMineKind::LandMine)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let o = frame.objects.iter().find(|r| r.id == id).expect("o");
    assert_eq!(o.object_type, PresentationObjectType::Vehicle);
    assert!(PresentationFrame::object_has_upgrade(
        o,
        "Upgrade_ChinaChainGuns"
    ));
    assert!(o.applied_upgrades.contains(&"Upgrade_Nationalism".into()));
    assert!(o.applied_upgrades.windows(2).all(|w| w[0] <= w[1]));
    assert!(o.has_secondary_weapon);
    assert!((o.secondary_weapon_range - 150.0).abs() < 0.01);
    assert!((o.secondary_weapon_damage - 8.0).abs() < 0.01);
    assert!(o.has_mine);
    assert_eq!(frame.upgraded_objects().len(), 1);
    assert_eq!(frame.mine_objects().len(), 1);
}

#[test]
fn special_power_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("ParticleUplink");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    logic.templates.insert("ParticleUplink".into(), t);
    let id = logic
        .create_object("ParticleUplink", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.special_power_ready = false;
        obj.special_power_cooldown = 180.0;
        obj.special_power_cooldown_remaining = 45.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let o = frame.objects.iter().find(|r| r.id == id).expect("o");
    assert!(!o.special_power_ready);
    assert!((o.special_power_cooldown - 180.0).abs() < 0.01);
    assert!((o.special_power_cooldown_remaining - 45.0).abs() < 0.01);
    let frac = PresentationFrame::special_power_cooldown_fraction(o);
    assert!((frac - 0.25).abs() < 0.01);
    assert!(frame.special_power_ready_objects().is_empty());
    if let Some(obj) = logic.host_object_mut(id) {
        obj.special_power_ready = true;
        obj.special_power_cooldown_remaining = 0.0;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    let o2 = frame2.objects.iter().find(|r| r.id == id).expect("o2");
    assert!(o2.special_power_ready);
    assert_eq!(frame2.special_power_ready_objects().len(), 1);
    assert_eq!(PresentationFrame::special_power_cooldown_fraction(o2), 0.0);
}

#[test]
fn local_player_freeze_from_host() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut t = ThingTemplate::new("LocalUnit");
    t.set_health(50.0);
    t.add_kind_of(KindOf::Infantry);
    logic.templates.insert("LocalUnit".into(), t);
    let _uid = logic
        .create_object("LocalUnit", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("u");
    let pid = 0u32;
    if let Some(p) = logic.get_player_mut(pid) {
        p.is_alive = true;
        p.resources.supplies = 12345;
        p.power_produced = 100;
        p.power_consumed = 55;
        p.radar_count = 2;
        p.radar_disabled = false;
        p.cash_bounty_percent = 0.1;
        p.unlocked_sciences.insert("SCIENCE_RedGuards".into());
        p.unlocked_sciences.insert("SCIENCE_CashBounty1".into());
        p.queued_upgrades
            .insert("Upgrade_AmericaAdvancedTraining".into());
        p.color_rgb = (10, 20, 30);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, pid).unwrap();
    assert_eq!(frame.local_player_id, pid);
    assert_eq!(frame.local_supplies, 12345);
    assert_eq!(frame.local_power, 100 - 55);
    assert_eq!(frame.local_power_produced, 100);
    assert_eq!(frame.local_power_consumed, 55);
    assert!(frame.local_is_alive);
    assert_eq!(frame.local_radar_count, 2);
    assert!(!frame.local_radar_disabled);
    assert!(frame.local_radar_active());
    assert!((frame.local_cash_bounty_percent - 0.1).abs() < 0.001);
    assert!(frame.local_has_science("SCIENCE_CashBounty1"));
    assert!(
        frame
            .local_unlocked_sciences
            .contains(&"SCIENCE_RedGuards".into())
    );
    assert!(
        frame
            .local_queued_upgrades
            .contains(&"Upgrade_AmericaAdvancedTraining".into())
    );
    assert_eq!(frame.local_color_rgb, (10, 20, 30));
    let ratio = frame.local_energy_ratio();
    assert!((ratio - (100.0 / 55.0)).abs() < 0.01);
}

#[test]
fn weapon_and_stealth_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("StealthScout");
    t.set_health(60.0);
    t.add_kind_of(KindOf::Infantry);
    logic.templates.insert("StealthScout".into(), t);
    let mut tb = ThingTemplate::new("Bunker");
    tb.set_health(300.0);
    tb.add_kind_of(KindOf::Structure);
    logic.templates.insert("Bunker".into(), tb);
    let uid = logic
        .create_object("StealthScout", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("u");
    let bid = logic
        .create_object("Bunker", Team::USA, glam::Vec3::new(8.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.weapon = Some(Weapon {
            damage: 12.0,
            range: 150.0,
            min_range: 0.0,
            reload_time: 1.0,
            last_fire_time: 0.0,
            ammo: None,
            can_target_air: false,
            can_target_ground: true,
            ..Default::default()
        });
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.status.attacking = true;
        obj.status.moving = false;
        obj.force_attack = true;
        obj.contained_by = Some(bid);
        obj.camo_stealth_look = 5;
        obj.detector.range = 300.0;
        obj.disguise.shown_template = Some("ChinaTroopCrawler".into());
        obj.disguise.shown_team = Some(Team::China);
        // Disguised clears effectively_stealthed
        obj.status.disguised = true;
    }
    // Enemy-view counterpart (C++ StealthUpdate.cpp:991-1007): a unit whose
    // controlling house is NOT allied with the local player draws the disguise
    // team color; the ally/self case above draws true colors.
    let eid = logic
        .create_object("StealthScout", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    if let Some(obj) = logic.host_object_mut(eid) {
        obj.status.disguised = true;
        obj.disguise.shown_template = Some("ChinaTroopCrawler".into());
        obj.disguise.shown_team = Some(Team::China);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let u = frame.objects.iter().find(|o| o.id == uid).expect("u");
    assert!(u.has_weapon);
    assert!((u.weapon_range - 150.0).abs() < 0.01);
    assert!((u.weapon_damage - 12.0).abs() < 0.01);
    assert!(u.stealthed);
    assert!(!u.detected);
    // disguised => not effectively stealthed
    assert!(!u.effectively_stealthed);
    assert!(u.attacking);
    assert!(u.force_attack);
    assert_eq!(u.contained_by, Some(bid));
    assert_eq!(u.camo_stealth_look, 5);
    assert!((u.detection_range - 300.0).abs() < 0.01);
    assert_eq!(u.disguise_as_template.as_deref(), Some("ChinaTroopCrawler"));
    assert_eq!(u.disguise_as_team, Some(Team::China));
    assert!(u.disguised);
    assert!((u.disguise_transition_opacity - 1.0).abs() < 0.01);
    // DISGUISED model condition residual bit 116.
    use crate::game_logic::host_enum_table_residual::MC_BIT_DISGUISED;
    assert_ne!(u.model_condition_bits & (1u128 << MC_BIT_DISGUISED), 0);
    // C++ StealthUpdate::changeVisualDisguise (StealthUpdate.cpp:991-1007):
    // controlling player is ALLIES with the local player → true colors;
    // neutrals and enemies see the disguise team color instead. The freeze
    // resolves the local house (player roster or default local house), so the
    // USA-owned disguised unit shows its true USA tint to the local viewer.
    assert_eq!(u.team_color, Team::USA.get_color());
    let e = frame.objects.iter().find(|o| o.id == eid).expect("e");
    assert!(e.disguised);
    assert_eq!(
        e.team_color,
        Team::China.get_color(),
        "enemy view uses disguise color"
    );
    assert_eq!(frame.attacking_units().len(), 1);
    assert_eq!(frame.contained_units().len(), 1);
    // pure stealth unit without disguise
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.status.disguised = false;
        obj.disguise.shown_template = None;
        obj.disguise.shown_team = None;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    let u2 = frame2.objects.iter().find(|o| o.id == uid).expect("u2");
    assert!(u2.effectively_stealthed);
    assert_eq!(frame2.effectively_stealthed_units().len(), 1);
}

#[test]
fn construction_and_veterancy_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, VeterancyLevel};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("VetUnit");
    t.set_health(80.0);
    t.add_kind_of(KindOf::Infantry);
    logic.templates.insert("VetUnit".into(), t);
    let mut tb = ThingTemplate::new("BuildMe");
    tb.set_health(200.0);
    tb.add_kind_of(KindOf::Structure);
    logic.templates.insert("BuildMe".into(), tb);
    let uid = logic
        .create_object("VetUnit", Team::USA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("u");
    let bid = logic
        .create_object("BuildMe", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.set_dozer_task_build_target(Some(bid));
        obj.experience.level = VeterancyLevel::Elite;
        obj.experience.current = 420.0;
    }
    if let Some(obj) = logic.host_object_mut(bid) {
        obj.status.under_construction = true;
        obj.construction_percent = 0.55;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let u = frame.objects.iter().find(|o| o.id == uid).expect("u");
    logic.host_object_mut(uid).unwrap().set_dozer_task_build_target(None);
    assert_eq!(u.dozer_build_target, Some(bid));
    assert_eq!(u.veterancy, PresentationVeterancy::Elite);
    assert!((u.experience_points - 420.0).abs() < 0.01);
    let b = frame.objects.iter().find(|o| o.id == bid).expect("b");
    assert!(b.under_construction);
    assert!((b.construction_percent - 0.55).abs() < 0.01);
    assert_eq!(frame.under_construction_objects().len(), 1);
    assert_eq!(frame.veteran_or_higher_units().len(), 1);
    let next = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    assert_eq!(next.objects.iter().find(|o| o.id == uid).unwrap().dozer_build_target, None);
}

#[test]
fn garrison_and_power_freeze_from_host() {
    use crate::game_logic::buildings::{BuildingData, BuildingType};
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("GarrBldg");
    t.set_health(300.0);
    t.add_kind_of(KindOf::Structure);
    logic.templates.insert("GarrBldg".into(), t);
    let id = logic
        .create_object("GarrBldg", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(obj) = logic.host_object_mut(id) {
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.garrisoned_units = vec![ObjectId(10), ObjectId(11)];
        bd.max_garrison = 5;
        obj.building_data = Some(Box::new(bd));
        obj.power_provided = 10;
        obj.power_consumed = 3;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.garrisoned_units, vec![ObjectId(10), ObjectId(11)]);
    assert_eq!(ro.max_garrison, 5);
    assert_eq!(ro.power_provided, 10);
    assert_eq!(ro.power_consumed, 3);
    assert_eq!(frame.garrisoned_structures().len(), 1);
    assert_eq!(frame.net_power_from_objects(), 7);
}

#[test]
fn production_upgrade_queue_freezes_is_upgrade_and_ratio() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_FLASHBANG;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    logic.add_player(player);
    let mut bar = ThingTemplate::new("TestBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("TestBarracks".into(), bar);
    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
            crate::game_logic::buildings::BuildingType::Barracks,
        )));
    }
    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();
    // Partial research progress residual (half of residual 1-frame ≈ tiny).
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(bd) = o.building_data.as_mut() {
            if let Some(item) = bd.production_queue.first_mut() {
                item.progress = item.total_time * 0.5;
            }
        }
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame
        .objects
        .iter()
        .find(|o| o.id == bid)
        .expect("barracks ro");
    assert_eq!(ro.production_queue.len(), 1);
    assert!(ro.production_queue[0].is_upgrade, "upgrade residual");
    assert!(
        ro.production_queue[0]
            .template_name
            .eq_ignore_ascii_case(UPGRADE_AMERICA_FLASHBANG)
    );
    assert!((ro.production_queue[0].progress_ratio - 0.5).abs() < 0.01);
    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.build_queue.iter().any(|e| {
            e.template_name
                .eq_ignore_ascii_case(UPGRADE_AMERICA_FLASHBANG)
                && (e.percent_complete - 0.5).abs() < 0.01
        }),
        "build queue strip freezes upgrade ratio"
    );
}

#[test]
fn production_queue_freezes_from_building_data() {
    use crate::game_logic::buildings::{BuildingData, BuildingType, ProductionItem};
    use crate::game_logic::{KindOf, Resources, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("ProdBldg");
    t.set_health(200.0);
    t.display_name = "Factory".into();
    t.energy_production = Some(-10);
    t.build_time = 22.;
    t.add_kind_of(KindOf::Structure);
    t.production_exit_metadata = Some(crate::game_logic::ProductionExitMetadata {
        style: crate::game_logic::ProductionExitStyle::Default,
        unit_create_point: [0.0; 3],
        natural_rally_point: [0.0; 3],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ProdBldg".into(), t);
    let id = logic
        .create_object("ProdBldg", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(id) {
        let mut bd = BuildingData::new(BuildingType::Barracks);
        bd.production_queue.push(ProductionItem {
            runtime_entry_identity: 0,
            template_name: "Ranger".into(),
            progress: 0.4,
            total_time: 10.0,
            construction_frames: 0,
            cost: Resources {
                supplies: 150,
                power: 0,
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: crate::game_logic::buildings::ProductionKind::Unit,
        });
        bd.rally_point = Some(glam::Vec3::new(12.0, 0.0, 3.0));
        obj.building_data = Some(Box::new(bd));
        obj.set_guard_position_data(Some(glam::Vec3::new(1.0, 0.0, 1.0)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.production_queue.len(), 1);
    assert_eq!(ro.production_queue[0].template_name, "Ranger");
    #[cfg(gpui_menu_native)]
    {
        assert!(ro.can_repeat_production && ro.can_reorder_production);
        let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(std::sync::Arc::ptr_eq(&frame.hud_templates, &next.hud_templates));
        logic.templates.get_mut("ProdBldg").unwrap().display_name = "New factory".into();
        logic.invalidate_build_facility_template_names_cache();
        let updated = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(updated.hud_templates["ProdBldg"].label, "New factory");
        let old = &frame.hud_templates["ProdBldg"];
        assert_eq!((old.label.as_str(), old.energy, old.seconds), ("Factory", Some(-10), 22.));
    }
    assert!((ro.production_queue[0].progress - 0.4).abs() < 0.01);
    assert_eq!(ro.production_queue[0].cost_supplies, 150);
    assert!(!ro.production_queue[0].is_upgrade);
    assert!((ro.production_queue[0].progress_ratio - 0.04).abs() < 0.001);
    assert_eq!(ro.rally_point, Some(glam::Vec3::new(12.0, 0.0, 3.0)));
    assert_eq!(ro.guard_position, Some(glam::Vec3::new(1.0, 0.0, 1.0)));
    assert_eq!(frame.structures_with_production().len(), 1);

    let mut frame = frame;
    frame.objects.iter_mut().find(|object| object.id == id).unwrap().selected = true;
    assert!(frame.unit_render_inputs().iter().all(|input| input.template_name != "RallyPointMarker"));
    let markers = frame.rally_point_marker_inputs();
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0].position, glam::Vec3::new(12.0, 0.0, 3.0));
    assert!(!markers[0].drawable_shroud.lifetime.is_direct_host_object());
}

#[test]
fn move_destination_freezes_from_host_movement() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = crate::game_logic::ThingTemplate::new("MoveDestU");
    t.set_health(40.0);
    t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic.templates.insert("MoveDestU".into(), t);
    let id = logic
        .create_object(
            "MoveDestU",
            crate::game_logic::Team::USA,
            glam::Vec3::new(1.0, 0.0, 1.0),
        )
        .expect("u");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.movement.target_position = Some(glam::Vec3::new(9.0, 0.0, 4.0));
        obj.target = Some(crate::game_logic::ObjectId(99));
        obj.movement.set_path_coords(vec![
            glam::Vec3::new(1.0, 0.0, 1.0),
            glam::Vec3::new(9.0, 0.0, 4.0),
        ]);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.move_destination, Some(glam::Vec3::new(9.0, 0.0, 4.0)));
    assert_eq!(ro.attack_target, Some(crate::game_logic::ObjectId(99)));
    assert_eq!(ro.path_waypoints.len(), 2);
}

#[test]
fn projectiles_freeze_from_combat_system() {
    let mut logic = crate::game_logic::GameLogic::new();
    let weapon = crate::game_logic::Weapon::default();
    let pid = logic.combat_system_mut().fire_projectile(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(100.0, 0.0, 0.0),
        &weapon,
        crate::game_logic::ObjectId(1),
        Some(crate::game_logic::ObjectId(2)),
        200.0,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.projectiles.iter().any(|p| p.id == pid),
        "expected projectile {pid:?} in {:?}",
        frame.projectiles.iter().map(|p| p.id).collect::<Vec<_>>()
    );
    assert!(
        frame
            .projectiles
            .iter()
            .any(|p| (p.target_position.x - 100.0).abs() < 0.1),
        "target pos frozen"
    );
}

#[test]
fn combat_damage_does_not_spawn_floating_text() {
    // C++ addFloatingText is cash-only. DamageApplied stays an event, not a floater.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.health_events.clear_damage();
    let target = super::admit_health_fixture_objects(&mut logic, 11);
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.take_damage_from(25.0, Some(crate::game_logic::ObjectId(1)), 0, events);
    assert_eq!(object.health.current, 75.0);
    let _ = logic.health_events.drain_damage();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .floating_texts
            .iter()
            .all(|t| !matches!(t.kind, PresentationFloatingTextKind::CombatDamage)),
        "retail addFloatingText is cash-only, no CombatDamage -N: {:?}",
        frame
            .floating_texts
            .iter()
            .map(|t| (&t.kind, &t.text))
            .collect::<Vec<_>>()
    );
}

#[test]
fn damage_applied_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.health_events.clear_damage();
    let target = super::admit_health_fixture_objects(&mut logic, 8);
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.take_damage_from(12.5, Some(crate::game_logic::ObjectId(1)), 0, events);
    assert_eq!(object.health.current, 87.5);
    let _ = logic.health_events.drain_damage();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::DamageApplied {
                    target,
                    amount,
                    destroyed: false,
                    ..
                } if target.0 == 8 && (*amount - 12.5).abs() < 0.01
            )
        }),
        "expected DamageApplied: {:?}",
        frame.events
    );
}

#[test]
fn move_ordered_freezes_only_completed_observations_from_its_producing_world() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut other = crate::game_logic::GameLogic::new();
    let unit = crate::game_logic::ObjectId(4);
    logic
        .movement_events
        .record(7, unit, Some([10.0, 0.0, 20.0]));
    let session = logic.movement_events.session().clone();
    let _ = logic.movement_events.drain_for_host_boundary();
    // A same-thread world cannot consume the producer's completed output.
    let foreign = PresentationFrame::try_build_from_logic(&mut other, 0).unwrap();
    assert!(
        !foreign
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. }))
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|event| matches!(
            event,
            PresentationEvent::MoveOrdered {
                unit: observed, destination, session: observed_session, logic_frame, sequence,
            } if *observed == unit && *destination == [10.0, 0.0, 20.0]
                && *observed_session == session && *logic_frame == 7 && *sequence == 1
        )),
        "expected producing-world MoveOrdered: {:?}",
        frame.events
    );
    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !next
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. }))
    );
    logic
        .movement_events
        .record(8, unit, Some([30.0, 0.0, 40.0]));
    let unfinished = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !unfinished
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. })),
        "presentation must not finish a pending simulation operation"
    );
    assert!(logic.movement_events.has_pending(unit));
}

#[test]
fn attack_targeted_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.attack_events.record(
        crate::game_logic::ObjectId(2),
        crate::game_logic::ObjectId(5),
    );
    logic.attack_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::AttackTargeted {
                    attacker,
                    target: Some(t)
                } if attacker.0 == 2 && t.0 == 5
            )
        }),
        "expected AttackTargeted: {:?}",
        frame.events
    );
}

#[test]
fn owner_changed_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.ownership_events.record(
        crate::game_logic::ObjectId(7),
        crate::game_logic::Team::China,
        None,
    );
    logic.ownership_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::OwnerChanged {
                    id,
                    team: crate::game_logic::Team::China
                } if id.0 == 7
            )
        }),
        "expected OwnerChanged: {:?}",
        frame.events
    );
}

#[test]
fn production_complete_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.production_events.record_complete(
        crate::game_logic::ObjectId(1),
        "TestRanger",
        crate::game_logic::ObjectId(9),
    );
    logic.production_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::ProductionComplete {
                    producer,
                    template,
                    spawned
                } if producer.0 == 1 && spawned.0 == 9 && template == "TestRanger"
            )
        }),
        "expected ProductionComplete: {:?}",
        frame.events
    );
}

#[test]
fn presentation_feeds_shake_skybox_superweapon() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_screen_shake(2);
    logic.queue_pending_screen_shake(5);
    logic.set_script_skybox_enabled_for_test(true);
    logic.set_script_superweapon_display_enabled_for_test(false);
    logic.set_script_named_timer_display_shown_for_test(true);
    logic.hide_script_superweapon_object_for_test(crate::game_logic::ObjectId(42));

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.screen_shakes.contains(&2));
    assert!(frame.screen_shakes.contains(&5));
    assert!(frame.script_skybox_enabled);
    assert!(!frame.superweapon_display_enabled);
    assert!(frame.named_timer_display_shown);
    assert!(frame.superweapon_hidden_objects.contains(&42));

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.screen_shakes.contains(&5));
    assert!(ui.script_skybox_enabled);
    assert!(!ui.superweapon_display_enabled);
    assert!(ui.named_timer_display_shown);
    assert!(ui.superweapon_hidden_objects.contains(&42));
}

#[test]
fn presentation_feeds_camera_controls() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_camera_zoom(0.55, 1.5);
    logic.queue_pending_camera_zoom_reset();
    logic.queue_pending_camera_pitch(-0.2, 0.8);
    logic.queue_pending_camera_rotate(1.0, 2.0);
    logic.queue_pending_camera_look_toward(glam::Vec3::new(10.0, 0.0, 20.0), 1.0);
    logic.set_pending_camera_look_toward_reverse_rotation(true);
    logic.queue_pending_camera_slave_enable("AmericaSpyDrone", "Bone01");
    logic.upsert_script_named_timer("TimerA", "00:30", true);
    logic.set_script_cameo_flash("Command_AmericaRanger", 3);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.camera_zoom, Some((0.55, 1.5)));
    assert!(frame.camera_zoom_reset);
    assert_eq!(frame.camera_pitch, Some((-0.2, 0.8)));
    assert_eq!(frame.camera_rotate, Some((1.0, 2.0)));
    assert_eq!(frame.camera_look_toward, Some([10.0, 0.0, 20.0]));
    assert!(frame.camera_look_toward_reverse_rotation);
    assert_eq!(
        frame
            .camera_slave_enable
            .as_ref()
            .map(|(t, b)| (t.as_str(), b.as_str())),
        Some(("AmericaSpyDrone", "Bone01"))
    );
    assert!(!frame.camera_slave_disable);
    // C++ W3DView::cameraDisableSlaveMode clears the active latch immediately.
    // The pending observation must reflect the latest admitted request, not
    // resurrect an earlier enable merely to preserve an obsolete queue mirror.
    logic.queue_pending_camera_slave_disable();
    let disabled = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(disabled.camera_slave_disable);
    assert!(disabled.camera_slave_enable.is_none());
    assert!(logic.session_view.camera.camera_slave_mode.is_none());
    assert!(
        frame
            .named_timers
            .iter()
            .any(|(n, t, c)| n == "TimerA" && t == "00:30" && *c)
    );
    assert!(
        frame
            .cameo_flash
            .iter()
            .any(|(b, c)| b == "Command_AmericaRanger" && *c == 3)
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.camera_zoom, Some((0.55, 1.5)));
    assert!(ui.camera_zoom_reset);
    assert!(ui.named_timers.iter().any(|(n, _, _)| n == "TimerA"));
    assert!(
        ui.cameo_flash
            .iter()
            .any(|(b, c)| b.contains("Ranger") && *c == 3)
    );
}

#[test]
fn presentation_feeds_script_camera() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.set_script_time_frozen_for_test(true);
    logic.queue_pending_script_fps_limit(15);
    logic.queue_pending_view_guardband(0.25, -0.10);
    logic.queue_pending_camera_focus(glam::Vec3::new(100.0, 0.0, 200.0));
    logic.queue_pending_camera_bw_mode(true, 30);
    logic.queue_pending_camera_shaker(glam::Vec3::new(40.0, 3.0, -80.0), 2.5, 0.4, 120.0);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.script_time_frozen);
    assert!(frame.time_frozen_for_simulation);
    assert_eq!(frame.script_fps_limit, Some(15));
    assert_eq!(frame.view_guardband, Some((0.25, -0.10)));
    assert_eq!(frame.camera_focus, Some([100.0, 0.0, 200.0]));
    assert_eq!(frame.camera_bw_mode, Some((true, 30)));
    assert!(
        frame
            .camera_shakers
            .iter()
            .any(|(pos, a, d, r)| (pos[0] - 40.0).abs() < 1e-5
                && (pos[1] - 3.0).abs() < 1e-5
                && (pos[2] + 80.0).abs() < 1e-5
                && (*a - 2.5).abs() < 1e-5
                && (*d - 0.4).abs() < 1e-5
                && (*r - 120.0).abs() < 1e-5)
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.script_time_frozen);
    assert!(ui.time_frozen_for_simulation);
    assert_eq!(ui.script_fps_limit, Some(15));
    assert_eq!(ui.view_guardband, Some((0.25, -0.10)));
    assert_eq!(ui.camera_focus, Some([100.0, 0.0, 200.0]));
    assert_eq!(ui.camera_bw_mode, Some((true, 30)));
    assert!(!ui.camera_shakers.is_empty());
}

#[test]
fn presentation_feeds_media_queue() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_movie("EALogo.bik");
    logic.queue_pending_radar_movie("RadarIntro.bik");
    logic.queue_pending_music_stop();
    logic.queue_pending_popup_message("General, hold the line!");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.pending_movie.as_deref(), Some("EALogo.bik"));
    assert_eq!(frame.pending_radar_movie.as_deref(), Some("RadarIntro.bik"));
    assert!(frame.pending_music_stop);
    assert!(
        frame
            .pending_popup_messages
            .iter()
            .any(|m| m.message.contains("hold the line"))
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.pending_movie.as_deref(), Some("EALogo.bik"));
    assert_eq!(ui.pending_radar_movie.as_deref(), Some("RadarIntro.bik"));
    assert!(ui.pending_music_stop);
    assert!(
        ui.pending_popup_messages
            .iter()
            .any(|m| m.contains("hold the line"))
    );
}

#[test]
fn presentation_feeds_mission_objectives() {
    use crate::game_logic::{Player, Team};
    use crate::ui::objectives::{ObjectiveCategory, ObjectiveDisplay, ObjectiveStatus};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "ObjP", true));
    logic.upsert_mission_objective(ObjectiveDisplay {
        id: Some("OBJ_HOLD".into()),
        title: "Hold the ridge".into(),
        description: "Defend until reinforcements arrive.".into(),
        status: ObjectiveStatus::Active,
        progress: Some((1, 3)),
        category: ObjectiveCategory::Primary,
    });
    logic.upsert_mission_objective(ObjectiveDisplay {
        id: Some("OBJ_SCOUT".into()),
        title: "Scout the pass".into(),
        description: "Reveal the northern FOW.".into(),
        status: ObjectiveStatus::Completed,
        progress: None,
        category: ObjectiveCategory::Secondary,
    });

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .objectives
            .iter()
            .any(|o| o.title.contains("Hold the ridge") && o.status == ObjectiveStatus::Active),
        "objectives: {:?}",
        frame.objectives
    );
    assert!(
        frame
            .objectives
            .iter()
            .any(|o| o.id.as_deref() == Some("OBJ_SCOUT"))
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.objectives.len(), frame.objectives.len());
    assert!(
        ui.objectives
            .iter()
            .any(|o| o.title.contains("Hold the ridge"))
    );
    assert!(ui.objectives.iter().any(|o| {
        o.id.as_deref() == Some("OBJ_SCOUT") && o.status == ObjectiveStatus::Completed
    }));
}

#[test]
fn presentation_feeds_script_and_cinematic_ui() {
    use crate::game_logic::{Player, Team};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "ScriptP", true));
    if let Some(p) = logic.get_player_mut(0) {
        p.radar_count = 1;
        p.radar_disabled = false;
    }
    logic.push_script_ui_message("Objective updated: Hold the ridge");
    logic.set_cinematic_letterbox(true);
    logic.set_cinematic_text(Some("Incoming transmission...".into()));
    logic.set_military_caption(Some("General: Hold the line!".into()));
    logic.set_radar_forced(true);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .script_messages
            .iter()
            .any(|m| m.contains("Hold the ridge"))
    );
    assert!(frame.cinematic_letterbox);
    assert_eq!(
        frame.cinematic_text.as_deref(),
        Some("Incoming transmission...")
    );
    assert_eq!(
        frame.military_caption.as_deref(),
        Some("General: Hold the line!")
    );
    assert!(frame.radar_forced);
    assert!(frame.radar_ui_enabled);

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.script_messages
            .iter()
            .any(|m| m.contains("Hold the ridge"))
    );
    assert!(ui.cinematic_letterbox);
    assert_eq!(
        ui.cinematic_text.as_deref(),
        Some("Incoming transmission...")
    );
    assert_eq!(
        ui.military_caption.as_deref(),
        Some("General: Hold the line!")
    );
    assert!(ui.radar_forced);
    assert!(ui.radar_enabled);

    // InGameUI.cpp:4039 removes the previous caption before replacement.
    // Reusing the UI state must also clear expired messages and cinematic text.
    logic.set_military_caption(None);
    logic.set_cinematic_text(None);
    let mut next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    next.script_messages.clear();
    next.apply_to_ui_state(&mut ui);
    assert!(ui.script_messages.is_empty());
    assert!(ui.cinematic_text.is_none());
    assert!(ui.military_caption.is_none());
    assert!(frame.military_caption.is_some());
}

#[test]
fn presentation_feeds_radar_into_ui_state() {
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_radar_message_at(
        "Enemy spotted north",
        Vec3::new(100.0, 0.0, 200.0),
        crate::game_logic::radar_notifications::RadarKind::Attack,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.events.iter().any(|e| {
        matches!(
            e,
            PresentationEvent::RadarMessage {
                text,
                kind: 1,
                position,
                ..
            } if text.contains("Enemy") && (position.x - 100.0).abs() < 0.1
        )
    }));

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.radar_messages.iter().any(|m| m.contains("Enemy")),
        "radar text: {:?}",
        ui.radar_messages
    );
    assert!(
        ui.radar_events
            .iter()
            .any(|e| e.kind == crate::ui::RadarPingKind::Attack),
        "radar events: {:?}",
        ui.radar_events
    );
    assert!(
        ui.radar_pings
            .iter()
            .any(|p| (p.position.x - 100.0).abs() < 0.1),
        "radar pings: {:?}",
        ui.radar_pings
    );
    assert_eq!(ui.last_radar_ping.map(|p| p.x), Some(100.0));
}

#[test]
fn sold_status_freezes_into_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.build_cost.supplies = 800;
    logic.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
    }
    assert!(logic.start_sell_object(id).unwrap());
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame
        .objects
        .iter()
        .find(|o| o.id == id)
        .expect("renderable");
    assert!(ro.sold, "sold residual must freeze");
    assert!(ro.unselectable, "unselectable residual must freeze");
    assert!(
        (ro.model_condition_bits
            & (1u128
                << crate::game_logic::host_enum_table_residual::partially_constructed_model_bit()))
            != 0
    );
}

#[test]
fn reconstructing_freezes_into_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.templates.insert("GLABarracks".into(), st);
    let id = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = true;
        o.status.reconstructing = true;
        o.rebuild_hole.present = false;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.reconstructing);
    assert!(ro.under_construction);
}

#[test]
fn production_door_opening_freezes_into_presentation() {
    use crate::game_logic::game_logic::GameLogic;
    use crate::game_logic::host_enum_table_residual::{
        door_1_opening_model_bit, host_model_condition_has,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaBarracks");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("AmericaBarracks".into(), st);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.start_production_door_cycle(0);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.production_door_phase, 1);
    assert!(host_model_condition_has(
        ro.model_condition_bits,
        door_1_opening_model_bit()
    ));
    // UnitRenderInput also freezes bits.
    let uri = frame.unit_render_inputs();
    if let Some(u) = uri.iter().find(|u| u.id == id) {
        assert!(host_model_condition_has(
            u.model_condition_bits,
            door_1_opening_model_bit()
        ));
        assert_eq!(u.production_door_phase, 1);
    }
}

#[test]
fn construction_complete_freezes_into_presentation_events() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic
        .construction_events
        .record(crate::game_logic::ObjectId(42), "TestBarracks");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::ConstructionComplete {
                    id,
                    template
                } if id.0 == 42 && template == "TestBarracks"
            )
        }),
        "expected ConstructionComplete: {:?}",
        frame.events
    );
    // drained
    assert!(logic.construction_events.pending().is_empty());
}

#[test]
fn radar_messages_freeze_into_presentation_events() {
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_radar_message_at(
        "Test radar ping",
        Vec3::ZERO,
        crate::game_logic::radar_notifications::RadarKind::Generic,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::RadarMessage { text, .. } if text.contains("Test radar")
            )
        }),
        "expected RadarMessage in presentation events: {:?}",
        frame.events
    );
}

#[test]
fn production_preview_follows_visible_selection_and_clears_when_deselected() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut builder = ThingTemplate::new("AmericaVehicleDozer");
    builder
        .set_health(100.)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Vehicle);
    world.templates.insert(builder.name.clone(), builder);
    let mut plant = ThingTemplate::new("AmericaPowerPlant");
    plant.set_health(500.).add_kind_of(KindOf::Structure);
    world.templates.insert(plant.name.clone(), plant);
    let mut scout = ThingTemplate::new("Scout");
    scout.set_health(50.).add_kind_of(KindOf::Infantry);
    world.templates.insert(scout.name.clone(), scout);
    let build = world
        .create_object_for_player("AmericaVehicleDozer", 0, Vec3::ZERO)
        .unwrap();
    let scout = world
        .create_object_for_player("Scout", 0, Vec3::X * 50.)
        .unwrap();

    world.get_player_mut(0).unwrap().selected_objects = vec![build];
    let active = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(active.can_make_producer_id, Some(build.0));
    assert_eq!(active.can_make_cameos[0].template_name, "AmericaPowerPlant");
    let missing = &active.can_make_cameos[1];
    assert_eq!(missing.template_name, "AmericaBarracks");
    assert!(!missing.available);
    assert_eq!(missing.can_make, world.can_make_unit(build, "AmericaBarracks"));

    for selection in [vec![], vec![scout], vec![build]] {
        let hidden = selection.contains(&build);
        world
            .host_object_mut(build)
            .unwrap()
            .set_drawable_hidden(hidden);
        world.get_player_mut(0).unwrap().selected_objects = selection;
        let next = PresentationFrame::try_publish_into(
            &mut world,
            0,
            None,
            false,
            Default::default(),
            Some(&active),
        )
        .unwrap();
        assert_eq!(next.can_make_producer_id, None);
        assert!(next.can_make_cameos.is_empty());
        assert!(!next.selected.contains(&build));
    }
    assert_eq!(active.can_make_producer_id, Some(build.0));
}

#[test]
fn production_preview_bounds_legacy_candidates_without_a_command_set() {
    use crate::game_logic::{BuildingData, BuildingType};
    let mut world = GameLogic::new();
    let mut factory = ThingTemplate::new("LegacyBarracks");
    factory.set_health(100.).add_kind_of(KindOf::Structure);
    world.templates.insert(factory.name.clone(), factory);
    for n in (0..48).rev() {
        let mut soldier = ThingTemplate::new(&format!("Soldier{n:02}"));
        soldier.set_health(100.).add_kind_of(KindOf::Infantry);
        world.templates.insert(soldier.name.clone(), soldier);
    }
    let id = world
        .create_object("LegacyBarracks", Team::USA, Vec3::ZERO)
        .unwrap();
    let factory = world.host_object_mut(id).unwrap();
    factory.status.selected = true;
    factory.status.under_construction = false;
    factory.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.can_make_producer_id, Some(id.0));
    assert_eq!(frame.can_make_cameos.len(), 32);
    for (n, cameo) in frame.can_make_cameos.iter().enumerate() {
        assert_eq!(cameo.template_name, format!("Soldier{n:02}"));
        assert_eq!(
            cameo.can_make,
            world.can_make_unit(id, &cameo.template_name)
        );
    }
}

#[test]
fn production_preview_uses_only_the_effective_command_set_in_slot_order() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    use crate::game_logic::{BuildingData, BuildingType};

    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("AmericaBarracks")
                .kind_of("STRUCTURE SELECTABLE")
                .health(1000.)
                .field("CommandSet = TrainSquad"),
            FixtureObject::new("Scout").kind_of("INFANTRY").health(50.),
            FixtureObject::new("Medic").kind_of("INFANTRY").health(50.),
            FixtureObject::new("AmericaInfantryRanger")
                .kind_of("INFANTRY")
                .health(50.),
        ],
        &[],
        "CommandButton TrainScout\n Command = UNIT_BUILD\n Object = Scout\nEnd\n\
         CommandButton TrainMedic\n Command = UNIT_BUILD\n Object = Medic\nEnd\n\
         CommandButton Halt\n Command = STOP\nEnd\n\
         CommandSet TrainSquad\n 1 = TrainScout\n 3 = TrainMedic\n 5 = TrainScout\nEnd\n\
         CommandSet NoTraining\n 1 = Halt\nEnd\n",
    );
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let id = world
        .create_object_for_player("AmericaBarracks", 0, Vec3::ZERO)
        .unwrap();
    let barracks = world.host_object_mut(id).unwrap();
    barracks.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    barracks.status.under_construction = false;
    world.get_player_mut(0).unwrap().selected_objects = vec![id];
    let active = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(active.can_make_producer_id, Some(id.0));
    assert!(
        active
            .can_make_cameos
            .iter()
            .map(|c| c.template_name.as_str())
            .eq(["Scout", "Medic"])
    );
    for c in &active.can_make_cameos {
        assert_eq!(c.can_make, world.can_make_unit(id, &c.template_name));
    }

    world
        .host_object_mut(id)
        .unwrap()
        .set_command_set_override(Some("NoTraining".into()));
    let paused = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(paused.can_make_cameos.is_empty());
    assert_eq!(active.can_make_cameos.len(), 2);
}

#[test]
fn infantry_pose_storage_is_sparse_and_preserves_a_falling_soldier() {
    let mut world = GameLogic::new();
    let mut soldier = ThingTemplate::new("Rifleman");
    soldier.set_health(100.).add_kind_of(KindOf::Infantry);
    world.templates.insert(soldier.name.clone(), soldier);
    for n in 0..64 {
        world
            .create_object("Rifleman", Team::USA, Vec3::X * n as f32)
            .unwrap();
    }
    let standing = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(standing.objects.len(), 64);
    assert_eq!(standing.object_poses.capacity(), 0);
    let id = standing.objects[17].id;
    let (soldier, partition) = world.host_object_and_partition_mut(id).unwrap();
    let pose = soldier.get_transform_matrix() * glam::Mat4::from_rotation_x(0.5);
    soldier.set_transform_matrix_with_partition_owner(pose, 1, &mut Default::default(), partition);
    let falling = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&standing),
    )
    .unwrap();
    assert_eq!(falling.object_poses.len(), 1);
    assert_eq!(falling.object_poses[&id].matrix(), pose);
    assert!(standing.object_poses.is_empty());
}

#[test]
fn production_preview_skips_a_same_faction_rival_after_capture() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Rival", false));
    let mut template = ThingTemplate::new("Builder");
    template.set_health(100.);
    template.add_kind_of(KindOf::Dozer).add_kind_of(KindOf::Vehicle);
    world.templates.insert("Builder".into(), template);
    let mine = world.create_object_for_player("Builder", 0, glam::Vec3::ZERO).unwrap();
    let rival = world.create_object_for_player("Builder", 1, glam::Vec3::X * 10.).unwrap();
    world.get_player_mut(0).unwrap().selected_objects = vec![rival, mine];
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.can_make_producer_id, Some(mine.0));
    world.host_object_mut(mine).unwrap().owner_player_id = Some(1);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.can_make_producer_id, None);
    assert!(frame.can_make_cameos.is_empty());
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
    logic.templates.insert("Ranger".into(), t);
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
    logic.templates.insert("NdcBoundaryBoxUnit".into(), unit);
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
    template.garrison_contain_max = Some(4);
    logic
        .templates
        .insert("FrustumEdgeGarrison".into(), template);
    let id = logic
        .create_object("FrustumEdgeGarrison", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.objects.len(), 1);
    assert_eq!(frame.objects[0].max_garrison, 4);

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
fn construction_completion_refreshes_owned_control_bar_without_another_tick() {
    // DozerAIUpdate.cpp completion marks ControlBar dirty. Main supplies a fresh
    // immutable view of the completed owner at that same observation boundary.
    fn session() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let mut template = ThingTemplate::new("OwnedFactory");
        template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        template.energy_production = Some(20);
        logic.templates.insert("OwnedFactory".into(), template);
        let id = logic
            .create_object_under_construction("OwnedFactory", Team::USA, Vec3::ZERO)
            .unwrap().expect("ObjectId");
        logic.host_object_mut(id).unwrap().status.selected = true;
        logic.get_player_mut(0).unwrap().selected_objects = vec![id];
        (logic, id)
    }
    let (mut a, id) = session();
    let (mut b, peer) = session();
    assert_eq!(id, peer);
    let before = PresentationFrame::try_build_from_logic(&mut a, 0).unwrap();
    assert_eq!(
        before.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
    assert_eq!(before.local_power_produced, 0);
    let frame = a.frame;
    let _ = a.notify_structure_construction_complete(id);
    assert_eq!(a.frame, frame);
    let after = PresentationFrame::try_build_from_logic(&mut a, 0).unwrap();
    assert_eq!(after.local_power_produced, 20);
    assert!(
        !after
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .under_construction
    );
    assert!(
        !after
            .populate_command_set_strip()
            .iter()
            .any(|button| button.command_name == "Command_CancelConstruction")
    );
    assert_eq!(
        before.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
    let other = PresentationFrame::try_build_from_logic(&mut b, 0).unwrap();
    assert_eq!(other.local_power_produced, 0);
    assert_eq!(
        other.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
}

#[test]
fn construction_completion_capture_does_not_consume_same_id_peer_output() {
    let mut owner = crate::game_logic::GameLogic::new();
    let mut peer = crate::game_logic::GameLogic::new();
    let id = crate::game_logic::ObjectId(42);
    owner.construction_events.record(id, "OwnerBarracks");
    peer.construction_events.record(id, "PeerBarracks");
    let owner_frame = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(owner_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { id: got, template } if *got == id && template == "OwnerBarracks")));
    assert!(!owner_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { template, .. } if template == "PeerBarracks")));
    assert!(peer.construction_events.has_pending(id));
    assert!(!owner.construction_events.has_pending(id));
    let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert!(peer_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { id: got, template } if *got == id && template == "PeerBarracks")));
    assert!(!peer.construction_events.has_pending(id));
    let next_owner = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(
        !next_owner
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::ConstructionComplete { .. }))
    );
}

#[test]
fn construction_completion_output_is_not_replayed_after_snapshot_restore() {
    let mut source = crate::game_logic::GameLogic::new();
    source
        .construction_events
        .record(crate::game_logic::ObjectId(42), "CompletedBeforeSave");
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let mut restored = crate::game_logic::GameLogic::new();
    restored
        .construction_events
        .record(crate::game_logic::ObjectId(7), "PreviousMatch");
    crate::save_load::snapshot::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut restored, 0).unwrap();
    assert!(
        !frame
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::ConstructionComplete { .. }))
    );
    assert!(
        source
            .construction_events
            .has_pending(crate::game_logic::ObjectId(42))
    );
}

#[test]
fn incremental_publish_reuses_survivors_after_a_retirement_and_checks_reused_ids() {
    use crate::game_logic::Object;
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.).add_kind_of(KindOf::Infantry);
    let unit = |id| Object::new(template.clone(), ObjectId(id), Team::USA);
    for id in [3, 7, 9] {
        world.add_object(unit(id));
    }
    let original = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    world.destroy_object(ObjectId(3)).unwrap();
    world.process_destroy_list();
    let survivors = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&original),
    )
    .unwrap();
    assert_eq!(survivors.objects.len(), 2);
    for (old, next) in original.objects[1..].iter().zip(&survivors.objects) {
        assert!(next.shares_payload_with(old));
    }

    world.add_object(unit(3));
    let renewed = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&original),
    )
    .unwrap();
    assert_eq!(renewed.objects[0].id, ObjectId(3));
    assert!(!renewed.objects[0].shares_payload_with(&original.objects[0]));
    let fresh = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(renewed.objects, fresh.objects);
}

#[test]
fn incremental_publish_matches_fresh_and_reuses_idle_rows() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();

    let mut building_tpl = ThingTemplate::new("IdlePowerPlant");
    building_tpl.set_health(500.0);
    building_tpl.add_kind_of(KindOf::Structure);
    building_tpl.add_kind_of(KindOf::Selectable);
    building_tpl.command_set_name = "AmericaPowerPlantCommandSet".into();
    logic.templates.insert("IdlePowerPlant".into(), building_tpl);

    let mut unit_tpl = ThingTemplate::new("MovingRanger");
    unit_tpl.set_health(100.0);
    unit_tpl.add_kind_of(KindOf::Infantry);
    unit_tpl.add_kind_of(KindOf::Selectable);
    unit_tpl.command_set_name = "AmericaInfantryRangerCommandSet".into();
    logic.templates.insert("MovingRanger".into(), unit_tpl);

    let idle_building = logic
        .create_object("IdlePowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("idle building");
    let mover = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("mover");
    let damaged = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("damaged");
    let upgraded = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("upgraded");
    if let Some(o) = logic.host_object_mut(idle_building) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
    }

    let prev = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        None,
    )
    .expect("initial frame");

    // Mutate only the three active units; leave idle_building untouched.
    assert!(logic.move_object_to(mover, Vec3::new(12.5, 0.0, 3.0)));
    if let Some(o) = logic.host_object_mut(damaged) {
        o.health.current = 42.0;
    }
    if let Some(o) = logic.host_object_mut(upgraded) {
        o.applied_upgrades.insert("Upgrade_CaptureBuilding".into());
    }

    let incremental = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        Some(&prev),
    )
    .expect("incremental frame");
    let fresh = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        None,
    )
    .expect("fresh frame");

    assert_eq!(incremental.objects.len(), fresh.objects.len());
    for (inc, fr) in incremental.objects.iter().zip(fresh.objects.iter()) {
        assert_eq!(inc, fr, "object {:?} differed between incremental and fresh publish", inc.id);
    }

    let prev_idle = prev.objects.by_id(idle_building).expect("prev idle");
    let inc_idle = incremental.objects.by_id(idle_building).expect("inc idle");
    assert!(inc_idle.shares_payload_with(prev_idle), "idle building row should reuse prior Arc payload");

    for id in [mover, damaged, upgraded] {
        let prev_obj = prev.objects.by_id(id).expect("prev obj");
        let inc_obj = incremental.objects.by_id(id).expect("inc obj");
        assert!(!inc_obj.shares_payload_with(prev_obj), "mutated object {id:?} must not share stale payload");
    }
}

#[test]
fn frame_ownership_fallback_tracks_row_edits_even_with_identical_ids() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.).add_kind_of(KindOf::Selectable);
    world.templates.insert(unit.name.clone(), unit);
    let [first, last] = [0., 50.].map(|x| {
        world.create_object("Scout", Team::USA, glam::Vec3::X * x).unwrap()
    });
    let mut legacy = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    for row in &mut legacy.objects {
        row.owner_player_id = None;
    }
    assert!(legacy.is_owned_by_local(legacy.objects.by_id(first).unwrap()));

    let mut mixed = legacy.clone();
    mixed.objects.iter_mut().find(|o| o.id == last).unwrap().owner_player_id = Some(1);
    mixed.objects.inherit_index(&legacy.objects);
    assert!(!mixed.is_owned_by_local(mixed.objects.by_id(first).unwrap()));
    assert!(legacy.is_owned_by_local(legacy.objects.by_id(first).unwrap()));

    // Mutating an unshared frame must also invalidate its previous answer.
    mixed.objects.iter_mut().find(|o| o.id == last).unwrap().owner_player_id = None;
    assert!(mixed.is_owned_by_local(mixed.objects.by_id(first).unwrap()));
}

#[test]
fn group_shortcuts_follow_player_ownership_even_in_a_mirror_match() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::USA, "Opponent", false));
    let mut template = ThingTemplate::new("Scout");
    template
        .set_health(100.)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert(template.name.clone(), template);
    let [mine, other, unknown, captured] = [0, 1, 0, 0].map(|player| {
        logic
            .create_object_for_player("Scout", player, Vec3::ZERO)
            .unwrap()
    });
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    for object in &mut frame.objects {
        object.is_mobile = true;
        object.airborne_target = true;
        object.health_current = 50.;
        if object.id == unknown {
            object.owner_player_id = None;
        } else if object.id == captured {
            object.team = Team::China;
        }
    }
    let owned = vec![mine, captured];
    assert_eq!(frame.alive_selectable_friendly_ids(Team::USA), owned);
    assert_eq!(frame.alive_selectable_friendly_near(Team::USA, Vec3::ZERO, 25.), owned);
    assert_eq!(frame.alive_selectable_friendly_aircraft_ids(Team::USA), owned);
    assert_eq!(frame.alive_selectable_friendly_damaged_unit_ids(Team::USA), owned);
    assert_eq!(frame.alive_friendly_stoppable_ids(Team::USA), owned);
    assert_eq!(frame.similar_unit_ids(mine, Team::USA), owned);
    assert!(frame.similar_unit_ids(unknown, Team::USA).is_empty());
    assert!(frame.similar_unit_ids(other, Team::USA).is_empty());
    let duplicate = frame.objects.by_id(mine).unwrap().clone();
    frame.objects.push(duplicate);
    assert_eq!(frame.alive_selectable_friendly_ids(Team::USA), owned);
    assert_eq!(
        frame.filter_alive_selectable_ids(&[other, mine, captured, unknown], Team::USA),
        owned,
    );
}

#[test]
fn visible_inventory_keeps_every_seat_and_updates_beyond_the_first_page() {
    use crate::game_logic::{BuildingData, KindOf, ObjectId, Team, ThingTemplate, buildings::BuildingType};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut template = ThingTemplate::new("LargeGarrison");
    template.set_health(300.).add_kind_of(KindOf::Structure);
    logic.templates.insert(template.name.clone(), template);
    let id = logic.create_object("LargeGarrison", Team::USA, glam::Vec3::ZERO).unwrap();
    let mut building = BuildingData::new(BuildingType::Bunker);
    building.max_garrison = 64;
    building.garrisoned_units = (10..50).map(ObjectId).collect();
    logic.host_object_mut(id).unwrap().building_data = Some(Box::new(building));
    let first = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let old = first.objects.by_id(id).unwrap();
    assert_eq!(old.occupant_count, 40);
    assert_eq!(old.garrisoned_units.len(), 40);
    logic.host_object_mut(id).unwrap().building_data.as_mut().unwrap().garrisoned_units[39] = ObjectId(50);
    let next = PresentationFrame::try_publish_into(&mut logic, 0, None, false, Default::default(), Some(&first)).unwrap();
    assert_eq!(old.garrisoned_units.last(), Some(&ObjectId(49)));
    assert_eq!(next.objects.by_id(id).unwrap().garrisoned_units.last(), Some(&ObjectId(50)));
}

#[test]
fn frozen_velocity_uses_world_seconds_on_every_axis() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    let mut template = ThingTemplate::new("VelocityProbe");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    logic.templates.insert("VelocityProbe".into(), template);
    let id = logic.create_object("VelocityProbe", Team::USA, Vec3::ZERO).unwrap();
    let obj = logic.host_object_mut(id).unwrap();
    obj.loco_appearance = LocomotorAppearance::LegsTwo;
    obj.movement.velocity = Vec3::new(3., 2., 4.);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame.objects.iter().find(|o| o.id == id).unwrap();
    assert_eq!(row.velocity, Vec3::new(3., 60., 4.));
    assert_eq!(super::super::build::draw_speed_squared(row.velocity), 3625.);
}
