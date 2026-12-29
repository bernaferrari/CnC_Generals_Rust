//! Published object state from the receiving simulation.

use super::{
    PresentationBuildingType, PresentationFrame, PresentationObjectType, PresentationVeterancy,
    RenderableObject,
};
use crate::fixture_content::{FixtureObject, admit_fixture_objects};
use crate::fow_rendering::ObjectVisibility;
use crate::game_logic::{
    BuildingData, BuildingType, GameLogic, KindOf, ObjectAudio, ObjectId, Player, Team,
    ThingTemplate, VeterancyLevel,
};
use glam::Vec3;

fn world_with_player() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world
}

fn spawn(world: &mut GameLogic, kinds: &str) -> ObjectId {
    admit_fixture_objects(
        world,
        &[FixtureObject::new("StatusFixture")
            .kind_of(kinds)
            .health(100.0)],
    );
    world
        .create_object_for_player("StatusFixture", 0, Vec3::ZERO)
        .unwrap()
}

fn publish(world: &mut GameLogic) -> PresentationFrame {
    PresentationFrame::try_build_from_logic(world, 0).expect("publish receiving world")
}

fn actor(frame: &PresentationFrame, id: ObjectId) -> &RenderableObject {
    frame
        .objects
        .iter()
        .find(|row| row.id == id)
        .expect("published actor")
}

#[test]
fn selection_and_construction_progress_freeze_with_the_receiving_body() {
    let mut world = world_with_player();
    let id = spawn(&mut world, "STRUCTURE SELECTABLE");
    assert!(!actor(&publish(&mut world), id).selected);

    let object = world.host_object_mut(id).unwrap();
    object.active_body_ledger.health.maximum = 150.0;
    object.work.construction.percent = 0.4;
    object.status.under_construction = true;
    world.select_objects_no_sound(0, vec![id]);
    assert!(world.host_object(id).unwrap().status.selected);

    let selected = publish(&mut world);
    let row = actor(&selected, id);
    assert!(row.selected && row.construction.under_construction);
    assert!(!row.destroyed);
    assert_eq!(row.health_max, 150.0);
    assert_eq!(row.construction.construction_percent, 0.4);

    world.select_objects_no_sound(0, vec![]);
    assert!(!actor(&publish(&mut world), id).selected);
    assert!(actor(&selected, id).selected);
}

#[test]
fn combat_flags_publish_and_clear_without_rewriting_the_previous_frame() {
    let mut world = world_with_player();
    let id = spawn(&mut world, "VEHICLE SELECTABLE");
    let object = world.host_object_mut(id).unwrap();
    object.set_status_stealthed(true);
    object.set_status_detected(false);
    object.set_status_attacking(true);
    object.set_status_firing_weapon(true);
    object.set_status_masked(true);
    object.set_status_disguised(true);
    object.set_force_attack(true);
    object.set_status_using_ability(true);
    object.set_status_deployed(true);
    object.set_status_no_collisions(true);
    object.set_status_private_captured(true);
    object.set_status_parachuting(true);
    object.status.airborne_target = true;
    object.status.disabled.underpowered = true;
    object.status.disabled.hacked = true;
    object.work.stored_resources.supplies = 1500;

    assert!(object.status.no_collisions);

    let active = publish(&mut world);
    let row = actor(&active, id);
    assert!(row.stealth.stealthed && !row.stealth.detected);
    assert!(row.weapon.attacking && row.weapon.is_firing_weapon && row.stealth.masked && row.stealth.disguised);
    assert!(row.orders.force_attack && row.orders.using_ability && row.orders.is_deployed);
    assert!(row.orders.airborne_target && row.capture.captured && row.motion.parachuting);
    assert!(row.disables.underpowered && row.disables.hacked);
    assert!(!row.disables.emp);
    assert!(!row.disables.unmanned);
    assert_eq!(row.supply.stored_supplies, 1500);

    let (object, health) = world.host_object_and_health_events_mut(id).unwrap();
    object.apply_disabled_emp(300, health, &mut ObjectAudio::record(&mut Vec::new()));
    assert_eq!(object.status.disabled.until.emp, 300);
    let disabled = publish(&mut world);
    let row = actor(&disabled, id);
    assert!(row.disables.emp);
    assert!(!row.weapon.attacking && !row.orders.force_attack);

    let object = world.host_object_mut(id).unwrap();
    object.set_status_stealthed(false);
    object.set_status_detected(true);
    object.set_status_attacking(false);
    object.set_status_firing_weapon(false);
    object.set_force_attack(false);
    let row = actor(&active, id);
    assert!(
        row.stealth.stealthed && !row.stealth.detected && row.weapon.attacking && row.weapon.is_firing_weapon && row.orders.force_attack
    );
    let cleared = publish(&mut world);
    let row = actor(&cleared, id);
    assert!(!row.stealth.stealthed && row.stealth.detected);
    assert!(!row.weapon.attacking && !row.weapon.is_firing_weapon && !row.orders.force_attack);
}

