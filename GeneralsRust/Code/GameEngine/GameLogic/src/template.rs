//! Template access helpers bridging the GameLogic layer with the Common Thing system.

use crate::common::AsciiString;
use crate::helpers::TheThingFactory;
use std::sync::Arc;

/// GameLogic-facing alias for the shared engine thing template trait.
pub type ObjectTemplate = dyn crate::common::ThingTemplate;

/// Convenience alias for object template handles.
pub type ObjectTemplateHandle = Arc<ObjectTemplate>;

/// Find a template by name using the shared thing factory.
pub fn find_template(name: &AsciiString) -> Option<ObjectTemplateHandle> {
    TheThingFactory::find_template(name)
}

