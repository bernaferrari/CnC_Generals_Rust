//! Effects system - FX and OCL helpers wired to game logic stores.

use crate::common::types::FXListManagerInterface;
use crate::common::{AsciiString, Coord3D, FXListId, NameKeyGenerator};
use std::io;

pub use crate::object_creation_list::store::ObjectCreationList;

/// Immutable named reference to a client FX definition. Module data already
/// owns this value; its copy-on-write name needs no additional Arc wrapper.
#[derive(Debug, Clone)]
pub(crate) struct FXList {
    name: AsciiString,
}

impl FXList {

    pub(crate) fn name(&self) -> &str {
        self.name.as_str()
    }

    pub(crate) fn id(&self) -> FXListId {
        // The synchronous manager bridge decodes this ID in the calling
        // namespace. Never retain another world's numeric name key here.
        NameKeyGenerator::name_to_key(self.name()) as FXListId
    }

    fn fx_manager()
    -> Result<std::sync::Arc<dyn FXListManagerInterface>, Box<dyn std::error::Error + Send + Sync>> {
        crate::helpers::get_fx_list_manager().ok_or_else(|| {
            io::Error::other("FXListManager not registered").into()
        })
    }

    /// Execute a visual effect at a world-space position
    pub(crate) fn do_fx_at_position(
        &self,
        position: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let fx_mgr = Self::fx_manager()?;
        fx_mgr.do_fx_pos(self.id(), position, None);
        Ok(())
    }
}

impl ObjectCreationList {
}
