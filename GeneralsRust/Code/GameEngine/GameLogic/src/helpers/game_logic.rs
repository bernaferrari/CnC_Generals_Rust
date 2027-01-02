/// TheGameLogic singleton bridge - global game state access (matching C++ TheGameLogic)
pub struct TheGameLogic;

fn session() -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

impl TheGameLogic {
    /// Get current frame number (mirrors C++ TheGameLogic::Get_Frame)
    pub fn get_frame() -> UnsignedInt {
        crate::system::engine_stores::try_active_services().map_or(0, |world| world.logic_frame())
    }
}
