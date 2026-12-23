//! Enhanced trees rest on the terrain's crater relief; Classic stays put.
use super::*;

fn planted() -> (W3DTreeBuffer, Vec3) {
    crate::test_support::ensure_ambient_host();
    let mut buffer = W3DTreeBuffer::new();
    let root = Vec3::new(40., 60., 8.);
    buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(100.)));
    let data = TreeModuleData { model_name: "Oak".into(), texture_name: "OakT".into(), ..Default::default() };
    buffer.add_tree(3, root, 1., 0., 0., data, TreeSphere { center: Vec3::ZERO, radius: 2. }).unwrap();
    buffer.stand.anything_changed = false;
    (buffer, root)
}

fn root_vertex(buffer: &W3DTreeBuffer) -> Vec3 {
    let tree = &buffer.stand.trees[0];
    tree_vertex_pose(tree, &buffer.stand.tree_types[0], [0., 0., 0.], true).0
}

#[test]
fn trees_drop_by_the_relief_sink_and_return_in_classic() {
    let (mut buffer, root) = planted();
    let logic = root_vertex(&buffer);
    assert_eq!(logic.z, root.z);

    // Classic (no relief) never marks anything dirty.
    buffer.settle_on_relief(None);
    assert!(!buffer.anything_changed());
    assert_eq!(root_vertex(&buffer).to_array().map(f32::to_bits), logic.to_array().map(f32::to_bits));

    let bowl = |p: Vec2| if p.distance(Vec2::new(40., 60.)) < 5. { -1.25 } else { 0. };
    buffer.settle_on_relief(Some(&bowl));
    assert!(buffer.anything_changed(), "a sunk tree rebuilds its vertices");
    let sunk = root_vertex(&buffer);
    assert_eq!(sunk, logic - Vec3::Z * 1.25);
    assert_eq!(buffer.stand.trees[0].location, root, "logic root untouched");

    // Sub-threshold drift does not rebuild every relaxation sweep.
    buffer.stand.anything_changed = false;
    let drift = |p: Vec2| bowl(p) + 0.01;
    buffer.settle_on_relief(Some(&drift));
    assert!(!buffer.anything_changed());

    // Rims never lift; switching to Classic restores the logic pose.
    let rim = |_: Vec2| 0.6;
    buffer.settle_on_relief(Some(&rim));
    assert_eq!(buffer.stand.trees[0].relief_sink, 0.);
    buffer.settle_on_relief(Some(&bowl));
    buffer.stand.anything_changed = false;
    buffer.settle_on_relief(None);
    assert!(buffer.anything_changed());
    assert_eq!(root_vertex(&buffer).to_array().map(f32::to_bits), logic.to_array().map(f32::to_bits));
}

#[test]
fn branches_clear_walls_without_moving_the_root_or_classic_mesh() {
    let (mut buffer, root) = planted();
    let wall = generals_sim::airflow::AirObstacle {
        center: Vec3::new(42., 9., 60.), half: Vec3::new(1., 3., 4.),
        axis: Vec2::X, round: false,
    };
    buffer.fit_crowns(&[wall]);
    let tip = |b: &W3DTreeBuffer, enhanced| {
        tree_vertex_pose(&b.stand.trees[0], &b.stand.tree_types[0], [2., 0., 1.], enhanced).0
    };
    assert_eq!(root_vertex(&buffer), root);
    assert!(tip(&buffer, true).x < 41.);
    assert_eq!(tip(&buffer, false).x, 42.);
    buffer.fit_crowns(&[]);
    assert_eq!(tip(&buffer, true).x, 42.);
}

#[test]
fn a_hidden_crater_is_sampled_on_entry_and_reset_on_world_replacement() {
    use generals_sim::{environment::EnvironmentField, material::Material};
    let (mut buffer, root) = planted();
    let field = |p| {
        let mut ground = EnvironmentField::new(Vec2::ZERO, 160., 160.);
        ground.set_materials(|_| Material::Turf);
        ground.crater(p, 24., 1.);
        ground
    };
    let first = field(root.truncate());
    let second = field(Vec2::splat(120.));
    assert_eq!(first.relief().revision(), second.relief().revision());
    buffer.cull_trees(Vec3::Y, |_| false);
    buffer.sync_visible_relief(Some(&first));
    assert_eq!(buffer.stand.trees[0].relief_sink, 0.);
    buffer.cull_trees(Vec3::Y, |_| true);
    buffer.stand.trees[0].buffer_ndx = 0;
    buffer.stand.anything_changed = false;
    let _cursor = buffer.begin_timed_cpu_draw(1, false);
    buffer.sync_visible_relief(Some(&first));
    assert!(buffer.stand.trees[0].relief_sink < -0.02);
    assert_eq!(buffer.pending_vertex_update_trees, [0]);
    assert!(!buffer.anything_changed());
    buffer.pending_vertex_update_trees.clear();
    buffer.sync_visible_relief(Some(&first));
    assert!(buffer.pending_vertex_update_trees.is_empty());
    buffer.sync_visible_relief(Some(&second));
    assert_eq!(buffer.stand.trees[0].relief_sink, 0.);
    assert_eq!(buffer.pending_vertex_update_trees, [0]);
}
