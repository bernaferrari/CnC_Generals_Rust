use game_engine::polygon_trigger::{PolygonTrigger, PolygonTriggerList};
use glam::IVec3;

fn water(id: i32, name: &str, elevations: [i32; 3]) -> PolygonTrigger {
    let points = [(0, 0), (8, 0), (0, 8)]
        .into_iter()
        .zip(elevations)
        .map(|((x, y), z)| IVec3::new(x, y, z))
        .collect();
    let mut polygon = PolygonTrigger::new(id, name.into(), points);
    polygon.set_water_area(true);
    polygon
}

#[test]
fn restore_water_validates_all_rows_and_keeps_authored_polygon_identity() {
    let mut source = PolygonTriggerList::new();
    source.add(water(7, "First", [9, 10, 11]));
    source.add(water(7, "Second", [19, 20, 21]));
    let saved = source.snapshot_water_elevations();

    let mut receiver = PolygonTriggerList::new();
    receiver.add(water(7, "First", [0; 3]));
    receiver.add(water(7, "Second", [1; 3]));
    let before = receiver.snapshot_water_elevations();
    let mut malformed = saved.clone();
    malformed[1].vertex_z.pop();
    assert!(receiver.restore_water_elevations(&malformed).is_err());
    assert_eq!(receiver.snapshot_water_elevations(), before);

    assert!(receiver.restore_water_elevations(&saved).unwrap());
    assert_eq!(receiver.snapshot_water_elevations(), saved);
    assert_eq!(
        receiver.get_by_id(7).unwrap().get_trigger_name().as_str(),
        "First"
    );
    assert_eq!(
        receiver.get_by_name("Second").unwrap().get_point(2),
        Some(&IVec3::new(0, 8, 21))
    );
}