#[test]
fn command_set_and_geometry_follow_the_receiving_vehicle() {
    fn restore_flat_heightmap(world: &GameLogic, sample: u8) {
        world
            .services.world_services
            .terrain()
            .write()
            .unwrap()
            .height_map_mut().admit(8, 8, 0, vec![sample; 64])
            .unwrap();
    }

    let mut world = world_with_player();
    let id = spawn(&mut world, "VEHICLE SELECTABLE");
    let object = world.host_object_mut(id).unwrap();
    object.set_command_set_override(Some("Command_DemoSuicide".into()));
    object.set_selection_radius(14.5);
    object.set_ground_height_residual(12.5, true);
    object.motion.collision.crusher_level = 2;
    object.motion.collision.crushable_level = 1;
    object.sensors.vision.vision_range = 175.0;
    object.sensors.vision.shroud_clearing_range = 200.0;
    assert_eq!(
        (object.motion.surface.ground_height, object.motion.surface.ground_height_from_terrain),
        (12.5, true)
    );
    restore_flat_heightmap(&world, 20);

    let modified = publish(&mut world);
    let row = actor(&modified, id);
    assert_eq!(row.commands.command_set_override, "Command_DemoSuicide");
    assert_eq!(row.bounds.selection_radius, 14.5);
    assert_eq!(
        (row.terrain.ground_height, row.terrain.ground_height_from_terrain),
        (12.5, true)
    );
    assert_eq!((row.motion.crusher_level, row.motion.crushable_level), (2, 1));
    assert_eq!(
        (row.vision.vision_range, row.vision.shroud_clearing_range),
        (175.0, 200.0)
    );

    let object = world.host_object_mut(id).unwrap();
    object.set_command_set_override(None);
    object.set_selection_radius(2.0);
    object.set_ground_height_residual(6.0, true);
    assert_eq!(object.motion.surface.ground_height, 6.0);
    restore_flat_heightmap(&world, 16);
    let updated = publish(&mut world);
    let row = actor(&updated, id);
    assert!(row.commands.command_set_override.is_empty());
    assert_eq!(row.bounds.selection_radius, 5.0);
    assert_eq!(
        (row.terrain.ground_height, row.terrain.ground_height_from_terrain),
        (10.0, true)
    );
    assert_eq!(actor(&modified, id).bounds.selection_radius, 14.5);
    assert_eq!(actor(&modified, id).terrain.ground_height, 12.5);
}

