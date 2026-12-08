//! Selection Translator - Port of C++ SelectionXlat system
//!
//! This module handles:
//! - Mouse click → object selection logic (single and box selection)
//! - Drag selection implementation
//! - Keyboard shortcuts for control groups (0-9)
//! - Selection filtering (CanSelectDrawable logic from C++)
//! - Double-click for selecting all of same type

use log::{debug, warn};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use crate::ClientInstant as Instant;

use super::game_message::*;
use super::message_stream::{GameMessageDisposition, GameMessageTranslator};
use crate::display::view::{IPoint2, Point3, with_tactical_view, with_tactical_view_ref};
use crate::gui::game_window::{GameWindow, WindowStatus};

use crate::input::{KeyCode, KeyModifiers};
use crate::presentation_translator_residual::{
    translator_entry_has_kind, translator_entry_is_local, with_translator_catalog,
};
use game_engine::common::ini::ini_game_data::get_global_data;
use generals_sim::kind_of::classic::KindOf;
use generals_sim::object::{ObjectShroudStatus, ObjectStatusMaskType};
use gamelogic::helpers::TheGameLogic;
use gamelogic::object::registry::OBJECT_REGISTRY;
use generals_game_domain::primitives::PLAYER_INDEX_INVALID;
use gamelogic::player::player_list;

/// Drag tolerance in pixels before starting area selection
/// Matches C++ Mouse.cpp m_dragTolerance
pub const DRAG_TOLERANCE: i32 = 5;

/// Drag tolerance in 3D units
/// Matches C++ Mouse.cpp m_dragTolerance3D
pub const DRAG_TOLERANCE_3D: f32 = 5.0;

/// World-space selection radius for click picking
const PICK_RADIUS_WORLD: f32 = 12.0;

/// Drag tolerance in milliseconds
/// Matches C++ Mouse.cpp m_dragToleranceMS
pub const DRAG_TOLERANCE_MS: u64 = 250;

/// Double-click time window (milliseconds) for mouse double-click selection
/// Matches C++ Mouse.cpp m_dragToleranceMS-adjacent click window
pub const DOUBLE_CLICK_TIME_MS: u64 = 500;

/// C++ SelectionXlat.cpp: `now - m_lastGroupSelTime < 20` logic frames
const CONTROL_GROUP_DOUBLE_TAP_FRAMES: u32 = 20;

fn is_alternate_mouse_enabled() -> bool {
    get_global_data()
        .map(|data| data.read().use_alternate_mouse)
        .unwrap_or(false)
}

