// C++ ResourceGatheringManager.cpp:244–268.
// The live registrations and dock scoring are owned by the shared Sim type.
pub use generals_sim::resource_gathering::{
    DEFAULT_WAREHOUSE_MAX_DISTANCE_SQUARED, ResourceGatheringManager,
};

pub(crate) fn xfer_resource_gathering_manager(
    manager: &mut ResourceGatheringManager,
    xfer: &mut dyn Xfer,
) -> Result<(), String> {
    let mut version: XferVersion = 1;
    xfer.xfer_version(&mut version, 1)
        .map_err(|error| error.to_string())?;

    let loading = xfer.is_reading();
    let (mut warehouses, mut centers) = if loading {
        (Vec::new(), Vec::new())
    } else {
        (
            manager.get_supply_warehouses().to_vec(),
            manager.get_supply_centers().to_vec(),
        )
    };

    xfer.xfer_stl_object_id_list(&mut warehouses)
        .map_err(|error| error.to_string())?;
    xfer.xfer_stl_object_id_list(&mut centers)
        .map_err(|error| error.to_string())?;

    if loading {
        *manager = ResourceGatheringManager::from_docks(warehouses, centers);
    }
    Ok(())
}