#[test]
fn authored_hero_model_and_scale_publish_with_the_units_kind() {
    let mut world = world_with_player();
    admit_fixture_objects(
        &mut world,
        &[FixtureObject::new("PublishedRanger")
            .kind_of("INFANTRY SELECTABLE HERO")
            .health(100.0)
            .walker()
            .field("Scale = 1.25")
            .model("avtank")],
    );
    let id = world
        .create_object_for_player("PublishedRanger", 0, Vec3::ZERO)
        .unwrap();
    let object = world.host_object(id).unwrap();
    assert_ne!(object.presentation_kind_of_bits() & (1 << 10), 0);

    let frame = publish(&mut world);
    let row = actor(&frame, id);
    assert_eq!(row.commands.object_type, PresentationObjectType::Infantry);
    assert!(row.kind_of.contains(&KindOf::Hero));
    assert!(row.kind_of.contains(&KindOf::Selectable));
    assert!(row.is_unit && row.is_mobile);
    assert_eq!(row.visual.model_key.as_deref(), Some("avtank"));
    assert_eq!(row.visual.mesh_scale, 1.25);
}

#[test]
fn unowned_building_publishes_its_type_name_color_and_power() {
    let mut world = GameLogic::new();
    admit_fixture_objects(
        &mut world,
        &[FixtureObject::new("PublishedBuilding")
            .kind_of("STRUCTURE SELECTABLE")
            .health(200.0)],
    );
    let id = world
        .create_object("PublishedBuilding", Team::China, Vec3::ZERO)
        .unwrap();
    let object = world.host_object_mut(id).unwrap();
    assert!(object.owner_player_id.is_none());
    object.identity.object_type = crate::game_logic::ObjectType::Building;
    object.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    object.identity.name = "ScriptBarracks".into();
    object.display.appearance.team_color = [0.1, 0.2, 0.3, 0.9];
    object.set_entity_power(50, 5);

    let initial = publish(&mut world);
    let row = actor(&initial, id);
    assert_eq!(row.team, Team::China);
    assert_eq!(row.commands.object_type, PresentationObjectType::Building);
    assert_eq!(row.production.building_type, Some(PresentationBuildingType::Barracks));
    assert!(row.is_structure && !row.is_unit);
    assert_eq!(row.indicators.display_name, "ScriptBarracks");
    assert_eq!(row.visual.team_color, [0.1, 0.2, 0.3, 0.9]);
    assert_eq!((row.power.provided, row.power.consumed), (50, 5));

    world.host_object_mut(id).unwrap().set_entity_power(15, 7);
    let updated = publish(&mut world);
    let row = actor(&updated, id);
    assert_eq!((row.power.provided, row.power.consumed), (15, 7));
    assert_eq!(actor(&initial, id).power.provided, 50);
}

#[test]
fn ownerless_fog_requires_an_unambiguous_local_house_across_publications() {
    let mut world = world_with_player();
    let id = spawn(&mut world, "INFANTRY SELECTABLE");
    world.host_object_mut(id).unwrap().owner_player_id = None;
    {
        let handle = world.services.world_services.shroud();
        let mut shroud = handle.lock().unwrap();
        for viewer in [0, 1] {
            shroud.mark_host_object_explored(viewer, id.0);
        }
        shroud.mark_host_vision_ready();
    }
    let unique = publish(&mut world);
    assert_eq!(
        actor(&unique, id).vision.fow_visibility,
        ObjectVisibility::FULLY_VISIBLE
    );
    assert!(unique.hud_minimap_units().iter().any(|row| row.0 == id));

    world.add_player(Player::new(1, Team::USA, "Rival", false));
    let mut prior = unique;
    for (viewer, hidden) in [(0, false), (1, true), (1, false)] {
        world
            .host_object_mut(id)
            .unwrap()
            .set_drawable_hidden(hidden);
        let next = PresentationFrame::try_publish_into(
            &mut world,
            viewer,
            None,
            false,
            Default::default(),
            Some(&prior),
        )
        .unwrap();
        let fresh = PresentationFrame::try_publish(&mut world, viewer, None, false).unwrap();
        assert_eq!(next.objects, fresh.objects);
        assert_eq!(next.poses.direct_host_drawables, fresh.poses.direct_host_drawables);
        assert_eq!(actor(&next, id).vision.fow_visibility, ObjectVisibility::FOGGED);
        assert!(!next.hud_minimap_units().iter().any(|row| row.0 == id));
        assert_eq!(next.poses.direct_host_drawables.is_empty(), hidden);
        prior = next;
    }
}

