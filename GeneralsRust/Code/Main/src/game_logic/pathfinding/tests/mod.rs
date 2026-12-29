mod aircraft_goal_ownership;
mod attack_and_live_paths;
mod foundational_grid;
mod group_destination_owner;
mod path_order;
mod routing_and_occupancy;

mod path_follow_receiver;

fn open_grid(width: i32, height: i32) -> super::PathfindingGrid {
    super::PathfindingGrid::new(width as f32 * 10.0, height as f32 * 10.0, 10.0)
}

fn sphere(template: &mut crate::game_logic::ThingTemplate, radius: f32) {
    template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    template.geometry.geometry_info.major_radius = radius;
    template.geometry.geometry_info.authored = true;
}

fn adjust_fixture(
    grid: &super::PathfindingGrid,
    start: glam::Vec3,
    dest: &mut glam::Vec3,
    surfaces: u32,
    crusher: bool,
    radius: f32,
    ground: &super::PathfindingGround<'_>,
) -> bool {
    use crate::game_logic::{GameLogic, HostGeometryType, KindOf, Player, Team, ThingTemplate};
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Owner", true));
    let mut template = ThingTemplate::new("DestinationFixture");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    template.geometry.geometry_info.geom_type = HostGeometryType::Sphere;
    template.geometry.geometry_info.major_radius = radius;
    template.geometry.geometry_info.authored = true;
    world.definitions.templates.insert("DestinationFixture".into(), template);
    let id = world.create_object_for_player("DestinationFixture", 0, start).unwrap();
    let actor = world.host_object_mut(id).unwrap();
    actor.motion.pathfind_layer = grid.layer_for_destination(start, ground) as u8;
    actor.motion.collision.crusher_level = u8::from(crusher);
    grid.adjust_to_possible_destination_for_object(
        world.host_object(id).unwrap(), world.host_objects(), start, dest, surfaces, ground,
    )
}