fn selection_window_chain_blocks_world_input(mut window: Option<Rc<RefCell<GameWindow>>>) -> bool {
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
    fn has_kindof(&self, flag: u32) -> bool {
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
fn catalog_kind_of_flags(kind_names: &[String]) -> u32 {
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

/// Click tracking for double-click detection
/// Matches C++ SelectionXlat.cpp click tracking
#[derive(Debug, Clone)]
struct ClickInfo {
    position: ICoord2D,
    timestamp: Instant,
    button: MouseButton,
}

/// Mouse button enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Selection count by template (for selection feedback)
/// Matches C++ SelectionXlat.cpp SelectCountMap
type SelectCountMap = HashMap<String, usize>;

/// Selection Translator - Port of C++ SelectionTranslator
/// Original: GeneralsMD/Code/GameEngine/Include/GameClient/SelectionXlat.h:17-58
pub struct SelectionTranslator {
    // Mouse state tracking
    // Matches C++ SelectionXlat.h:24-25
    left_mouse_button_is_down: bool,
    drag_selecting: bool,

    // Group selection tracking
    // Matches C++ SelectionXlat.h:26-27
    last_group_sel_time: u32,
    last_group_sel_group: i32,

    // Feedback anchor points
    // Matches C++ SelectionXlat.h:28-29
    select_feedback_anchor: ICoord2D,
    deselect_feedback_anchor: ICoord2D,

    // Click detection
    // Matches C++ SelectionXlat.h:31
    right_button_down_time_ms: u32,
    last_click_info: Option<ClickInfo>,

    // Camera position for right-click detection
    // Matches C++ SelectionXlat.h:35
    deselect_down_camera_position: Coord3D,

    // Selection warning state
    // Matches C++ SelectionXlat.h:30
    displayed_max_warning: bool,

    // Selection count map
    // Matches C++ SelectionXlat.h:33
    select_count_map: SelectCountMap,

    // Control groups (0-9)
    // Matches C++ player squad hotkey system
    control_groups: [Vec<ObjectID>; 10],

    // Current selection
    current_selection: HashSet<ObjectID>,

    // Drawable registry (would be provided by game client in real implementation)
    drawable_registry: HashMap<DrawableID, SelectableDrawable>,
}

impl SelectionTranslator {
    pub fn new() -> Self {
        Self {
            left_mouse_button_is_down: false,
            drag_selecting: false,
            last_group_sel_time: 0,
            last_group_sel_group: -1,
            select_feedback_anchor: ICoord2D::default(),
            deselect_feedback_anchor: ICoord2D::default(),
            right_button_down_time_ms: 0,
            last_click_info: None,
            deselect_down_camera_position: Coord3D::default(),
            displayed_max_warning: false,
            select_count_map: HashMap::new(),
            control_groups: Default::default(),
            current_selection: HashSet::new(),
            drawable_registry: HashMap::new(),
        }
    }

    /// Register a drawable for selection
    pub fn register_drawable(&mut self, drawable: SelectableDrawable) {
        self.drawable_registry.insert(drawable.id, drawable);
    }

    fn max_select_count(ui: &mut crate::message_stream::ReceivingUi<'_>) -> i32 {
        ui.get_max_select_count()
    }

    fn exact_selection_port(
        ui: &crate::message_stream::ReceivingUi<'_>,
    ) -> Option<gamelogic::helpers::ClientSelectionPort> {
        crate::gui::ingame_ui::InGameUI::selection_port(ui)
    }

    fn exact_control_group_live_objects(
        group: u8,
        ui: &crate::message_stream::ReceivingUi<'_>,
    ) -> Option<Vec<ObjectID>> {
        let port = Self::exact_selection_port(ui)?;
        Some(
            port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
                .unwrap_or_default(),
        )
    }

    /// C++ `Player::processCreateTeamGameMessage` leftover `m_squads` / Squad xfer.
    fn write_leftover_player_create_team(group: u8, object_ids: &[ObjectID]) {
        let __arc_bind = player_list();
        let Ok(list) = __arc_bind.read() else { return; };
        let Some(player_arc) = list.get_local_player().cloned() else { return; };
        drop(list);
        let Ok(mut player) = player_arc.write() else { return; };
        player.process_create_team_game_message(group as i32, object_ids);
    }

    /// C++ `Player::processSelectTeamGameMessage` / `processAddTeamGameMessage`.
    fn write_leftover_player_select_team(group: u8, add: bool) {
        let __arc_bind = player_list();
        let Ok(list) = __arc_bind.read() else { return; };
        let Some(player_arc) = list.get_local_player().cloned() else { return; };
        drop(list);
        let Ok(mut player) = player_arc.write() else { return; };
        if add {
            player.process_add_team_game_message(group as i32);
        } else {
            player.process_select_team_game_message(group as i32);
        }
    }


    /// C++ `Squad::getLiveObjects` → `Object::isSelectable`. Not `CanSelectDrawable`
    /// (no contained / MASKED peel). Missing leftover objects stay live so the
    /// host registry can own garrisoned/transported riders.
    fn leftover_squad_member_is_live(object_id: ObjectID) -> bool {
        let Some(obj) = TheGameLogic::find_object_by_id(object_id) else {
            return true;
        };
        obj.try_read()
            .map(|guard| guard.is_selectable())
            .unwrap_or(true)
    }

    /// C++ SELECT_TEAM: `obj->getControllingPlayer() == player`.
    fn leftover_squad_member_is_local(object_id: ObjectID) -> bool {
        let Some(obj) = TheGameLogic::find_object_by_id(object_id) else {
            return true;
        };
        obj.try_read()
            .map(|guard| guard.is_locally_controlled())
            .unwrap_or(true)
    }

    fn selection_limit_reached(&self, ui: &mut crate::message_stream::ReceivingUi<'_>) -> bool {
        let max = Self::max_select_count(ui);
        max > 0 && self.current_selection.len() >= max as usize
    }

    fn warn_selection_limit_once(&mut self, ui: &mut crate::message_stream::ReceivingUi<'_>) {
        if self.displayed_max_warning {
            return;
        }
        let max = Self::max_select_count(ui);
        warn!("Maximum selection count ({}) reached", max);
        self.displayed_max_warning = true;
    }

    /// Collect selection facts in the receiving drawable owner's order.
    fn collect_drawables(
        &self,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<SelectableDrawable> {
        if let Some(view) = ui.pick_object_view() {
            return view.native_drawables.iter().filter_map(|native| {
                let fact = view.objects.iter().find(|fact| fact.object_id == native.object_id)?;
                let mut kind_of_flags = 0;
                if fact.selectable { kind_of_flags |= KINDOF_SELECTABLE; }
                if fact.force_attackable { kind_of_flags |= KINDOF_FORCEATTACKABLE; }
                if fact.always_selectable { kind_of_flags |= KINDOF_ALWAYS_SELECTABLE; }
                if fact.structure { kind_of_flags |= KINDOF_STRUCTURE; }
                if fact.infantry { kind_of_flags |= KINDOF_INFANTRY; }
                if fact.vehicle { kind_of_flags |= KINDOF_VEHICLE; }
                if fact.aircraft { kind_of_flags |= KINDOF_AIRCRAFT; }
                Some(SelectableDrawable {
                    id: fact.object_id,
                    object_id: fact.object_id,
                    position: Coord3D::new(fact.position[0], fact.position[1], fact.position[2]),
                    is_structure: fact.structure,
                    is_garrisonable_building: fact.garrisonable,
                    is_crate: fact.crate_object,
                    is_selectable: fact.selectable,
                    is_dead: fact.destroyed || fact.effectively_dead,
                    is_hidden: fact.hidden_for_local_player,
                    is_local_controlled: fact.locally_controlled,
                    kind_of_flags,
                    status_bits: (if fact.unselectable { OBJECT_STATUS_UNSELECTABLE } else { 0 })
                        | (if fact.masked { OBJECT_STATUS_MASKED } else { 0 }),
                    template_name: fact.template_name.clone(),
                    is_contained: fact.contained,
                    is_off_map: fact.off_map,
                    is_car_bomb: fact.car_bomb,
                })
            }).collect();
        }
        if !self.drawable_registry.is_empty() {
            return self.drawable_registry.values().cloned().collect();
        }

        // Host/presentation path: prefer drawable_registry above; empty factory
        // registry peels translator catalog residual (Wave 1016).
        if OBJECT_REGISTRY.is_empty() {
            let mut drawables = Vec::new();
            with_translator_catalog(|catalog| {
                for entry in catalog {
                    if !entry.selectable {
                        continue;
                    }
                    // Wave 1034/1035/1036/1061: C++ status + enemy stealth residual.
                    // Wave 1061: destroyed still selectable when AlwaysSelectable (C++ KINDOF).
                    if entry.unselectable || entry.sold || entry.masked {
                        continue;
                    }
                    if entry.destroyed && !translator_entry_has_kind(entry, "AlwaysSelectable") {
                        continue;
                    }
                    // C++ SelectionInfo: neutral/enemy effectively stealthed → no select.
                    if entry.effectively_stealthed && !translator_entry_is_local(entry) {
                        continue;
                    }
                    // FOW residual: shroud_status 0/1 clear-ish; >=2 fogged/black.
                    // Wave 1063: non-local fogged/black fail-closed (SelectionInfo parity).
                    // Local player may still select own units under FOW residual.
                    if entry.shroud_status >= 2 && !translator_entry_is_local(entry) {
                        continue;
                    }
                    if entry.shroud_status >= 3 {
                        continue;
                    }
                    let is_structure = translator_entry_has_kind(entry, "Structure");
                    let is_crate = translator_entry_has_kind(entry, "Crate");
                    let is_garrisonable_building = is_structure
                        && (translator_entry_has_kind(entry, "GarrisonableStructure")
                            || translator_entry_has_kind(entry, "Structure"));
                    // Wave 1037: KindOf residual bits for can_select (ForceAttackable/Structure/…, ui).
                    let kind_of_flags = catalog_kind_of_flags(&entry.kind_names);
                    drawables.push(SelectableDrawable {
                        id: entry.object_id,
                        object_id: entry.object_id,
                        position: Coord3D::new(
                            entry.position[0],
                            entry.position[1],
                            entry.position[2],
                        ),
                        is_structure,
                        is_garrisonable_building,
                        is_crate,
                        // Wave 1062: AlwaysSelectable dead units remain selectable (C++).
                        // Wave 1082: FOW fogged/black non-local residual also unselectable.
                        is_selectable: entry.selectable
                            && !entry.unselectable
                            && !entry.sold
                            && !entry.masked
                            && !(entry.effectively_stealthed && !translator_entry_is_local(entry))
                            && !(entry.shroud_status >= 2 && !translator_entry_is_local(entry))
                            && (!entry.destroyed
                                || translator_entry_has_kind(entry, "AlwaysSelectable")),
                        // Wave 1035/1062: destroyed residual maps to is_dead for can_select
                        // (AlwaysSelectable still passes can_select via kind_of_flags).
                        is_dead: entry.destroyed,
                        // Wave 1076: FOW is_hidden residual is non-local only (local units stay pickable).
                        is_hidden: entry.shroud_status >= 2 && !translator_entry_is_local(entry),
                        is_local_controlled: translator_entry_is_local(entry),
                        kind_of_flags,
                        // Wave 1034/1035: status residual from catalog.
                        status_bits: {
                            let mut bits = 0u32;
                            if entry.unselectable {
                                bits |= OBJECT_STATUS_UNSELECTABLE;
                            }
                            if entry.masked {
                                bits |= OBJECT_STATUS_MASKED;
                            }
                            bits
                        },
                        template_name: entry.template_name.clone(),
                        // Catalog residual carries no containment/off-map
                        // evidence; car-bomb mirrors the InGameUI catalog peel
                        // (CARBOMB kind name or active disguise).
                        is_contained: false,
                        is_off_map: false,
                        is_car_bomb: entry.disguised
                            || entry
                                .kind_names
                                .iter()
                                .any(|k| k.eq_ignore_ascii_case("CARBOMB")),
                    });
                }
            });
            return drawables;
        }

        if let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) {
            // Exact-world selection candidates: copy only C++ CanSelectDrawable
            // facts from the logic world bound to this receiving UI. An empty
            // roster is authoritative here; never fall through to whichever
            // compatibility registry is process-active.
            return port
                .selection_object_facts(ui.local_player_id())
                .into_iter()
                .map(|fact| {
                    let mut kind_of_flags = 0u32;
                    if fact.kind_selectable { kind_of_flags |= KINDOF_SELECTABLE; }
                    if fact.force_attackable { kind_of_flags |= KINDOF_FORCEATTACKABLE; }
                    if fact.always_selectable { kind_of_flags |= KINDOF_ALWAYS_SELECTABLE; }
                    if fact.structure { kind_of_flags |= KINDOF_STRUCTURE; }
                    if fact.infantry { kind_of_flags |= KINDOF_INFANTRY; }
                    if fact.vehicle { kind_of_flags |= KINDOF_VEHICLE; }
                    if fact.aircraft { kind_of_flags |= KINDOF_AIRCRAFT; }
                    SelectableDrawable {
                        id: fact.object_id,
                        object_id: fact.object_id,
                        position: Coord3D::new(fact.position.x, fact.position.y, fact.position.z),
                        is_structure: fact.structure,
                        is_garrisonable_building: fact.garrisonable,
                        is_crate: fact.crate_object,
                        is_selectable: fact.selectable,
                        is_dead: fact.effectively_dead || fact.destroyed,
                        is_hidden: fact.hidden_for_player,
                        is_local_controlled: fact.locally_controlled,
                        kind_of_flags,
                        status_bits: (if fact.unselectable { OBJECT_STATUS_UNSELECTABLE } else { 0 })
                            | (if fact.masked { OBJECT_STATUS_MASKED } else { 0 }),
                        template_name: fact.template_name.clone(),
                        is_contained: fact.contained,
                        is_off_map: fact.off_map,
                        is_car_bomb: fact.car_bomb,
                    }
                })
                .collect();
        }

        // Ownerless compatibility harness: preserve the legacy active-world lookup.
        let local_player_index = player_list()
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
            .unwrap_or(PLAYER_INDEX_INVALID);

        let mut drawables = Vec::new();
        for obj_ref in OBJECT_REGISTRY.get_all_objects() {
            let Ok(obj) = obj_ref.read() else {
                continue;
            };

            let shroud = obj.get_shrouded_status(local_player_index);
            let is_hidden = matches!(
                shroud,
                ObjectShroudStatus::Fogged
                    | ObjectShroudStatus::Shrouded
                    | ObjectShroudStatus::InvalidButPreviousValid
            );

            let status = obj.get_status_bits();
            let mut status_bits = 0u32;
            if status.contains(ObjectStatusMaskType::UNSELECTABLE) {
                status_bits |= OBJECT_STATUS_UNSELECTABLE;
            }
            if status.contains(ObjectStatusMaskType::MASKED) {
                status_bits |= OBJECT_STATUS_MASKED;
            }

            let mut kind_of_flags = 0u32;
            if obj.is_kind_of(KindOf::Selectable) {
                kind_of_flags |= KINDOF_SELECTABLE;
            }
            if obj.is_kind_of(KindOf::ForceAttackable) {
                kind_of_flags |= KINDOF_FORCEATTACKABLE;
            }
            if obj.is_kind_of(KindOf::AlwaysSelectable) {
                kind_of_flags |= KINDOF_ALWAYS_SELECTABLE;
            }
            if obj.is_kind_of(KindOf::Structure) {
                kind_of_flags |= KINDOF_STRUCTURE;
            }
            if obj.is_kind_of(KindOf::Infantry) {
                kind_of_flags |= KINDOF_INFANTRY;
            }
            if obj.is_kind_of(KindOf::Vehicle) {
                kind_of_flags |= KINDOF_VEHICLE;
            }
            if obj.is_kind_of(KindOf::Aircraft) {
                kind_of_flags |= KINDOF_AIRCRAFT;
            }

            let pos = obj.get_position();
            let is_garrisonable_building = obj
                .get_contain()
                .and_then(|contain| contain.lock().ok().map(|guard| guard.is_garrisonable()))
                .unwrap_or(false);
            drawables.push(SelectableDrawable {
                id: obj.get_id(),
                object_id: obj.get_id(),
                position: Coord3D::new(pos.x, pos.y, pos.z),
                is_structure: obj.is_structure(),
                is_garrisonable_building,
                is_crate: obj.is_kind_of(KindOf::Crate),
                is_selectable: obj.is_selectable(),
                is_dead: obj.is_effectively_dead() || obj.is_destroyed(),
                is_hidden,
                is_local_controlled: obj.is_locally_controlled(),
                kind_of_flags,
                status_bits,
                template_name: obj.get_template_name().to_string(),
                is_contained: obj.is_contained(),
                is_off_map: obj.is_off_map(),
                is_car_bomb: obj.test_status(generals_sim::object::ObjectStatusTypes::IsCarBomb),
            });
        }

        drawables
    }

    fn current_selection_context_counts(
        &self,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> (usize, usize, usize) {
        let mut mine = 0usize;
        let mut other = 0usize;
        let mut mine_infantry = 0usize;

        for drawable in self.collect_drawables(ui) {
            if !self.current_selection.contains(&drawable.object_id) {
                continue;
            }

            if drawable.is_local_controlled {
                mine += 1;
                if drawable.has_kindof(KINDOF_INFANTRY) {
                    mine_infantry += 1;
                }
            } else {
                other += 1;
            }
        }

        (mine, other, mine_infantry)
    }

    fn should_short_circuit_selection_for_context_command(
        &self,
        clicked: &SelectableDrawable,
        selection_is_point: bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> bool {
        if ui.is_in_force_attack_mode()
            || ui.is_in_force_move_to_mode()
            || is_alternate_mouse_enabled()
        {
            return false;
        }

        let (current_mine, current_other, current_mine_infantry) =
            self.current_selection_context_counts(ui);
        if current_other > 0 || current_mine == 0 {
            return false;
        }

        if clicked.is_garrisonable_building {
            return current_mine_infantry > 0 || selection_is_point;
        }

        if clicked.is_crate && selection_is_point {
            return true;
        }

        if clicked.is_local_controlled {
            return selection_is_point && !ui.is_in_prefer_selection_mode();
        }

        selection_is_point
    }

    fn screen_to_world(&self, screen: &ICoord2D) -> Option<Coord3D> {
        let screen_pt = IPoint2::new(screen.x, screen.y);
        with_tactical_view_ref(|view| {
            view.screen_to_world(&screen_pt)
                .ok()
                .map(|pt| Coord3D::new(pt.x, pt.y, pt.z))
        })
    }

    fn world_to_screen(&self, world: &Coord3D) -> Option<(f32, f32)> {
        let point = Point3::new(world.x, world.y, world.z);
        with_tactical_view_ref(|view| {
            view.world_to_screen(&point)
                .map(|pt| (pt.x as f32, pt.y as f32))
        })
    }

    fn current_camera_position(&self) -> Coord3D {
        with_tactical_view_ref(|view| {
            let pos = view.position();
            Coord3D::new(pos.x, pos.y, pos.z)
        })
    }

    /// Deselect all drawables
    /// Port of C++ deselectAll() from SelectionXlat.cpp:205-210
    fn deselect_all(&mut self) {
        debug!("Deselecting all units");
        self.current_selection.clear();
        self.select_count_map.clear();
        self.displayed_max_warning = false;
    }

    /// Select a single drawable without sound
    /// Port of C++ selectSingleDrawableWithoutSound() from SelectionXlat.cpp:217-235
    fn select_single_drawable_without_sound(
        &mut self,
        drawable_id: DrawableID,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> bool {
        // Deselect everything else
        self.deselect_all();

        // Select the drawable
        if let Some(drawable) = self
            .collect_drawables(ui)
            .into_iter()
            .find(|drawable| drawable.id == drawable_id)
        {
            if drawable.can_select(false, window_query, ui) {
                self.current_selection.insert(drawable.object_id);
                debug!("Selected single drawable: {}", drawable_id);
                return true;
            }
        }

        false
    }

    /// Check if mouse click was within drag tolerance
    /// Port of C++ Mouse::isClick() from Mouse.cpp:372-388
    fn is_click(
        &self,
        anchor: &ICoord2D,
        dest: &ICoord2D,
        previous_time: Instant,
        current_time: Instant,
    ) -> bool {
        let delta_x = (anchor.x - dest.x).abs();
        let delta_y = (anchor.y - dest.y).abs();
        let duration = current_time.duration_since(previous_time);

        // Check if mouse hasn't moved further than tolerance distance
        // or the click took less than tolerance duration
        // Matches C++ Mouse.cpp:381-386
        if delta_x > DRAG_TOLERANCE
            || delta_y > DRAG_TOLERANCE
            || duration.as_millis() > DRAG_TOLERANCE_MS as u128
        {
            return false;
        }

        true
    }

    /// Handle left mouse button down
    /// Port of C++ MSG_RAW_MOUSE_LEFT_BUTTON_DOWN from SelectionXlat.cpp:893-899
    fn handle_left_button_down(&mut self, position: ICoord2D) {
        // Cannot actually start area selection yet - have to wait for cursor to move a bit
        // Matches C++ SelectionXlat.cpp:895-897
        self.left_mouse_button_is_down = true;
        self.select_feedback_anchor = position;
    }

    /// Handle mouse position updates
    /// Port of C++ MSG_RAW_MOUSE_POSITION from SelectionXlat.cpp:383-450
    fn handle_mouse_position(
        &mut self,
        position: ICoord2D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        if self.left_mouse_button_is_down {
            let delta_x = (position.x - self.select_feedback_anchor.x).abs();
            let delta_y = (position.y - self.select_feedback_anchor.y).abs();

            // If mouse has moved while left button is down, begin drag selection
            // Matches C++ SelectionXlat.cpp:399-408
            if (delta_x > DRAG_TOLERANCE || delta_y > DRAG_TOLERANCE) && !self.drag_selecting {
                self.drag_selecting = true;
                ui.set_selecting(true);
                debug!(
                    "Started drag selection at {:?}",
                    self.select_feedback_anchor
                );
            }

            // Create "hint" messages defining selection region under construction
            // Matches C++ SelectionXlat.cpp:410-420
            if self.drag_selecting {
                // Would create MSG_AREA_SELECTION_HINT here in full implementation
                debug!(
                    "Drag selecting: {:?} to {:?}",
                    self.select_feedback_anchor, position
                );
            }
        }
    }

    /// Handle left mouse button up (click or drag selection)
    /// Port of C++ MSG_RAW_MOUSE_LEFT_BUTTON_UP from SelectionXlat.cpp:905-950
    fn handle_left_button_up(
        &mut self,
        position: ICoord2D,
        modifiers: KeyModifiers,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        self.left_mouse_button_is_down = false;

        if self.drag_selecting {
            // Stop drag selecting
            // Matches C++ SelectionXlat.cpp:909-915
            self.drag_selecting = false;
            ui.set_selecting(false);
            debug!("Ended drag selection");

            let region = self.build_region(&self.select_feedback_anchor, &position);
            // C++ emits MSG_AREA_SELECTION here and resolves selection in that path.
            messages.push(GameMessageType::AreaSelection(region));
        } else {
            ui.set_selecting(false);
            // Raw left-up only resolves selection on the higher-level click path now.
            // Preserve the C++ alternate-mouse blank-click deselect behavior here, and
            // otherwise forward a click message so selection and context-command guards
            // happen in the click pipeline.
            let pending_command_active = ui.get_pending_command().is_some();
            let pending_place_source_object_id = ui.get_pending_place_source_object_id();
            let is_blank_click = modifiers.bits() == 0;
            let use_alternate_mouse = is_alternate_mouse_enabled();
            let prevent_deselect_for_one_click =
                ui.get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click();

            if is_blank_click
                && !pending_command_active
                && use_alternate_mouse
                && pending_place_source_object_id == 0
            {
                if prevent_deselect_for_one_click {
                    ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
                        false,
                    );
                } else if !self.current_selection.is_empty() {
                    self.deselect_all();
                    messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
                }
            } else {
                messages.push(GameMessageType::MouseLeftClick(
                    IRegion2D {
                        x: position.x,
                        y: position.y,
                        width: 0,
                        height: 0,
                    },
                    modifiers.bits() as u32,
                ));
            }
        }

        messages
    }

    /// Handle high-level left click selection.
    /// Mirrors C++ MSG_MOUSE_LEFT_CLICK from SelectionXlat.cpp:575-646.
    fn handle_mouse_left_click(
        &mut self,
        region: IRegion2D,
        modifiers: KeyModifiers,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if region.width != 0 || region.height != 0 {
            return messages;
        }

        if ui.is_quit_menu_visible() {
            return messages;
        }

        if ui.get_pending_command().is_some() {
            return messages;
        }

        let Some(clicked) = self.find_drawable_at_position(
            &ICoord2D {
                x: region.x,
                y: region.y,
            },
            window_query,
            ui,
        ) else {
            return messages;
        };

        // C++ SelectionXlat short-circuits to context-command handling before committing a
        // selection change when the click target can drive a command for the current selection.
        if self.should_short_circuit_selection_for_context_command(&clicked, true, ui) {
            return messages;
        }

        let add_to_group =
            modifiers.contains(KeyModifiers::SHIFT) || ui.is_in_prefer_selection_mode();

        if add_to_group && self.current_selection.contains(&clicked.object_id) {
            self.current_selection.remove(&clicked.object_id);
            messages.push(GameMessageType::RemoveFromSelectedGroup(vec![
                clicked.object_id,
            ]));
            return messages;
        }

        if !add_to_group {
            self.deselect_all();
        }

        if !self.selection_limit_reached(ui) && self.current_selection.insert(clicked.object_id) {
            messages.push(GameMessageType::CreateSelectedGroup(
                !add_to_group,
                vec![clicked.object_id],
            ));
        } else if self.selection_limit_reached(ui) {
            self.warn_selection_limit_once(ui);
        }

        messages
    }

    /// Handle right mouse button down
    /// Port of C++ MSG_RAW_MOUSE_RIGHT_BUTTON_DOWN from SelectionXlat.cpp:953-964
    fn handle_right_button_down(
        &mut self,
        position: ICoord2D,
        time: u32,
        camera_position: Coord3D,
    ) {
        // Track position for click detection
        // Matches C++ SelectionXlat.cpp:959-961
        self.deselect_feedback_anchor = position;
        self.right_button_down_time_ms = time;
        self.deselect_down_camera_position = camera_position;
    }

    /// Handle right mouse button up
    /// Port of C++ MSG_RAW_MOUSE_RIGHT_BUTTON_UP from SelectionXlat.cpp:966-1028
    fn handle_right_button_up(
        &mut self,
        position: ICoord2D,
        time: u32,
        camera_position: Coord3D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        let delta_x = (self.deselect_feedback_anchor.x - position.x).abs();
        let delta_y = (self.deselect_feedback_anchor.y - position.y).abs();

        // Calculate camera movement
        // Matches C++ SelectionXlat.cpp:973-974
        let camera_delta = Coord3D {
            x: camera_position.x - self.deselect_down_camera_position.x,
            y: camera_position.y - self.deselect_down_camera_position.y,
            z: camera_position.z - self.deselect_down_camera_position.z,
        };
        let camera_distance = (camera_delta.x * camera_delta.x
            + camera_delta.y * camera_delta.y
            + camera_delta.z * camera_delta.z)
            .sqrt();

        // Check if this was a click or drag
        // Matches C++ SelectionXlat.cpp:982-1000
        let mut is_click = true;

        if delta_x > DRAG_TOLERANCE || delta_y > DRAG_TOLERANCE {
            is_click = false;
        }

        if time.wrapping_sub(self.right_button_down_time_ms) as u64 > DRAG_TOLERANCE_MS {
            is_click = false;
        }

        if camera_distance > DRAG_TOLERANCE_3D {
            is_click = false;
        }

        // Right click behavior (not right drag)
        // Matches C++ SelectionXlat.cpp:1002-1025
        if is_click {
            if ui.get_pending_command().is_some() {
                // Cancel GUI command mode and do not touch selection.
                ui.clear_pending_command();
                ui.set_scrolling(false);
                return messages;
            }

            let use_alternate_mouse = is_alternate_mouse_enabled();
            let pending_place_source_object_id = ui.get_pending_place_source_object_id();

            if (!use_alternate_mouse || pending_place_source_object_id != 0)
                && !self.current_selection.is_empty()
            {
                self.deselect_all();
                messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
            }
        }

        messages
    }

    /// Handle double-click selection
    /// Port of C++ MSG_MOUSE_LEFT_DOUBLE_CLICK from SelectionXlat.cpp:453-522
    fn handle_double_click(
        &mut self,
        position: ICoord2D,
        modifiers: KeyModifiers,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if ui.is_quit_menu_visible() || ui.get_pending_command().is_some() {
            return messages;
        }

        if ui.is_in_force_attack_mode() {
            return messages;
        }

        // Double-click selects all units of same type
        // Matches C++ SelectionXlat.cpp:458-520

        // Find drawable at click position
        if let Some(clicked_drawable) = self.find_drawable_at_position(&position, window_query, ui)
        {
            if !clicked_drawable.is_mass_selectable() {
                return messages;
            }

            // C++ SelectionXlat.cpp:480-483: the picked object must be locally
            // controlled or the double click propagates without selecting.
            if !clicked_drawable.is_local_controlled {
                return messages;
            }

            // Select all matching units
            // Matches C++ SelectionXlat.cpp:488-501
            let select_across_map = modifiers.contains(KeyModifiers::ALT);
            // C++ snapshots the current selection in prefer-selection mode
            // and re-adds it after the match pass (SelectionXlat.cpp:486-517);
            // the single-click residual models both that snapshot and SHIFT
            // as add-to-group, so the double-click path follows it.
            let add_to_group =
                modifiers.contains(KeyModifiers::SHIFT) || ui.is_in_prefer_selection_mode();

            let matching = if select_across_map {
                self.collect_matching_across_map(clicked_drawable.object_id, window_query, ui)
            } else {
                self.collect_matching_across_screen(clicked_drawable.object_id, window_query, ui)
            };

            if !add_to_group {
                self.deselect_all();
            }

            let mut added = Vec::new();
            // C++ `selectSingleDrawableWithoutSound(picked)`: the picked unit
            // is selected first even when no similar unit matches.
            if self.current_selection.insert(clicked_drawable.object_id) {
                added.push(clicked_drawable.object_id);
            }
            for id in matching {
                if self.selection_limit_reached(ui) {
                    self.warn_selection_limit_once(ui);
                    break;
                }
                if self.current_selection.insert(id) {
                    added.push(id);
                }
            }

            if !added.is_empty() {
                // C++ selectMatchingAcrossRegion posts MSG_CREATE_SELECTED_GROUP_NO_SOUND.
                messages.push(GameMessageType::CreateSelectedGroupNoSound(
                    !add_to_group,
                    added,
                ));
            }
        }

        messages
    }

    /// Handle control group creation (Ctrl+0-9)
    /// Port of C++ MSG_META_CREATE_TEAM0-9 from SelectionXlat.cpp:1031-1060
    fn handle_create_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group < 10 {
            debug!("Creating control group {}", group);

            // Assign selected items to a group.
            // C++ SelectionXlat.cpp:1051-1058 iterates the client drawable
            // linked list in creation order — not selection order — keeping
            // only drawables that are selected and locally controlled, so
            // recall ordering, double-tap camera target, and command source
            // scanning match across peers.
            let drawables = self.collect_drawables(ui);
            let mut selected: Vec<_> = drawables
                .iter()
                .filter(|d| d.is_local_controlled && self.current_selection.contains(&d.object_id))
                .map(|d| d.object_id)
                .collect();
            // Harness residual: the fallback registries are filtered pick
            // lists rather than the full C++ drawable list, so selected ids
            // with no drawable entry keep their prior inclusion — ordered
            // deterministically by ascending id (creation order).
            let mut leftovers: Vec<_> = self
                .current_selection
                .iter()
                .copied()
                .filter(|id| !drawables.iter().any(|d| d.object_id == *id))
                .collect();
            leftovers.sort_unstable();
            selected.extend(leftovers);
            // C++ Player::processCreateTeamGameMessage evicts each object from every other squad.
            for (index, members) in self.control_groups.iter_mut().enumerate() {
                if index == group as usize {
                    continue;
                }
                members.retain(|id| !selected.contains(id));
            }
            self.control_groups[group as usize] = selected.clone();
            if let Some(port) = Self::exact_selection_port(ui) {
                // Exact-world production: C++ Player::processCreateTeamGameMessage
                // runs against the receiving world's local player/squads. The
                // ownerless write below remains only for harnesses with no bound world.
                let _ = port.create_player_hotkey_squad(
                    ui.local_player_id(),
                    group as i32,
                    &selected,
                );
            } else {
                Self::write_leftover_player_create_team(group, &selected);
            }

            messages.push(GameMessageType::CreateTeamSlot(group));
        }

        messages
    }

    /// Handle control group selection (0-9)
    /// Port of C++ MSG_META_SELECT_TEAM0-9 from SelectionXlat.cpp:1063-1134
    fn handle_select_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group < 10 {
            debug!("Selecting control group {}", group);

            let exact_port = Self::exact_selection_port(ui);
            let now = exact_port
                .as_ref()
                .map(gamelogic::helpers::ClientSelectionPort::logic_frame)
                .unwrap_or_else(TheGameLogic::get_frame);
            if self.last_group_sel_time == 0 {
                self.last_group_sel_time = now;
            }

            // C++ SelectionXlat.cpp:1086-1103 — double-tap jumps the camera
            if now.saturating_sub(self.last_group_sel_time) < CONTROL_GROUP_DOUBLE_TAP_FRAMES
                && group as i32 == self.last_group_sel_group
            {
                debug!("Double-tap select control group {}", group);
                self.look_at_control_group(group, ui);
            } else {
                self.deselect_all();

                let mut selected_ids = Vec::new();
                let exact_group = exact_port.as_ref().and_then(|port| {
                    port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
                });
                let group_ids = exact_group.clone().unwrap_or_else(|| {
                    if exact_port.is_some() {
                        Vec::new()
                    } else {
                        self.control_groups[group as usize].clone()
                    }
                });
                let exact_drawables = exact_port.as_ref().map(|_| self.collect_drawables(ui));
                for object_id in group_ids {
                    if exact_port.is_some() {
                        let controlled = exact_drawables
                            .as_ref()
                            .and_then(|drawables| {
                                drawables.iter().find(|drawable| drawable.object_id == object_id)
                            })
                            .map(|drawable| drawable.is_local_controlled)
                            .unwrap_or(false);
                        if !controlled {
                            continue;
                        }
                    } else {
                        if !Self::leftover_squad_member_is_live(object_id) {
                            continue;
                        }
                        if !Self::leftover_squad_member_is_local(object_id) {
                            continue;
                        }
                    }
                    if self.selection_limit_reached(ui) {
                        self.warn_selection_limit_once(ui);
                        break;
                    }
                    if self.current_selection.insert(object_id) {
                        selected_ids.push(object_id);
                    }
                }
                if !selected_ids.is_empty() {
                    messages.push(GameMessageType::CreateSelectedGroup(true, selected_ids));
                } else {
                    messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
                }
                messages.push(GameMessageType::SelectTeamSlot(group));
                if let Some(port) = exact_port.as_ref() {
                    let _ = port.process_player_hotkey_squad_selection(
                        ui.local_player_id(),
                        group as i32,
                        false,
                    );
                } else {
                    Self::write_leftover_player_select_team(group, false);
                }
                if let Some(msg) = messages.first() {
                    crate::message_stream::translators::play_voice_for_command(
                        self.current_selection.iter().copied(),
                        msg,
                        ui,
                    );
                }
            }

            self.last_group_sel_time = now;
            self.last_group_sel_group = group as i32;
        }

        messages
    }

    /// Handle adding a control group to current selection (Shift+0-9)
    /// Port of C++ MSG_META_ADD_TEAM0-9 from SelectionXlat.cpp:1136-1214
    fn handle_add_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group >= 10 {
            return messages;
        }

        debug!("Adding control group {} to selection", group);

        let exact_port = Self::exact_selection_port(ui);
        let now = exact_port
            .as_ref()
            .map(gamelogic::helpers::ClientSelectionPort::logic_frame)
            .unwrap_or_else(TheGameLogic::get_frame);
        if self.last_group_sel_time == 0 {
            self.last_group_sel_time = now;
        }
        if now.saturating_sub(self.last_group_sel_time) < CONTROL_GROUP_DOUBLE_TAP_FRAMES
            && group as i32 == self.last_group_sel_group
        {
            self.look_at_control_group(group, ui);
            self.last_group_sel_time = now;
            self.last_group_sel_group = group as i32;
            return messages;
        }

        // If a structure is selected, clear selection before adding (C++ exploit guard).
        let drawables = self.collect_drawables(ui);
        let has_structure_selected = self.current_selection.iter().any(|id| {
            drawables
                .iter()
                .find(|d| d.object_id == *id)
                .is_some_and(|d| d.is_structure)
        });
        if has_structure_selected {
            self.deselect_all();
        }

        let mut added = Vec::new();
        let exact_group = exact_port.as_ref().and_then(|port| {
            port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
        });
        let group_ids = exact_group.unwrap_or_else(|| {
            if exact_port.is_some() {
                Vec::new()
            } else {
                self.control_groups[group as usize].clone()
            }
        });
        for object_id in group_ids {
            if exact_port.is_none() && !Self::leftover_squad_member_is_live(object_id) {
                continue;
            }
            if self.selection_limit_reached(ui) {
                self.warn_selection_limit_once(ui);
                break;
            }
            if self.current_selection.insert(object_id) {
                added.push(object_id);
            }
        }

        if !added.is_empty() {
            messages.push(GameMessageType::CreateSelectedGroup(false, added));
        }
        messages.push(GameMessageType::AddTeamSlot(group));
        if let Some(port) = exact_port.as_ref() {
            let _ = port.process_player_hotkey_squad_selection(
                ui.local_player_id(),
                group as i32,
                true,
            );
        } else {
            Self::write_leftover_player_select_team(group, true);
        }

        self.last_group_sel_time = now;
        self.last_group_sel_group = group as i32;

        messages
    }

    /// Handle view-only control group hotkeys (Alt+0-9 in retail bindings).
    /// Matches C++ MSG_META_VIEW_TEAM0-9: `if (group >= 1 && group <= 10)`.
    /// VIEW_TEAM0 is a silent no-op; `getHotkeySquad(10)` is NULL.
    fn handle_view_control_group(
        &self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        if group < 1 || group > 9 {
            return;
        }
        self.look_at_control_group(group, ui);
    }

    /// Center the tactical view on the last live object in a hotkey squad.
    /// C++ `TheTacticalView->lookAt(objlist[numObjs-1]->getDrawable()->getPosition())`.
    fn look_at_control_group(&self, group: u8, ui: &mut crate::message_stream::ReceivingUi<'_>) {
        if group >= 10 {
            return;
        }

        let drawables = self.collect_drawables(ui);
        let exact_group = Self::exact_control_group_live_objects(group, ui);
        let local_group;
        let group_ids: &[ObjectID] = if let Some(exact) = exact_group.as_ref() {
            exact
        } else {
            local_group = self.control_groups[group as usize].clone();
            &local_group
        };
        let last_live = group_ids
            .iter()
            .rev()
            .find_map(|id| {
                drawables
                    .iter()
                    .find(|drawable| drawable.object_id == *id && !drawable.is_dead)
            });
        let Some(drawable) = last_live else {
            return;
        };

        let target = Point3::new(
            drawable.position.x,
            drawable.position.y,
            drawable.position.z,
        );
        with_tactical_view(|view| view.look_at(&target));
    }

    /// Build a rectangular region from two points
    /// Matches C++ buildRegion() helper function
    fn build_region(&self, anchor: &ICoord2D, point: &ICoord2D) -> IRegion2D {
        let min_x = anchor.x.min(point.x);
        let min_y = anchor.y.min(point.y);
        let max_x = anchor.x.max(point.x);
        let max_y = anchor.y.max(point.y);

        IRegion2D {
            x: min_x,
            y: min_y,
            width: max_x - min_x,
            height: max_y - min_y,
        }
    }

    /// Find drawable at screen position.
    fn find_drawable_at_position(
        &self,
        position: &ICoord2D,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Option<SelectableDrawable> {
        if let Some(view) = ui.pick_object_view() {
            let camera = view.camera.as_ref()?;
            let drawables: Vec<_> = self.collect_drawables(ui).into_iter()
                .filter(|drawable| drawable.can_select(false, window_query, ui))
                .collect();
            let candidates: Vec<_> = view.native_drawables.iter().copied()
                .filter(|candidate| drawables.iter().any(|d| d.object_id == candidate.object_id))
                .collect();
            let picked = crate::display::view::pick_native_drawable_from_facts(
                &IPoint2::new(position.x, position.y),
                &mut |x, y| window_query(x, y, ui),
                camera,
                &candidates,
            )?;
            return drawables.into_iter().find(|d| d.object_id == picked);
        }
        let world = self.screen_to_world(position)?;
        let max_dist_sq = PICK_RADIUS_WORLD * PICK_RADIUS_WORLD;

        self.collect_drawables(ui)
            .into_iter()
            .filter(|d| d.can_select(false, window_query, ui))
            .filter_map(|d| {
                let dx = d.position.x - world.x;
                let dy = d.position.y - world.y;
                let dist_sq = dx * dx + dy * dy;
                (dist_sq <= max_dist_sq).then_some((dist_sq, d))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, d)| d)
    }

    /// C++ `ThingTemplate::isEquivalentTo` (`ThingTemplate.cpp:1454-1494`) by
    /// template name through the active thing factory: identity, final
    /// override, reskin chain, and build variations — not a prefix compare.
    fn templates_equivalent_for_type_select(a: &str, b: &str) -> bool {
        if a.eq_ignore_ascii_case(b) {
            return true;
        }
        if a.is_empty() || b.is_empty() {
            return false;
        }
        let Ok(factory_guard) = game_engine::common::thing::get_thing_factory() else {
            return false;
        };
        let Some(factory) = factory_guard.as_ref() else {
            return false;
        };
        let Some(ta) = factory.find_template(a, false) else {
            return false;
        };
        let Some(tb) = factory.find_template(b, false) else {
            return false;
        };
        ta.is_equivalent_to(&*tb)
    }

    /// C++ `similarUnitSelection` (`InGameUI.cpp:150-199`): a candidate matches
    /// when its template is equivalent to the seed template — or when the seed
    /// selection is a car bomb and the candidate also carries
    /// `OBJECT_STATUS_IS_CARBOMB` — and it is locally controlled, not
    /// contained, mass selectable, and not off-map. Already-selected drawables
    /// are not re-added; the insertion into `current_selection` dedups them.
    fn similar_unit_matches(
        candidate: &SelectableDrawable,
        seed_template: &str,
        seed_car_bomb: bool,
    ) -> bool {
        if !candidate.is_local_controlled
            || candidate.is_contained
            || !candidate.is_mass_selectable()
            || candidate.is_off_map
        {
            return false;
        }
        Self::templates_equivalent_for_type_select(seed_template, &candidate.template_name)
            || (seed_car_bomb && candidate.is_car_bomb)
    }

    fn collect_matching_across_map(
        &self,
        template_object_id: ObjectID,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<ObjectID> {
        let _ = window_query;
        let drawables = self.collect_drawables(ui);
        let Some(reference) = drawables.iter().find(|d| d.object_id == template_object_id) else {
            return Vec::new();
        };
        let seed_template = reference.template_name.clone();
        let seed_car_bomb = reference.is_car_bomb;

        // C++ `selectMatchingAcrossRegion(NULL)` iterates the map drawables
        // with `similarUnitSelection` only — no `CanSelectDrawable` pass.
        let mut matching: Vec<ObjectID> = drawables
            .into_iter()
            .filter(|d| Self::similar_unit_matches(d, &seed_template, seed_car_bomb))
            .map(|d| d.object_id)
            .collect();

        matching.sort_unstable();
        matching
    }

    fn collect_matching_across_screen(
        &self,
        template_object_id: ObjectID,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<ObjectID> {
        let _ = window_query;
        let receiving_camera = ui.pick_object_view().map(|view| view.camera);
        let (screen_x, screen_y, screen_w, screen_h) = match receiving_camera {
            Some(Some(camera)) => (camera.viewport_origin[0], camera.viewport_origin[1], camera.viewport_size[0], camera.viewport_size[1]),
            Some(None) => return Vec::new(),
            None => with_tactical_view_ref(|view| (0, 0, view.width(), view.height())),
        };
        let drawables = self.collect_drawables(ui);
        let Some(reference) = drawables.iter().find(|d| d.object_id == template_object_id) else {
            return Vec::new();
        };
        let seed_template = reference.template_name.clone();
        let seed_car_bomb = reference.is_car_bomb;

        // C++ `selectMatchingAcrossScreen` projects the screen region and
        // iterates it with `similarUnitSelection` only.
        let mut matching: Vec<ObjectID> = drawables
            .into_iter()
            .filter(|d| Self::similar_unit_matches(d, &seed_template, seed_car_bomb))
            .filter(|d| {
                let point = Point3::new(d.position.x, d.position.y, d.position.z);
                let screen = match receiving_camera {
                    Some(Some(camera)) => crate::display::view::world_to_screen_from_pick_camera(&point, &camera),
                    Some(None) => None,
                    None => with_tactical_view_ref(|view| view.world_to_screen(&point)),
                };
                screen.map(|screen| {
                        screen.x >= screen_x && screen.y >= screen_y && screen.x <= screen_x + screen_w && screen.y <= screen_y + screen_h
                    })
                    .unwrap_or(false)
            })
            .map(|d| d.object_id)
            .collect();

        matching.sort_unstable();
        matching
    }

    fn find_drawables_in_region(
        &self,
        region: &IRegion2D,
        drag_selecting: bool,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<SelectableDrawable> {
        let min_x = region.x.min(region.x + region.width);
        let min_y = region.y.min(region.y + region.height);
        let max_x = region.x.max(region.x + region.width);
        let max_y = region.y.max(region.y + region.height);
        let receiving_camera = ui.pick_object_view().map(|view| view.camera);

        let out: Vec<SelectableDrawable> = self
            .collect_drawables(ui)
            .into_iter()
            .filter(|d| d.can_select(drag_selecting, window_query, ui))
            .filter(|d| {
                let point = Point3::new(d.position.x, d.position.y, d.position.z);
                let screen = match receiving_camera {
                    Some(Some(camera)) => crate::display::view::world_to_screen_from_pick_camera(&point, &camera),
                    Some(None) => None,
                    None => with_tactical_view_ref(|view| view.world_to_screen(&point)),
                };
                screen.map(|screen| {
                        let x = screen.x;
                        let y = screen.y;
                        x >= min_x && x <= max_x && y >= min_y && y <= max_y
                    })
                    .unwrap_or(false)
            })
            .collect();

        // The receiving native drawable roster supplies the source visitation order.
        out
    }

    /// Public accessors for control bar integration
    /// Matches C++ SelectionXlat.h:48-51
    pub fn set_drag_selecting(&mut self, drag_select: bool) {
        self.drag_selecting = drag_select;
    }

    pub fn set_left_mouse_button(&mut self, state: bool) {
        self.left_mouse_button_is_down = state;
    }

    pub fn is_hand_of_god_selection_mode(&self) -> bool {
        // Debug mode for instantly killing units by clicking
        // Matches C++ SelectionXlat.h:54-55
        false
    }
}

impl Default for SelectionTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionTranslator {
    pub fn translate_with_window_query(
        &mut self,
        msg: &GameMessage,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> GameMessageDisposition {
        let is_mouse_click_message = matches!(
            msg.get_type(),
            GameMessageType::MouseLeftClick(..) | GameMessageType::MouseLeftDoubleClick(..)
        );

        let new_messages = match msg.get_type() {
            // Mouse position tracking
            GameMessageType::RawMousePosition(pos) => {
                self.handle_mouse_position(pos.clone(), ui);
                Vec::new()
            }

            // Left mouse button
            GameMessageType::RawMouseLeftButtonDown(pos, modifiers, _time) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                let _ = modifiers;
                self.handle_left_button_down(pos.clone());
                Vec::new()
            }

            GameMessageType::RawMouseLeftButtonUp(pos, modifiers, _time) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                self.handle_left_button_up(pos.clone(), modifiers, ui)
            }

            GameMessageType::MouseLeftClick(region, modifiers) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                self.handle_mouse_left_click(region.clone(), modifiers, window_query, ui)
            }

            GameMessageType::MouseLeftDoubleClick(region, modifiers) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                let pos = ICoord2D {
                    x: region.x,
                    y: region.y,
                };
                self.handle_double_click(pos, modifiers, window_query, ui)
            }

            // Right mouse button
            GameMessageType::RawMouseRightButtonDown(pos, _modifiers, time) => {
                self.handle_right_button_down(pos.clone(), *time, self.current_camera_position());
                return GameMessageDisposition::KeepMessage;
            }

            GameMessageType::RawMouseRightButtonUp(pos, _modifiers, time) => {
                let pending_before = ui.get_pending_command().is_some();
                let new_messages = self.handle_right_button_up(
                    pos.clone(),
                    *time,
                    self.current_camera_position(),
                    ui,
                );
                for new_msg in new_messages {
                    ui.emit(GameMessage::new(new_msg));
                }

                // Match C++ SelectionXlat behavior: consume raw right-up only when it cancels
                // GUI command mode; otherwise keep it so CommandXlat can evaluate click context.
                if pending_before && ui.get_pending_command().is_none() {
                    return GameMessageDisposition::DestroyMessage;
                }
                return GameMessageDisposition::KeepMessage;
            }

            // Control group creation (Ctrl+0-9)
            GameMessageType::MetaCreateTeam(group) => self.handle_create_control_group(*group, ui),

            // Control group selection (0-9)
            GameMessageType::MetaSelectTeam(group) => self.handle_select_control_group(*group, ui),

            // Control group add (Shift+0-9)
            GameMessageType::MetaAddTeam(group) => self.handle_add_control_group(*group, ui),

            GameMessageType::MetaViewTeam(group) => {
                self.handle_view_control_group(*group, ui);
                return GameMessageDisposition::DestroyMessage;
            }

            // Match C++ SelectionXlat MSG_META_OPTIONS behavior:
            // stop left-button selection feedback state, then let CommandXlat process options.
            GameMessageType::MetaOptions => {
                self.left_mouse_button_is_down = false;
                self.drag_selecting = false;
                ui.set_selecting(false);
                return GameMessageDisposition::KeepMessage;
            }

            // Pass through other messages
            _ => {
                return GameMessageDisposition::KeepMessage;
            }
        };

        // Dispatch translated messages into the message stream.
        // C++ SelectionXlat keeps raw mouse position/left-button messages and only consumes
        // specific meta/selection flow messages.
        let keep_raw_mouse_message = matches!(
            msg.get_type(),
            GameMessageType::RawMousePosition(_)
                | GameMessageType::RawMouseLeftButtonDown(..)
                | GameMessageType::RawMouseLeftButtonUp(..)
        );
        let should_keep_message = keep_raw_mouse_message
            || (is_mouse_click_message && new_messages.is_empty() && !ui.is_quit_menu_visible());

        for new_msg in new_messages {
            ui.emit(GameMessage::new(new_msg));
        }

        if should_keep_message {
            return GameMessageDisposition::KeepMessage;
        }

        // Raw input messages are destroyed after processing
        GameMessageDisposition::DestroyMessage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::with_receiving_ui;
    use std::sync::{Mutex, MutexGuard, OnceLock};

    #[test]
    fn receiving_clients_observe_their_own_groups_after_move_and_drop() {
        crate::test_support::ensure_ambient_host();
        let mut first = crate::core::game_client::GameClient::new().unwrap();
        let mut second = crate::core::game_client::GameClient::new().unwrap();
        let mut first_selection = SelectionTranslator::new();
        let mut second_selection = SelectionTranslator::new();
        first_selection.current_selection.insert(7);
        second_selection.current_selection.insert(7);
        with_receiving_ui(|ui| {
            first_selection.handle_create_control_group(2, ui);
            second_selection.handle_create_control_group(5, ui);
        });
        first.message_stream_mut().attach_translator(
            std::sync::Arc::new(std::sync::RwLock::new(first_selection)), 50,
        );
        second.message_stream_mut().attach_translator(
            std::sync::Arc::new(std::sync::RwLock::new(second_selection)), 50,
        );
        let first = Box::new(first);
        assert_eq!(first.message_stream().control_group_for_object(7), Some(Some(2)));
        assert_eq!(second.message_stream().control_group_for_object(7), Some(Some(5)));
        drop(second);
        assert_eq!(first.message_stream().control_group_for_object(7), Some(Some(2)));
    }

    #[test]
    fn receiving_click_uses_own_viewport_and_drawables() {
        use game_engine::common::message_stream::{TranslatorPickCamera, TranslatorPickObjectFact, TranslatorPickObjectView};
        use crate::core::game_client::GameClient;
        use crate::drawable::{BasicDrawable, Drawable, DrawableId};
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let camera = TranslatorPickCamera {
            view_matrix: glam::Mat4::IDENTITY.to_cols_array(),
            projection_matrix: glam::Mat4::IDENTITY.to_cols_array(),
            camera_position: [0.0, 0.0, -2.0],
            viewport_origin: [100, 40],
            viewport_size: [400, 200],
        };
        let fact = TranslatorPickObjectFact {
            object_id: 7, position: [0.0, 0.0, 0.0], locally_controlled: true,
            selectable: true, force_attackable: false, mine: false, shrubbery: false,
            destroyed: false, effectively_dead: false, unselectable: false, masked: false,
            hidden_for_local_player: false, structure: false, garrisonable: false,
            crate_object: false, always_selectable: false, infantry: true, vehicle: false, aircraft: false,
            template_name: "SelectionTest".to_owned(), contained: false, off_map: false, car_bomb: false,
        };
        let mut owner_client = GameClient::new().unwrap();
        let mut peer_client = GameClient::new().unwrap();
        for (client, hidden) in [(&mut owner_client, false), (&mut peer_client, true)] {
            let mut draw = BasicDrawable::new(DrawableId::INVALID);
            draw.set_object_id(Some(7));
            draw.set_drawable_hidden(hidden);
            client.register_drawable_with_template(Box::new(draw), Some("SelectionTest".into())).unwrap();
        }
        let owner = TranslatorPickObjectView {
            local_player_index: 1, objects: vec![fact],
            native_drawables: owner_client.borrow_native_drawable_owner().translator_pick_drawables(),
            camera: Some(camera),
        };
        let peer = TranslatorPickObjectView {
            native_drawables: peer_client.borrow_native_drawable_owner().translator_pick_drawables(), ..owner.clone()
        };
        let mut owner_state = crate::core::subsystems::InGameUISubsystem::default();
        let mut peer_state = crate::core::subsystems::InGameUISubsystem::default();
        let mut owner_emitted = Vec::new();
        let mut peer_emitted = Vec::new();
        let click = GameMessage::new(GameMessageType::MouseLeftClick(IRegion2D { x: 300, y: 140, width: 0, height: 0 }, 0));
        let mut owner_ui = crate::message_stream::ReceivingUi::new_with_owner(&mut owner_state, None, Some(&owner), 0, 0).with_emitter(&mut owner_emitted);
        let mut peer_ui = crate::message_stream::ReceivingUi::new_with_owner(&mut peer_state, None, Some(&peer), 0, 0).with_emitter(&mut peer_emitted);
        let mut owner_translator = SelectionTranslator::new();
        let mut peer_translator = SelectionTranslator::new();
        owner_translator.translate_with_window_query(&click, &mut |_, _, _| false, &mut owner_ui);
        peer_translator.translate_with_window_query(&click, &mut |_, _, _| false, &mut peer_ui);
        assert!(owner_emitted.iter().any(|message| matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![7])));
        assert!(peer_emitted.is_empty());
        struct Viewport;
        impl crate::gui::callbacks::control_bar_callbacks::ControlBarViewport for Viewport {
            fn display_size(&self) -> (u32, u32) { (800, 600) }
            fn set_height_px(&mut self, _: i32) {}
        }
        fn interact(view: &TranslatorPickObjectView, drag: bool) -> Vec<GameMessage> {
            use crate::gui::window_manager::{ControlBarInputContext, WindowManagerOwner, dispatch_translated_window_input_for_owner};
            use crate::message_stream::window_xlat::WindowTranslator;
            use crate::message_stream::translators::CommandTranslator;
            use game_engine::common::message_stream::TranslatorClientObservation;
            let owner = WindowManagerOwner::new();
            owner.with_manager(|manager| {
                manager.test_create_window(None, 10, 10, 30, 30).unwrap();
            });
            let mut bar = crate::gui::control_bar::ControlBar::new();
            let mut viewport = Viewport;
            let mut state = crate::core::subsystems::InGameUISubsystem::default();
            state.set_input_enabled(true);
            let mut window = WindowTranslator::new();
            let mut selection = SelectionTranslator::new();
            let mut command = CommandTranslator::new();
            let mut emitted = Vec::new();
            let mut dispatch = |request, messages: &mut Vec<GameMessage>, ui: &mut dyn std::any::Any| {
                let mut context = ControlBarInputContext {
                    control_bar_observation: None, diplomacy_world: None, menu_audio: None,
                    input_provenance: crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                    menus: None, ime: None, in_game_movies: None, script_display: None, window_videos: None,
                    upgrade_tooltip: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone,
                    replay_menu: None, replay_version: None, observer_roster: None, camera_options: None,
                    control_bar: &mut bar, viewport: &mut viewport, replay: false, game_ending: false,
                    tooltips_disabled: false, cursor_mouse: None, emitted_messages: Some(messages),
                    campaign_manager: None, window_manager_owner: Some(&owner), client_frame: None,
                    logic_frame: None, ui: Some(ui.downcast_mut().unwrap()), menu_world: None,
                    menu_host: None, main_menu: None,
                };
                dispatch_translated_window_input_for_owner(&owner, request, &mut context)
            };
            // These translator inputs are logical coordinates; this test does not
            // exercise winit's physical-coordinate normalization.
            let events = if drag {
                vec![
                    GameMessageType::RawMousePosition(ICoord2D::new(280, 120)),
                    GameMessageType::RawMouseLeftButtonDown(ICoord2D::new(280, 120), 0, 1),
                    GameMessageType::RawMousePosition(ICoord2D::new(320, 160)),
                    GameMessageType::RawMouseLeftButtonUp(ICoord2D::new(320, 160), 0, 2),
                ]
            } else {
                vec![GameMessageType::MouseLeftClick(IRegion2D { x: 300, y: 140, width: 0, height: 0 }, 0)]
            };
            for event in events {
                let message = GameMessage::new(event);
                let observation = TranslatorClientObservation::default();
                let disposition = window.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
                if disposition == GameMessageDisposition::KeepMessage {
                    selection.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
                    command.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
                }
            }
            emitted
        }
        for drag in [false, true] {
            let selected = |messages: &[GameMessage]| messages.iter().any(|message|
                matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![7]));
            assert!(selected(&interact(&owner, drag)));
            assert!(!selected(&interact(&peer, drag)));
            let absent = TranslatorPickObjectView { native_drawables: Vec::new(), ..owner.clone() };
            assert!(!selected(&interact(&absent, drag)));
            let mut contained = owner.clone();
            contained.objects[0].selectable = false;
            assert!(!selected(&interact(&contained, drag)));
            let mut shrouded = owner.clone();
            shrouded.objects[0].hidden_for_local_player = true;
            assert!(!selected(&interact(&shrouded, drag)));
        }
        let mut draw = BasicDrawable::new(DrawableId::INVALID);
        draw.set_object_id(Some(3));
        owner_client.register_drawable_with_template(Box::new(draw), Some("SelectionTest".into())).unwrap();
        let mut ordered = owner.clone();
        ordered.objects.push(TranslatorPickObjectFact { object_id: 3, position: [0.08, 0.0, 0.0], ..ordered.objects[0].clone() });
        ordered.native_drawables = owner_client.borrow_native_drawable_owner().translator_pick_drawables();
        assert!(interact(&ordered, true).iter().any(|message|
            matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![3, 7])));
    }

    /// Drive selection translation with a receiving UI. The GameMessageTranslator
    /// no-context entry point intentionally keeps messages (must use with_context).
    fn translate_for_test(
        translator: &mut SelectionTranslator,
        msg: &GameMessage,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> GameMessageDisposition {
        translator.translate_with_window_query(msg, &mut |_x, _y, _ui| false, ui)
    }

    fn test_state_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn selectable_unit_drawable(id: ObjectID, position: Coord3D) -> SelectableDrawable {
        SelectableDrawable {
            id,
            object_id: id,
            position,
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        }
    }

    /// Build the exact receiving-world ownership C++ has before SelectionXlat
    /// runs: PlayerList owns local player 0, and every squad member resolves
    /// through the same world's object registry (`Player.cpp:3629-3648`,
    /// `Squad.cpp:83-102`). Directly seeding `translator.control_groups` is a
    /// stale harness shortcut because production squad recall reads the player.
    fn with_exact_control_group_world<R>(
        object_ids: &[ObjectID],
        f: impl FnOnce(&mut crate::message_stream::ReceivingUi<'_>) -> R,
    ) -> R {
        let world = gamelogic::system::engine_stores::new_world_services();
        gamelogic::system::engine_stores::with_world_services(&world, || {
            let player = gamelogic::player::Player::new_for_world(0, &world);
            world.players().write().unwrap().add_player(std::sync::Arc::new(
                std::sync::RwLock::new(player),
            ));
            for &id in object_ids {
                let mut object = gamelogic::object::Object::new_test(id, 100.0);
                object.set_selectable(true);
                gamelogic::object::registry::OBJECT_REGISTRY.register_object(
                    id,
                    &std::sync::Arc::new(std::sync::RwLock::new(object)),
                );
            }
            let mut state = crate::core::subsystems::InGameUISubsystem::default();
            state.bind_logic_world(&world);
            let mut ui = crate::message_stream::ReceivingUi::new(&mut state, 0, 0);
            f(&mut ui)
        })
    }

    fn seed_exact_control_group(
        ui: &crate::message_stream::ReceivingUi<'_>,
        group: u8,
        object_ids: &[ObjectID],
    ) {
        SelectionTranslator::exact_selection_port(ui)
            .expect("exact control-group fixture must bind a logic world")
            .create_player_hotkey_squad(ui.local_player_id(), group as i32, object_ids)
            .expect("exact control-group fixture must have local player 0");
    }

    fn register_selectable_units(translator: &mut SelectionTranslator, object_ids: &[ObjectID]) {
        for &id in object_ids {
            translator.register_drawable(selectable_unit_drawable(id, Coord3D::default()));
        }
    }

    #[test]
    fn test_can_select_drawable() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let drawable = SelectableDrawable {
            id: 1,
            object_id: 100,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        };

        // Can select normally
        assert!(with_receiving_ui(|ui| drawable.can_select(false, &mut |_, _, _| false, ui)));
        assert!(with_receiving_ui(|ui| drawable.can_select(true, &mut |_, _, _| false, ui)));

        // Can't select dead units
        let mut dead = drawable.clone();
        dead.is_dead = true;
        assert!(!with_receiving_ui(|ui| dead.can_select(false, &mut |_, _, _| false, ui)));

        // Can't drag-select structures
        let mut structure = drawable.clone();
        structure.is_structure = true;
        assert!(with_receiving_ui(|ui| structure.can_select(false, &mut |_, _, _| false, ui))); // Can click-select
        assert!(!with_receiving_ui(|ui| structure.can_select(true, &mut |_, _, _| false, ui))); // Can't drag-select

        // Can't select hidden units
        let mut hidden = drawable.clone();
        hidden.is_hidden = true;
        assert!(!with_receiving_ui(|ui| hidden.can_select(false, &mut |_, _, _| false, ui)));

        // C++ SelectionXlat.cpp:181-189 — point click may select enemy/civilian/allied.
        let mut enemy = drawable.clone();
        enemy.is_local_controlled = false;
        assert!(with_receiving_ui(|ui| enemy.can_select(false, &mut |_, _, _| false, ui)));
        assert!(!with_receiving_ui(|ui| enemy.can_select(true, &mut |_, _, _| false, ui)));
        }

    #[test]
    fn opaque_window_chain_blocks_selection_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let opaque = Rc::new(RefCell::new(GameWindow::new()));
        opaque
            .borrow_mut()
            .set_status_exact(WindowStatus::ENABLED | WindowStatus::ACTIVE);

        assert!(selection_window_chain_blocks_world_input(Some(opaque)));
        }

    #[test]
    fn see_thru_window_chain_allows_selection_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let see_thru = Rc::new(RefCell::new(GameWindow::new()));
        see_thru.borrow_mut().set_status_exact(
            WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
        );

        assert!(!selection_window_chain_blocks_world_input(Some(see_thru)));
        }

    #[test]
    fn see_thru_child_with_opaque_parent_blocks_selection_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let parent = Rc::new(RefCell::new(GameWindow::new()));
        parent
            .borrow_mut()
            .set_status_exact(WindowStatus::ENABLED | WindowStatus::ACTIVE);
        let child = Rc::new(RefCell::new(GameWindow::new()));
        child.borrow_mut().set_status_exact(
            WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
        );
        child.borrow_mut().set_parent(Some(&parent));

        assert!(selection_window_chain_blocks_world_input(Some(child)));
        }

    #[test]
    fn test_context_short_circuit_prefers_command_over_enemy_selection() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            let mut translator = SelectionTranslator::new();

            translator.register_drawable(SelectableDrawable {
                id: 1,
                object_id: 101,
                position: Coord3D::default(),
                is_structure: false,
                is_garrisonable_building: false,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: true,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            });
            translator.register_drawable(SelectableDrawable {
                id: 2,
                object_id: 202,
                position: Coord3D::default(),
                is_structure: false,
                is_garrisonable_building: false,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: false,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            });
            translator.current_selection.insert(101);

            let clicked = translator
                .drawable_registry
                .get(&2)
                .cloned()
                .expect("test drawable must exist");

            assert!(
                translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
                "point clicks on non-local targets should stay in the command pipeline"
            );
            });
    }

    #[test]
    fn test_context_short_circuit_respects_prefer_selection_and_empty_selection() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            let mut translator = SelectionTranslator::new();

            let clicked = SelectableDrawable {
                id: 1,
                object_id: 303,
                position: Coord3D::default(),
                is_structure: false,
                is_garrisonable_building: false,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: true,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            };
            translator.register_drawable(clicked.clone());

            assert!(
                !translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
                "empty selection should never short-circuit"
            );

            translator.current_selection.insert(303);
            ui.set_prefer_selection_mode(true);
            assert!(
                !translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
                "prefer-selection mode should keep the click in selection flow"
            );
            ui.set_prefer_selection_mode(false);
            });
    }

    #[test]
    fn test_context_short_circuit_allows_point_click_on_already_selected_local_unit() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            let mut translator = SelectionTranslator::new();

            let clicked = SelectableDrawable {
                id: 1,
                object_id: 404,
                position: Coord3D::default(),
                is_structure: false,
                is_garrisonable_building: false,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: true,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            };
            translator.register_drawable(clicked.clone());
            translator.current_selection.insert(404);

            assert!(
                translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
                "C++ contextCommandForNewSelection still short-circuits when clicking an already selected local unit"
            );
            });
    }

    #[test]
    fn test_context_short_circuit_allows_garrisonable_drag_when_infantry_selected() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            let mut translator = SelectionTranslator::new();

            translator.register_drawable(SelectableDrawable {
                id: 10,
                object_id: 500,
                position: Coord3D::default(),
                is_structure: false,
                is_garrisonable_building: false,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: true,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            });
            let clicked = SelectableDrawable {
                id: 11,
                object_id: 501,
                position: Coord3D::default(),
                is_structure: true,
                is_garrisonable_building: true,
                is_crate: false,
                is_selectable: true,
                is_dead: false,
                is_hidden: false,
                is_local_controlled: false,
                kind_of_flags: KINDOF_SELECTABLE | KINDOF_STRUCTURE,
                status_bits: 0,
                template_name: String::new(),
                is_contained: false,
                is_off_map: false,
                is_car_bomb: false,
            };
            translator.register_drawable(clicked.clone());
            translator.current_selection.insert(500);

            assert!(
                translator.should_short_circuit_selection_for_context_command(&clicked, false, ui),
                "infantry selecting a garrisonable building should short-circuit even for non-point selection"
            );
            });
    }

    #[test]
    fn test_selection_translator_creation() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let translator = SelectionTranslator::new();
        assert!(!translator.left_mouse_button_is_down);
        assert!(!translator.drag_selecting);
        assert_eq!(translator.current_selection.len(), 0);
        }

    #[test]
    fn test_drag_selection_start() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        // Simulate mouse down
        let down_pos = ICoord2D { x: 100, y: 100 };
        translator.handle_left_button_down(down_pos);

        assert!(translator.left_mouse_button_is_down);
        assert!(!translator.drag_selecting); // Not dragging yet

        // Move mouse beyond drag tolerance
        let drag_pos = ICoord2D { x: 120, y: 120 };
        with_receiving_ui(|ui| translator.handle_mouse_position(drag_pos, ui));

        assert!(translator.drag_selecting); // Now dragging
        }

    #[test]
    fn test_raw_left_button_up_forwards_click_when_not_dragging() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        let messages =
            with_receiving_ui(|ui| translator.handle_left_button_up(ICoord2D { x: 12, y: 34 }, KeyModifiers::empty(), ui));

        assert_eq!(messages.len(), 1);
        match &messages[0] {
            GameMessageType::MouseLeftClick(region, modifiers) => {
                assert_eq!(region.x, 12);
                assert_eq!(region.y, 34);
                assert_eq!(region.width, 0);
                assert_eq!(region.height, 0);
                assert_eq!(*modifiers, 0);
            }
            other => panic!("expected MouseLeftClick, got {other:?}"),
        }
        }

    #[test]
    fn test_raw_left_button_up_honors_one_click_deselect_prevention_in_alternate_mouse_mode() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            game_engine::common::ini::ini_game_data::init_global_data();
            let previous_alt_mouse = game_engine::common::ini::ini_game_data::get_global_data()
                .map(|data| data.read().use_alternate_mouse)
                .unwrap_or(false);
            if let Some(data) = game_engine::common::ini::ini_game_data::get_global_data() {
                data.write().use_alternate_mouse = true;
            }

            ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(true);
            let mut translator = SelectionTranslator::new();
            translator.current_selection.insert(777);

            let messages = translator.handle_left_button_up(
                ICoord2D { x: 16, y: 24 },
                KeyModifiers::empty(),
                ui,
            );

            assert!(messages.is_empty());
            assert_eq!(translator.current_selection.len(), 1);
            assert!(
                !ui.get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
                )
            );

            if let Some(data) = game_engine::common::ini::ini_game_data::get_global_data() {
                data.write().use_alternate_mouse = previous_alt_mouse;
            }
            ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
                false,
            );
            });
    }

    #[test]
    fn test_double_click_selection_keeps_message_during_force_attack() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();
            let mut translator = SelectionTranslator::new();
            translator.current_selection.insert(44);
            ui.set_force_attack_mode(true);

            let disposition = translate_for_test(
                &mut translator,
                &GameMessage::new(GameMessageType::MouseLeftDoubleClick(
                    IRegion2D {
                        x: 20,
                        y: 30,
                        width: 0,
                        height: 0,
                    },
                    0,
                )),
                ui,
            );

            assert_eq!(disposition, GameMessageDisposition::KeepMessage);
            assert!(translator.current_selection.contains(&44));
            ui.set_force_attack_mode(false);
            });
    }

    #[test]
    fn test_control_group_management() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let object_ids = [100, 101, 102];
        let mut translator = SelectionTranslator::new();
        register_selectable_units(&mut translator, &object_ids);
        for id in object_ids {
            translator.current_selection.insert(id);
        }

        with_exact_control_group_world(&object_ids, |ui| {
            translator.handle_create_control_group(1, ui);
            assert_eq!(translator.control_groups[1].len(), 3);

            translator.deselect_all();
            assert_eq!(translator.current_selection.len(), 0);

            translator.handle_select_control_group(1, ui);
            assert_eq!(translator.current_selection.len(), 3);
            assert_eq!(translator.last_group_sel_group, 1);
        });
    }

    #[test]
    fn create_control_group_evicts_ids_from_other_squads() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(1);
        translator.current_selection.insert(2);
        with_receiving_ui(|ui| translator.handle_create_control_group(0, ui));
        translator.current_selection.clear();
        translator.current_selection.insert(2);
        translator.current_selection.insert(3);
        with_receiving_ui(|ui| translator.handle_create_control_group(1, ui));
        assert_eq!(translator.control_groups[0], vec![1]);
        let mut group1 = translator.control_groups[1].clone();
        group1.sort_unstable();
        assert_eq!(group1, vec![2, 3]);
        }

    #[test]
    fn test_add_control_group_double_tap_does_not_append_again() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let object_ids = [10, 11, 99];
        let group_ids = [10, 11];
        let mut translator = SelectionTranslator::new();
        register_selectable_units(&mut translator, &group_ids);
        translator.current_selection.insert(99);

        with_exact_control_group_world(&object_ids, |ui| {
            seed_exact_control_group(ui, 1, &group_ids);
            ui.set_max_select_count(-1);

            let first = translator.handle_add_control_group(1, ui);
            assert_eq!(translator.current_selection.len(), 3);
            assert_eq!(
                first,
                vec![
                    GameMessageType::CreateSelectedGroup(false, vec![10, 11]),
                    GameMessageType::AddTeamSlot(1)
                ]
            );

            let second = translator.handle_add_control_group(1, ui);
            assert!(second.is_empty());
            assert_eq!(translator.current_selection.len(), 3);
        });
    }

    #[test]
    fn selection_limit_disabled_allows_more_than_forty_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let group_ids: Vec<_> = (1..=45).collect();
        let mut translator = SelectionTranslator::new();
        register_selectable_units(&mut translator, &group_ids);

        with_exact_control_group_world(&group_ids, |ui| {
            seed_exact_control_group(ui, 1, &group_ids);
            ui.set_max_select_count(0);
            let messages = translator.handle_select_control_group(1, ui);

            assert_eq!(translator.current_selection.len(), 45);
            assert!(!translator.displayed_max_warning);
            assert!(messages.iter().any(|message| matches!(
                message,
                GameMessageType::CreateSelectedGroup(true, ids) if ids.len() == 45
            )));
        });
    }

    #[test]
    fn selection_limit_positive_caps_control_group_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let group_ids: Vec<_> = (1..=45).collect();
        let mut translator = SelectionTranslator::new();
        register_selectable_units(&mut translator, &group_ids);

        with_exact_control_group_world(&group_ids, |ui| {
            seed_exact_control_group(ui, 1, &group_ids);
            ui.set_max_select_count(40);
            let messages = translator.handle_select_control_group(1, ui);

            assert_eq!(translator.current_selection.len(), 40);
            assert!(translator.displayed_max_warning);
            assert!(messages.iter().any(|message| matches!(
                message,
                GameMessageType::CreateSelectedGroup(true, ids) if ids.len() == 40
            )));
        });
    }

    #[test]
    fn test_view_control_group_centers_on_last_group_object_without_selecting() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let object_ids = [10, 11, 99];
        let group_ids = [10, 11];
        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(99);
        translator.register_drawable(selectable_unit_drawable(
            10,
            Coord3D::new(100.0, 200.0, 0.0),
        ));
        translator.register_drawable(selectable_unit_drawable(
            11,
            Coord3D::new(300.0, 420.0, 0.0),
        ));

        with_tactical_view(|view| {
            view.set_width(100);
            view.set_height(80);
            view.set_position(&Point3::new(0.0, 0.0, 0.0));
        });

        let disposition = with_exact_control_group_world(&object_ids, |ui| {
            seed_exact_control_group(ui, 2, &group_ids);
            translate_for_test(
                &mut translator,
                &GameMessage::new(GameMessageType::MetaViewTeam(2)),
                ui,
            )
        });

        assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
        assert_eq!(translator.current_selection, HashSet::from([99]));
        // C++ SelectionXlat.cpp:1233-1241 looks at the last live squad
        // member's drawable position (300,420), not the centroid of the group.
        with_tactical_view_ref(|view| {
            assert_eq!(view.position().x, 300.0);
            assert_eq!(view.position().y, 420.0);
        });
    }

    #[test]
    fn view_team0_is_silent_noop_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();
        translator.control_groups[0] = vec![10];
        translator.register_drawable(SelectableDrawable {
            id: 10,
            object_id: 10,
            position: Coord3D::new(100.0, 200.0, 0.0),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        });
        with_tactical_view(|view| {
            view.set_position(&Point3::new(0.0, 0.0, 0.0));
        });
        let disposition = with_receiving_ui(|ui| {
            translate_for_test(
                &mut translator,
                &GameMessage::new(GameMessageType::MetaViewTeam(0)),
                ui,
            )
        });
        assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
        with_tactical_view_ref(|view| {
            assert_eq!(view.position().x, 0.0);
            assert_eq!(view.position().y, 0.0);
        });
        }

    #[test]
    fn test_is_click_tolerance() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let translator = SelectionTranslator::new();

        let anchor = ICoord2D { x: 100, y: 100 };
        let start_time = Instant::now();

        // Within tolerance
        let near = ICoord2D { x: 102, y: 102 };
        assert!(translator.is_click(&anchor, &near, start_time, start_time));

        // Outside distance tolerance
        let far = ICoord2D { x: 120, y: 120 };
        assert!(!translator.is_click(&anchor, &far, start_time, start_time));

        // Would test time tolerance but can't easily mock time in test
        }

    #[test]
    fn test_build_region() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        let translator = SelectionTranslator::new();

        let p1 = ICoord2D { x: 100, y: 100 };
        let p2 = ICoord2D { x: 200, y: 150 };

        let region = translator.build_region(&p1, &p2);

        assert_eq!(region.x, 100);
        assert_eq!(region.y, 100);
        assert_eq!(region.width, 100);
        assert_eq!(region.height, 50);

        // Test reverse order
        let region2 = translator.build_region(&p2, &p1);
        assert_eq!(region, region2);
        }

    #[test]
    fn test_right_click_cancels_pending_command_without_clearing_selection() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();

            use game_engine::common::message_stream::CommandType;

            let mut translator = SelectionTranslator::new();
            translator.current_selection.insert(7);
            ui.set_pending_command(CommandType::PlaceBeacon, 0x20, 99);
            ui.set_scrolling(true);

            translator.handle_right_button_down(ICoord2D { x: 50, y: 60 }, 0, Coord3D::default());
            let messages = translator.handle_right_button_up(
                ICoord2D { x: 50, y: 60 },
                0,
                Coord3D::default(),
                ui,
            );

            assert!(messages.is_empty());
            assert_eq!(translator.current_selection.len(), 1);
            assert!(ui.get_pending_command().is_none());
            assert!(!ui.is_scrolling());
            });
    }

    #[test]
    fn test_right_click_slow_release_does_not_cancel_pending_command() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();

            use game_engine::common::message_stream::CommandType;

            let mut translator = SelectionTranslator::new();
            translator.current_selection.insert(7);
            ui.set_pending_command(CommandType::PlaceBeacon, 0x20, 99);

            translator.handle_right_button_down(ICoord2D { x: 50, y: 60 }, 10, Coord3D::default());
            let messages = translator.handle_right_button_up(
                ICoord2D { x: 50, y: 60 },
                10 + DRAG_TOLERANCE_MS as u32 + 1,
                Coord3D::default(),
                ui,
            );

            assert!(messages.is_empty());
            assert_eq!(translator.current_selection.len(), 1);
            assert!(ui.get_pending_command().is_some());
            ui.clear_pending_command();
            });
    }

    #[test]
    fn test_mouse_left_click_quit_menu_guard() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();

            let mut translator = SelectionTranslator::new();
            ui.set_quit_menu_visible(true);

            let disposition =
                translate_for_test(&mut translator, &GameMessage::new(GameMessageType::MouseLeftClick(
                    IRegion2D {
                        x: 20,
                        y: 30,
                        width: 0,
                        height: 0,
                    },
                    0,
                )), ui);

            assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
            ui.set_quit_menu_visible(false);
            });
    }

    #[test]
    fn test_meta_options_clears_left_selection_feedback_state() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {

            let _guard = test_state_lock();

            let mut translator = SelectionTranslator::new();
            translator.set_left_mouse_button(true);
            translator.set_drag_selecting(true);
            ui.set_selecting(true);

            let disposition =
                translate_for_test(&mut translator, &GameMessage::new(GameMessageType::MetaOptions), ui);

            assert_eq!(disposition, GameMessageDisposition::KeepMessage);
            assert!(!translator.left_mouse_button_is_down);
            assert!(!translator.drag_selecting);
            assert!(!ui.is_selecting());
            });
    }

    /// Writer (`catalog_kind_of_flags`) and reader (`has_kindof` / `can_select`)
    /// share UI-local constants — not C++ KindOf.h enumerator values
    /// (`KINDOF_SELECTABLE` is 1, not `1 << 1`).
    /// C++: `CanSelectDrawable` in SelectionXlat.cpp:104.
    #[test]
    fn catalog_kind_of_flags_uses_ui_local_constants() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock();
        // Live KindOf.h: KINDOF_OBSTACLE=0, KINDOF_SELECTABLE=1, …
        // A live-mask mixup would pack Selectable as bit 1 (0x2), not 0x1.
        assert_eq!(KINDOF_SELECTABLE, 0x1);
        assert_ne!(KINDOF_SELECTABLE, 1 << 1);

        let names = [
            "Selectable".to_string(),
            "ForceAttackable".to_string(),
            "AlwaysSelectable".to_string(),
            "Structure".to_string(),
            "Infantry".to_string(),
            "Vehicle".to_string(),
            "Aircraft".to_string(),
        ];
        let packed = catalog_kind_of_flags(&names);
        assert_eq!(
            packed,
            KINDOF_SELECTABLE
                | KINDOF_FORCEATTACKABLE
                | KINDOF_ALWAYS_SELECTABLE
                | KINDOF_STRUCTURE
                | KINDOF_INFANTRY
                | KINDOF_VEHICLE
                | KINDOF_AIRCRAFT
        );

        let drawable = SelectableDrawable {
            id: 1,
            object_id: 100,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: true,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: catalog_kind_of_flags(&["AlwaysSelectable".into()]),
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        };
        assert!(
            drawable.has_kindof(KINDOF_ALWAYS_SELECTABLE),
            "catalog writer and has_kindof reader must share KINDOF_ALWAYS_SELECTABLE"
        );
        assert!(
            with_receiving_ui(|ui| drawable.can_select(false, &mut |_, _, _| false, ui)),
            "dead + AlwaysSelectable must pass can_select (SelectionXlat.cpp:113-117)"
        );

        let force_only = SelectableDrawable {
            kind_of_flags: catalog_kind_of_flags(&["ForceAttackable".into()]),
            is_dead: false,
            ..drawable
        };
        assert!(
            !with_receiving_ui(|ui| force_only.can_select(false, &mut |_, _, _| false, ui)),
            "ForceAttackable without Selectable is not selectable (SelectionXlat.cpp:119-127)"
        );
        }
}