#[test]
fn same_faction_fog_uses_the_receiving_viewer_and_exact_controller() {
    use generals_sim::object::ObjectShroudStatus;

    let mut world = world_with_player();
    world.add_player(Player::new(1, Team::USA, "Other", false));
    let id = spawn(&mut world, "INFANTRY SELECTABLE");
    assert!(world.transfer_object_to_player(id, 1).unwrap());
    {
        let handle = world.services.world_services.shroud();
        let mut shroud = handle.lock().unwrap();
        shroud.mark_host_object_explored(0, id.0);
        shroud.mark_host_vision_ready();
    }

    let fogged = publish(&mut world);
    let owner = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    assert_eq!(actor(&fogged, id).owner_player_id, Some(1));
    assert_eq!(actor(&fogged, id).vision.fow_visibility, ObjectVisibility::FOGGED);
    assert_eq!(
        actor(&fogged, id).vision.drawable_shroud.raw_status,
        super::PresentationObjectShroudStatus::Fogged
    );
    assert!(!fogged.hud_minimap_units().iter().any(|row| row.0 == id));
    assert!(owner.hud_minimap_units().iter().any(|row| row.0 == id));
    assert_eq!(
        actor(&owner, id).vision.fow_visibility,
        ObjectVisibility::FULLY_VISIBLE
    );

    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .set_host_object_shroud_status(0, id.0, ObjectShroudStatus::Clear);
    let seen = publish(&mut world);
    assert_eq!(actor(&seen, id).vision.fow_visibility, ObjectVisibility::FULLY_VISIBLE);
    assert!(seen.hud_minimap_units().iter().any(|row| row.0 == id));
    assert_eq!(actor(&fogged, id).vision.fow_visibility, ObjectVisibility::FOGGED);
}

#[cfg(feature = "game_client")]
#[test]
fn tank_at_sight_edge_keeps_the_same_visibility_between_full_scenes() {
    use super::render_worker::{InterpKey, WorldStep};
    use generals_sim::object::ObjectShroudStatus::{Clear, Fogged, PartialClear, Shrouded};

    let mut world = world_with_player();
    world.add_player(Player::new(1, Team::China, "Opponent", false));
    let id = spawn(&mut world, "VEHICLE SELECTABLE");
    assert!(world.transfer_object_to_player(id, 1).unwrap());
    let shroud = std::sync::Arc::clone(world.services.world_services.shroud());
    // The local player's explored set activates the full-scene visibility pass.
    shroud.lock().unwrap().mark_host_object_explored(0, id.0);
    shroud.lock().unwrap().mark_host_vision_ready();
    for status in [Clear, PartialClear, PartialClear, Fogged, Shrouded, PartialClear] {
        shroud.lock().unwrap().set_host_object_shroud_status(0, id.0, status);
        let base = publish(&mut world);
        let hidden = actor(&base, id).vision.fow_visibility.fully_obscures_drawable();
        assert_eq!(hidden, matches!(status, Fogged | Shrouded));
        world.timing.frame += 1;
        let intermediate = WorldStep::capture(&world, &base, Vec::new());
        assert_eq!(intermediate.effects.hidden.contains(&InterpKey::Object(id)), hidden, "{status:?}");
    }
}

