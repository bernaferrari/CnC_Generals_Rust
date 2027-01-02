// Partition manager object queries and find-position helpers
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.


pub(crate) struct ThePartitionManager;

impl ThePartitionManager {
    pub(crate) fn get() -> Option<&'static Self> {
        static PARTITION: OnceLock<ThePartitionManager> = OnceLock::new();
        Some(PARTITION.get_or_init(|| ThePartitionManager))
    }

    /// Get objects in range.
    ///
    /// C++ uses `ThePartitionManager->iterateObjectsInRange(...)` for most radius queries.
    /// The Rust port does not yet have a single unified partition system, so we bridge through
    /// `ObjectManager`'s spatial partition and then validate against live objects in the registry.
    pub(crate) fn get_objects_in_range(
        &self,
        pos: &Coord3D,
        radius: Real,
    ) -> Vec<crate::common::ObjectID> {
        self.get_objects_in_range_with_borrowed_positions(pos, radius, &[])
    }

    pub(crate) fn get_objects_in_range_with_borrowed_positions(
        &self,
        pos: &Coord3D,
        radius: Real,
        borrowed_positions: &[(crate::common::ObjectID, Coord3D)],
    ) -> Vec<crate::common::ObjectID> {
        // Wave 281: empty dual-world → no objects.
        if dual_world_registry_unavailable() {
            return Vec::new();
        }

        let candidate_ids = if let Ok(logic) = crate::system::game_logic::get_game_logic().lock() {
            logic
                .partition_manager()
                .find_objects_in_radius_by_center(*pos, radius)
        } else {
            let manager_ref = crate::object_manager::get_object_manager();
            let Ok(manager) = manager_ref.read() else {
                return Vec::new();
            };
            manager.find_objects_in_radius(*pos, radius)
        };

        Self::filter_partition_positions(candidate_ids, pos, radius, borrowed_positions, |id| {
            OBJECT_REGISTRY.with_object(id, |object| *object.get_position())
        })
    }

    fn filter_partition_positions(
        candidate_ids: Vec<ObjectID>,
        pos: &Coord3D,
        radius: Real,
        borrowed_positions: &[(ObjectID, Coord3D)],
        object_position: impl Fn(ObjectID) -> Option<Coord3D>,
    ) -> Vec<ObjectID> {
        let radius_sqr = radius * radius;
        candidate_ids
            .into_iter()
            .filter_map(|id| {
                let position = borrowed_positions.iter()
                    .find(|(held, _)| *held == id)
                    .map(|(_, position)| *position)
                    .or_else(|| object_position(id))?;
                let dx = position.x - pos.x;
                let dy = position.y - pos.y;
                (dx * dx + dy * dy <= radius_sqr).then_some(id)
            })
            .collect()
    }

    /// Object.cpp:988–990 uses the scaffold's own partition. The receiving
    /// GameLogic exposes its exact centre index through the registry pin,
    /// including while the scheduler already borrows GameLogic.
    pub(crate) fn iterate_construction_collisions_in_world(
        world: &crate::system::engine_stores::WorldServices,
        pos: &Coord3D,
        geometry: &GeometryInfo,
        held: ObjectID,
    ) -> Vec<ObjectID> {
        let radius = geometry.get_bounding_circle_radius().max(1.0);
        let partition = world.object_registry().owning_partition();
        let candidates = read_or_recover(partition.as_ref().unwrap_or(&world.logic_managers().partition))
            .find_objects_in_radius(pos, radius, &[]);
        Self::filter_partition_positions(candidates, pos, radius, &[(held, *pos)], |id| {
            world.object_registry().with_object(id, |object| *object.get_position())
        })
    }

    /// Same ordered candidate/filter query for Objects the caller already
    /// borrows. Positions apply only to IDs admitted by the partition; this
    /// operation-local input neither adds candidates nor changes their order.
    pub(crate) fn iterate_potential_collisions_with_borrowed_positions(
        &self,
        pos: &Coord3D,
        geometry: &GeometryInfo,
        _orientation: Real,
        borrowed_positions: &[(crate::common::ObjectID, Coord3D)],
    ) -> Vec<crate::common::ObjectID> {
        let radius = geometry.get_bounding_circle_radius().max(1.0);
        self.get_objects_in_range_with_borrowed_positions(pos, radius, borrowed_positions)
    }
}
