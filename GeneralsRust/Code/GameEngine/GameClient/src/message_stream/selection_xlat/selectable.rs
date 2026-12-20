//! Selectable drawable state, UI-local KindOf/status packing, and hit-test guards.

use std::cell::RefCell;
use std::rc::Rc;

use game_engine::common::ini::ini_game_data::get_global_data;

use crate::display::view::{Point3, with_tactical_view_ref};
use crate::gui::game_window::{GameWindow, WindowStatus};
use crate::message_stream::game_message::{Coord3D, DrawableID, ObjectID};

pub(super) fn is_alternate_mouse_enabled() -> bool {
    get_global_data()
        .map(|data| data.read().use_alternate_mouse)
        .unwrap_or(false)
}

pub(super) fn selection_window_chain_blocks_world_input(mut window: Option<Rc<RefCell<GameWindow>>>) -> bool {
    while let Some(current) = window {
        let guard = current.borrow();
        if !guard.get_status().contains(WindowStatus::SEE_THRU) {
            return true;
        }
        window = guard.get_parent();
    }

    false
}

fn world_position_is_under_opaque_window(
    position: &Coord3D,
    window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let point = Point3::new(position.x, position.y, position.z);
    let screen = if let Some(objects) = ui.pick_object_view() {
        objects.camera.as_ref().and_then(|camera| {
            crate::display::view::world_to_screen_from_pick_camera(&point, camera)
        })
    } else {
        with_tactical_view_ref(|view| view.world_to_screen(&point))
    };
    let Some(screen) = screen else {
        return false;
    };

    window_query(screen.x, screen.y, ui)
}

/// Drawable selection state
/// Matches C++ Drawable selection flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionState {
    NotSelected,
    Selected,
    Highlighted,
}

/// Drawable information for selection
/// Mirrors C++ Drawable class minimal info needed for selection
#[derive(Debug, Clone)]
pub struct SelectableDrawable {
    pub id: DrawableID,
    pub object_id: ObjectID,
    pub position: Coord3D,
    pub is_structure: bool,
    pub is_garrisonable_building: bool,
    pub is_crate: bool,
    pub is_selectable: bool,
    pub is_dead: bool,
    pub is_hidden: bool,
    pub is_local_controlled: bool,
    pub kind_of_flags: u32,
    pub status_bits: u32,
    /// Object template name residual for C++ `similarUnitSelection`
    /// (`InGameUI.cpp:150-199`) template-equivalence matching.
    pub template_name: String,
    /// C++ `object->isContained()` — contained riders never mass-select.
    pub is_contained: bool,
    /// C++ `object->isOffMap()` — off-map objects never mass-select.
    pub is_off_map: bool,
    /// C++ `OBJECT_STATUS_IS_CARBOMB` residual for the car-bomb override.
    pub is_car_bomb: bool,
}