#[test]
fn model_conditions_use_current_movement_and_attack_flags() {
    use crate::game_logic::host_enum_table_residual::{MC_BIT_ATTACKING, MC_BIT_MOVING};

    let mut world = world_with_player();
    let id = spawn(&mut world, "INFANTRY SELECTABLE");
    let moving = 1u128 << MC_BIT_MOVING;
    let attacking = 1u128 << MC_BIT_ATTACKING;
    let object = world.host_object_mut(id).unwrap();
    object.status.moving = true;
    object.set_status_attacking(true);

    let prior = publish(&mut world);
    let row = actor(&prior, id);
    assert!(row.motion.moving && row.weapon.attacking);
    assert_eq!(
        row.visual.model_condition_bits & (moving | attacking),
        moving | attacking
    );

    let object = world.host_object_mut(id).unwrap();
    object.status.moving = false;
    object.set_status_attacking(false);
    assert_eq!(
        actor(&publish(&mut world), id).visual.model_condition_bits & (moving | attacking),
        0
    );
    assert_eq!(
        actor(&prior, id).visual.model_condition_bits & (moving | attacking),
        moving | attacking
    );
}

#[test]
fn mine_and_cheer_presentation_keeps_the_object_values() {
    use crate::game_logic::host_mines::{HostMineData, HostMineKind};

    let mut world = world_with_player();
    let id = spawn(&mut world, "INFANTRY SELECTABLE");
    let object = world.host_object_mut(id).unwrap();
    object.life.demise.demo_suicided_detonating = true;
    object.display.appearance.cheer_timer = 2.5;
    object.effects.mine_data = Some(Box::new(HostMineData::new(HostMineKind::LandMine)));

    let prior = publish(&mut world);
    let row = actor(&prior, id);
    assert!(row.explosives.demo_suicided_detonating && row.explosives.has_mine);
    assert_eq!(row.indicators.cheer_timer, 2.5);

    let object = world.host_object_mut(id).unwrap();
    object.life.demise.demo_suicided_detonating = false;
    object.display.appearance.cheer_timer = 0.0;
    object.effects.mine_data = None;
    let after = publish(&mut world);
    let row = actor(&after, id);
    assert!(!row.explosives.demo_suicided_detonating && !row.explosives.has_mine);
    assert_eq!(row.indicators.cheer_timer, 0.0);
    assert!(actor(&prior, id).explosives.has_mine);
}

#[test]
fn camouflage_and_disguise_use_the_receiving_actor() {
    let mut world = world_with_player();
    let id = spawn(&mut world, "MINE SELECTABLE");
    let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
    object.set_vision_spied_by_player_with_partition_owner(0, true, partition);
    object.set_vision_spied_by_player_with_partition_owner(2, true, partition);
    object.display.appearance.camo_friendly_opacity = 0.35;
    object.display.appearance.camo_stealth_look = 2;
    object.sensors.disguise.shown_template = Some("AmericaVehicleHumvee".into());
    object.sensors.disguise.shown_team = Some(Team::USA);
    object.sensors.concealment.innate_stealth = true;
    object.transit.passengers.is_tunnel_network = true;
    object.transit.passengers.passengers_allowed_to_fire = true;

    let camouflaged = publish(&mut world);
    let row = actor(&camouflaged, id);
    assert_eq!(row.vision.vision_spied_mask, 0b101);
    assert_eq!(
        (row.stealth.friendly_stealth_opacity, row.stealth.camo_stealth_look),
        (0.35, 2)
    );
    assert_eq!(
        row.stealth.disguise_as_template.as_deref(),
        Some("AmericaVehicleHumvee")
    );
    assert_eq!(row.stealth.disguise_as_team, Some(Team::USA));
    assert!(row.stealth.innate_stealth && row.transport.is_tunnel_network && row.transport.passengers_allowed_to_fire);

    let object = world.host_object_mut(id).unwrap();
    object.sensors.disguise.shown_template = None;
    object.sensors.disguise.shown_team = None;
    assert!(
        actor(&publish(&mut world), id)
            .stealth.disguise_as_template
            .is_none()
    );
    assert_eq!(actor(&camouflaged, id).stealth.disguise_as_team, Some(Team::USA));
}

