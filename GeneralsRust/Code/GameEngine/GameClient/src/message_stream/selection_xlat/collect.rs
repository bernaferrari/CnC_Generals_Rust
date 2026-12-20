//! Drawable collection, coordinate projection, picking, and similar-unit matching.

use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::player::player_list;
use generals_game_domain::primitives::PLAYER_INDEX_INVALID;
use generals_sim::kind_of::classic::KindOf;
use generals_sim::object::{ObjectShroudStatus, ObjectStatusMaskType};

use crate::display::view::{IPoint2, Point3, with_tactical_view_ref};
use crate::message_stream::game_message::{Coord3D, ICoord2D, IRegion2D, ObjectID};
use crate::presentation_translator_residual::{
    translator_entry_has_kind, translator_entry_is_local, with_translator_catalog,
};

use super::selectable::{
    KINDOF_AIRCRAFT, KINDOF_ALWAYS_SELECTABLE, KINDOF_FORCEATTACKABLE, KINDOF_INFANTRY,
    KINDOF_SELECTABLE, KINDOF_STRUCTURE, KINDOF_VEHICLE, OBJECT_STATUS_MASKED,
    OBJECT_STATUS_UNSELECTABLE, SelectableDrawable, catalog_kind_of_flags,
};
use super::{PICK_RADIUS_WORLD, SelectionTranslator};

impl SelectionTranslator {
    /// Collect selection facts in the receiving drawable owner's order.
    pub(super) fn collect_drawables(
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

    pub(super) fn current_camera_position(&self) -> Coord3D {
        with_tactical_view_ref(|view| {
            let pos = view.position();
            Coord3D::new(pos.x, pos.y, pos.z)
        })
    }

    /// Find drawable at screen position.
    pub(super) fn find_drawable_at_position(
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

    pub(super) fn collect_matching_across_map(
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

    pub(super) fn collect_matching_across_screen(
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
}