impl SelectableDrawable {
    /// Check if this drawable can be selected
    /// Port of C++ CanSelectDrawable() from SelectionXlat.cpp:104-191
    pub fn can_select(
        &self,
        drag_selecting: bool,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> bool {
        // Can't select if no object
        if self.object_id == 0 {
            return false;
        }

        // Don't select dead/dying units unless KINDOF_ALWAYS_SELECTABLE
        // Matches C++ SelectionXlat.cpp:113-117
        if self.is_dead && !self.has_kindof(KINDOF_ALWAYS_SELECTABLE) {
            return false;
        }

        // Added support for attacking cargo planes without being able to select them
        // Matches C++ SelectionXlat.cpp:119-127
        if !self.has_kindof(KINDOF_SELECTABLE) && self.has_kindof(KINDOF_FORCEATTACKABLE) {
            return false;
        }

        // Hidden objects cannot be selected
        // Matches C++ SelectionXlat.cpp:129-132
        if self.is_hidden {
            return false;
        }

        // Ignore objects obscured by opaque GUI windows
        // Matches C++ SelectionXlat.cpp:134-153
        if world_position_is_under_opaque_window(&self.position, window_query, ui) {
            return false;
        }

        // Structures cannot be selected by drag select
        // Matches C++ SelectionXlat.cpp:156-169
        if drag_selecting && self.is_structure {
            return false;
        }

        // Cannot select if OBJECT_STATUS_UNSELECTABLE or OBJECT_STATUS_MASKED
        // Matches C++ SelectionXlat.cpp:171-175
        if self.has_status(OBJECT_STATUS_UNSELECTABLE) || self.has_status(OBJECT_STATUS_MASKED) {
            return false;
        }

        // Additional isSelectable() check
        // Matches C++ SelectionXlat.cpp:177-180
        if !self.is_selectable {
            return false;
        }

        // Drag selecting only works for locally controlled units
        // Matches C++ SelectionXlat.cpp:182-186
        if drag_selecting && !self.is_local_controlled {
            return false;
        }

        // Now we can select anything that is selectable
        // Matches C++ SelectionXlat.cpp:188-189
        true
    }

    /// Check if drawable has a specific KINDOF flag
    pub(super) fn has_kindof(&self, flag: u32) -> bool {
        (self.kind_of_flags & flag) != 0
    }

    /// Check if drawable has a specific status bit
    fn has_status(&self, status: u32) -> bool {
        (self.status_bits & status) != 0
    }

    /// Check if drawable is mass selectable (for double-click selection)
    /// C++ `Object::isMassSelectable` (`Object.cpp:3024-3027`) via
    /// `Drawable::isMassSelectable` (`Drawable.cpp:4717-4720`):
    /// `isSelectable() && !isKindOf(KINDOF_STRUCTURE)` — not an
    /// Infantry/Vehicle/Aircraft bucket (Dozers and Harvesters qualify).
    pub fn is_mass_selectable(&self) -> bool {
        self.is_selectable && !self.has_kindof(KINDOF_STRUCTURE)
    }
}

// UI-local KindOf cache for `can_select` / catalog packing — NOT live KindOfMask bits.
//
// C++ `CanSelectDrawable` (SelectionXlat.cpp:104) reads `obj->isKindOf(KINDOF_*)`
// against KindOf.h enumerators (KINDOF_OBSTACLE=0, KINDOF_SELECTABLE=1, …).
// These `0x1 << n` constants are a private UI packing shared only by
// `catalog_kind_of_flags` (writer) and `has_kindof` / `can_select` (reader).
// Do not mix them with `gamelogic::KindOf` / live KindOfMask.
pub const KINDOF_SELECTABLE: u32 = 0x00000001;
pub const KINDOF_FORCEATTACKABLE: u32 = 0x00000002;
pub const KINDOF_ALWAYS_SELECTABLE: u32 = 0x00000004;
pub const KINDOF_STRUCTURE: u32 = 0x00000008;
pub const KINDOF_INFANTRY: u32 = 0x00000010;
pub const KINDOF_VEHICLE: u32 = 0x00000020;
pub const KINDOF_AIRCRAFT: u32 = 0x00000040;

/// Pack UI-local KindOf residual bits from catalog kind *names*.
/// Writer for [`SelectableDrawable::kind_of_flags`]; uses the constants above.
pub(super) fn catalog_kind_of_flags(kind_names: &[String]) -> u32 {
    let mut flags = 0u32;
    for k in kind_names {
        if k.eq_ignore_ascii_case("Selectable") {
            flags |= KINDOF_SELECTABLE;
        } else if k.eq_ignore_ascii_case("ForceAttackable") {
            flags |= KINDOF_FORCEATTACKABLE;
        } else if k.eq_ignore_ascii_case("AlwaysSelectable") {
            flags |= KINDOF_ALWAYS_SELECTABLE;
        } else if k.eq_ignore_ascii_case("Structure") {
            flags |= KINDOF_STRUCTURE;
        } else if k.eq_ignore_ascii_case("Infantry") {
            flags |= KINDOF_INFANTRY;
        } else if k.eq_ignore_ascii_case("Vehicle") {
            flags |= KINDOF_VEHICLE;
        } else if k.eq_ignore_ascii_case("Aircraft") {
            flags |= KINDOF_AIRCRAFT;
        }
    }
    flags
}

// Object status bits from C++ Object.h
pub const OBJECT_STATUS_UNSELECTABLE: u32 = 0x00000001;
pub const OBJECT_STATUS_MASKED: u32 = 0x00000002;
