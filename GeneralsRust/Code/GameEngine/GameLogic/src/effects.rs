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
}

impl ObjectCreationList {
}