impl GameMessageTranslator for SelectionTranslator {
    fn control_group_for_object(&self, object_id: u32) -> Option<Option<u8>> {
        Some(self.control_groups.iter().position(|members| members.contains(&object_id)).map(|index| index as u8))
    }

    fn requires_receiving_window_context(&self) -> bool {
        true
    }
    fn translate_game_message(&mut self, msg: &GameMessage) -> GameMessageDisposition {
        log::error!(
            "GUI translator requires translate_game_message_with_context; message left untranslated"
        );
        GameMessageDisposition::KeepMessage
    }
    fn translate_game_message_with_context(
        &mut self,
        msg: &GameMessage,
        client: game_engine::common::message_stream::TranslatorClientObservation,
        dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        emitted: &mut Vec<GameMessage>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
    ) -> GameMessageDisposition {
        let ui = &mut crate::message_stream::ReceivingUi::new_with_owner(
            client_ui,
            drawable_owner,
            pick_view,
            client.logic_frame,
            client.frame,
        )
        .with_emitter(emitted);

        self.translate_with_window_query(
            msg,
            &mut |x, y, ui| match ui.dispatch(
                dispatch,
                game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen {
                    x,
                    y,
                },
            ) {
                Some(
                    game_engine::common::message_stream::WindowInputDispatchResult::OpaqueWindow(
                        blocked,
                    ),
                ) => blocked,
                _ => panic!("receiving input driver did not supply its opaque-window query"),
            },
            ui,
        )
    }
}
