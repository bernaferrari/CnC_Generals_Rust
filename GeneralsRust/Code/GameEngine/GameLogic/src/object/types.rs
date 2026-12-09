//! Object type list utilities (Rust port of `ObjectTypes`).

use std::sync::Arc;

use crate::common::{AsciiString, Bool, Int, ThingTemplate, UnsignedInt};
use crate::helpers::TheThingFactory;
use crate::player::Player;

pub use generals_sim::scripting::object_types::ObjectTypes;

pub(crate) trait LegacyObjectTypes {
    fn contains_template(&self, template: Option<&dyn ThingTemplate>) -> Bool;
    fn prep_for_player_counting(&self) -> (Vec<Arc<dyn ThingTemplate>>, Vec<Int>);
    fn can_build_any(&self, player: &Player) -> Bool;
}

impl LegacyObjectTypes for ObjectTypes {
    /// Test membership using a thing template reference.
    fn contains_template(&self, template: Option<&dyn ThingTemplate>) -> Bool {
        template
            .map(|templ| self.is_in_set(templ.get_name()))
            .unwrap_or(false)
    }

    /// Gather templates referenced by this list and return zero-initialised counts array.
    fn prep_for_player_counting(&self) -> (Vec<Arc<dyn ThingTemplate>>, Vec<Int>) {
        let templates: Vec<_> = self
            .iter()
            .filter_map(|name| TheThingFactory::find_template(name))
            .collect();
        let counts = vec![0; templates.len()];
        (templates, counts)
    }

    /// Check whether the player can build any template named in this list.
    fn can_build_any(&self, player: &Player) -> Bool {
        for name in self.iter() {
            if let Some(template) = TheThingFactory::find_template(name) {
                if player.can_build_template(template.as_ref()) {
                    return true;
                }
            }
        }
        false
    }
}