#[test]
fn faerie_fire_repaint_resets_the_deadline_until_cleared() {
    let mut world = world_with_player();
    let id = spawn(&mut world, "INFANTRY SELECTABLE");
    world.host_object_mut(id).unwrap().apply_faerie_fire(1234);
    let initial = publish(&mut world);
    assert_eq!(actor(&initial, id).weapon.bonuses.faerie_fire_until_frame, 1234);

    let object = world.host_object_mut(id).unwrap();
    object.apply_faerie_fire(99);
    assert_eq!(object.condition.damage.faerie_fire_until_frame, 99);
    assert!(object.is_faerie_fire());
    object.clear_faerie_fire();
    object.apply_faerie_fire(99);
    assert_eq!(actor(&publish(&mut world), id).weapon.bonuses.faerie_fire_until_frame, 99);
    assert_eq!(actor(&initial, id).weapon.bonuses.faerie_fire_until_frame, 1234);
}

#[test]
fn experience_and_veterancy_publish_from_trainable_objects() {
    let mut world = world_with_player();
    admit_fixture_objects(
        &mut world,
        &[FixtureObject::new("TrainableRanger")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .field("ExperienceRequired = 0 10 20 30")
            .field("IsTrainable = Yes")],
    );
    let id = world
        .create_object_for_player("TrainableRanger", 0, Vec3::ZERO)
        .unwrap();
    world.award_experience(id, 25.0);
    assert_eq!(
        world.host_object(id).unwrap().veterancy.experience.level,
        VeterancyLevel::Elite
    );
    let elite = publish(&mut world);
    let row = actor(&elite, id);
    assert_eq!(
        (row.experience.points, row.experience.veterancy),
        (25.0, PresentationVeterancy::Elite)
    );
    world.award_experience(id, 5.0);
    assert_eq!(
        world.host_object(id).unwrap().veterancy.experience.level,
        VeterancyLevel::Heroic
    );
    let latest = publish(&mut world);
    let row = actor(&latest, id);
    assert_eq!(
        (row.experience.points, row.experience.veterancy),
        (30.0, PresentationVeterancy::Heroic)
    );
    assert_eq!(actor(&elite, id).experience.points, 25.0);
}

#[test]
fn isolated_experience_writes_and_restore_keep_frozen_frames() {
    fn trainable_world() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("IndependentExperience");
        template.set_health(100.0);
        template.add_kind_of(KindOf::Selectable);
        template.veterancy.is_trainable = true;
        template.veterancy.veterancy_xp_thresholds = [1000.0, 2000.0, 3000.0];
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object("IndependentExperience", Team::USA, Vec3::ZERO)
            .unwrap();
        (world, id)
    }

    let (mut world, id) = trainable_world();
    let (mut peer, peer_id) = trainable_world();
    assert_eq!(id, peer_id);
    let initial = publish(&mut world);
    world.award_experience(id, 42.0);
    assert_eq!(world.host_object(id).unwrap().veterancy.experience.current, 42.0);
    peer.award_experience(peer_id, 7.0);
    let before_restore = publish(&mut world);
    let foreign = publish(&mut peer);
    assert_eq!(actor(&before_restore, id).experience.points, 42.0);
    assert_eq!(actor(&foreign, id).experience.points, 7.0);
    world.award_experience(id, 1.0);
    assert_eq!(world.host_object(id).unwrap().veterancy.experience.current, 43.0);

    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = world.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(actor(&publish(&mut restored), id).experience.points, 43.0);
    world.award_experience(id, 1.0);
    restored.award_experience(id, 1.0);
    peer.reset();
    drop(peer);
    assert_eq!(actor(&publish(&mut world), id).experience.points, 44.0);
    assert_eq!(actor(&publish(&mut restored), id).experience.points, 44.0);
    assert_eq!(actor(&initial, id).experience.points, 0.0);
    assert_eq!(actor(&before_restore, id).experience.points, 42.0);
    assert_eq!(actor(&foreign, id).experience.points, 7.0);
}
