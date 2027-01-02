use super::*;
use glam::{Mat4, Vec2, Vec3};
use generals_sim::object::ai::AIState;

/// Friendly statistics from one frozen roster. The local build position uses
/// controller ownership, which can differ from faction in a mirror match.
#[derive(Debug, Default)]
pub(crate) struct FriendlyRoster {
    pub mobile: u32,
    pub selected: u32,
    pub under_construction: u32,
    pub sample: Option<String>,
    pub construction_sample: Option<String>,
    pub build_position: Option<String>,
}

/// StealthUpdate retains allied visual treatment after a player dies.
/// Selection and targeting only recognize active alliances and opponents.
enum ViewerRelation {
    Allied,
    InactiveAlly,
    Enemy,
    Unknown,
}

impl PresentationFrame {

    pub(crate) fn friendly_roster(&self, team: Team) -> FriendlyRoster {

        let mut roster = FriendlyRoster::default();
        for object in &self.objects {
            let friendly = object.team == team;
            if friendly
                && (object.is_mobile || object.selected)
                && object.is_selectable()
            {
                roster.mobile += u32::from(object.is_mobile);
                roster.selected += u32::from(object.selected);
            }
            if object.destroyed || object.construction.sold {
                continue;
            }
            let pos = object.position;
            if friendly && roster.sample.is_none() {
                roster.sample = Some(format!(
                    "{:.1},{:.1},{:.1}:{}",
                    pos.x, pos.y, pos.z, object.template_name
                ));
            }
            if !object.construction.under_construction {
                continue;
            }
            if friendly {
                roster.under_construction += 1;
                roster.construction_sample.get_or_insert_with(|| {
                    format!("{}:{:.6}", object.template_name, object.construction.construction_percent)
                });
            }
            if roster.build_position.is_none() && self.is_owned_by_local(object) {
                roster.build_position = Some(format!("{:.2},{:.2}", pos.x, pos.z));
            }
        }
        roster
    }

    /// C++ `Object::isSelectable` (`Object.cpp:3001-3020`) used by
    /// `Squad::getLiveObjects`. Control-group recall calls `selectDrawable`
    /// on these members — it does **not** use `CanSelectDrawable`, so contained
    /// (garrison/transport/FireBase) and MASKED members stay live.
    pub fn presentation_is_squad_live(o: &RenderableObject) -> bool {
        if o.selection.always_selectable {
            return true;
        }
        !o.destroyed && !o.selection.unselectable && o.selection.selectable
    }

    /// C++ `Squad::getLiveObjects` then optional
    /// `obj->getControllingPlayer() == localPlayer` (SELECT_TEAM only).
    /// ADD_TEAM / double-tap `lookAt` pass `require_local_owner = false`.
    pub fn filter_live_squad_ids(
        &self,
        ids: &[ObjectId],
        require_local_owner: bool,
    ) -> Vec<ObjectId> {
        let mut out = Vec::new();
        for id in ids {
            if let Some(o) = self.objects.by_id(*id)
                && Self::presentation_is_squad_live(o)
                && (!require_local_owner || self.is_owned_by_local(o))
            {
                out.push(*id);
            }
        }
        out
    }

    /// Old snapshots did not include object owner provenance.  Preserve their
    /// faction-only selection behavior only when the whole frame is legacy;
    /// mixing a `None` owner into a live owner-aware frame must not let a
    /// same-faction opponent become selectable.
    #[inline]
    pub fn uses_legacy_team_ownership_fallback(&self) -> bool {
        self.objects.all_ownerless()
    }

    /// Whether this frozen object is controlled by the local player. Faction
    /// is an art/template property, not authority, once the frame has owner
    /// provenance.
    #[inline]
    pub fn is_owned_by_local(&self, object: &RenderableObject) -> bool {
        match object.owner_player_id {
            Some(owner_player_id) => owner_player_id == self.local.player_id,
            None => self.uses_legacy_team_ownership_fallback() && object.team == self.local.team,
        }
    }

    fn viewer_relation(&self, object: &RenderableObject) -> ViewerRelation {
        if self.is_owned_by_local(object) {
            return ViewerRelation::Allied;
        }
        let Some(id) = object.owner_player_id else {
            return if self.uses_legacy_team_ownership_fallback() {
                ViewerRelation::Enemy
            } else {
                ViewerRelation::Unknown
            };
        };
        let Some(local) = self.player_info(self.local.player_id) else {
            return ViewerRelation::Unknown;
        };
        let Some(owner) = self.player_info(id) else {
            return ViewerRelation::Unknown;
        };
        let allied = local.alliance_team >= 0 && local.alliance_team == owner.alliance_team;
        match (allied, local.is_alive && owner.is_alive) {
            (true, true) => ViewerRelation::Allied,
            (true, false) => ViewerRelation::InactiveAlly,
            (false, true) => ViewerRelation::Enemy,
            (false, false) => ViewerRelation::Unknown,
        }
    }

    pub fn is_allied_with_local(&self, object: &RenderableObject) -> bool {
        matches!(self.viewer_relation(object), ViewerRelation::Allied)
    }

    fn local_stealth_viewer_sees_as_allied(&self, object: &RenderableObject) -> bool {
        matches!(
            self.viewer_relation(object),
            ViewerRelation::Allied | ViewerRelation::InactiveAlly
        )
    }

    /// Frozen viewer-relation slice of C++
    /// `StealthUpdate::calcStealthedStatusForPlayer` for the direct scene and
    /// ordinary WGPU mesh gates.
    ///
    /// An inactive local player (including observer/dead state in the current
    /// host projection) sees the source relation as `ALLIES`; an effectively
    /// dead object likewise has `StealthLook::None`.  Keep this separate from
    /// generic ownership/alliance queries, whose input/selection meanings are
    /// intentionally different.
    #[inline]
    pub fn local_viewer_hides_stealthed(&self, object: &RenderableObject) -> bool {
        object.stealth.effectively_stealthed
            && !object.stealth.can_disguise_as_team
            && !object.vision.drawable_shroud.effectively_dead
            && self.local.is_alive
            && !self.local_stealth_viewer_sees_as_allied(object)
    }

    /// Whether C++ would select VISIBLE_FRIENDLY or
    /// VISIBLE_FRIENDLY_DETECTED for this frozen object.  Unlike the generic
    /// selection/alliance helper this intentionally does not require the
    /// owner player to be alive: StealthUpdate asks the viewer's relationship
    /// and treats an inactive viewer as ALLIES.
    #[inline]
    pub fn local_viewer_uses_friendly_stealth_look(&self, object: &RenderableObject) -> bool {
        object.stealth.stealthed
            && !object.stealth.can_disguise_as_team
            && !object.vision.drawable_shroud.effectively_dead
            && self.local_stealth_viewer_sees_as_allied(object)
    }

    /// C++ StealthUpdate::calcStealthedStatusForPlayer's DISGUISED_ENEMY branch.
    #[cfg(feature = "game_client")]
    pub(super) fn local_viewer_sees_enemy_disguise(&self, object: &RenderableObject) -> bool {
        object.stealth.stealthed
            && object.stealth.can_disguise_as_team
            && object.stealth.disguised
            && !object.vision.drawable_shroud.effectively_dead
            && self.local.is_alive
            && !self.local_stealth_viewer_sees_as_allied(object)
    }

    /// True only for a proven, active opposing player. This avoids inventing
    /// hostility for neutral props or ownerless compatibility records.
    pub fn is_enemy_of_local(&self, object: &RenderableObject) -> bool {
        object.team != Team::Neutral
            && matches!(self.viewer_relation(object), ViewerRelation::Enemy)
    }

    /// Local player team frozen on this frame (selection/hotkey consumers).
    #[inline]
    pub fn local_team(&self) -> Team {
        self.local.team
    }

    /// Presentation-owned template name (train/UI contains).
    #[inline]
    pub fn has_template_name(&self, name: &str) -> bool {
        // Binary search on sorted freeze; fail-closed on miss (no live dual-read).
        self.hud.known_template_names
            .binary_search_by(|n| n.as_str().cmp(name))
            .is_ok()
    }

    /// Look up frozen player roster entry by id.
    #[inline]
    pub fn player_info(&self, id: u32) -> Option<&PresentationPlayerInfo> {
        self.hud_read_model().player_info(id)
    }

    /// Frozen player display name (defeat/alliance UI residual).
    #[inline]
    pub fn player_name(&self, id: u32) -> Option<&str> {
        self.player_info(id).map(|p| p.name.as_str())
    }

    /// Frozen player team (radar/defeat residual).
    #[inline]
    pub fn player_team(&self, id: u32) -> Option<Team> {
        self.player_info(id).map(|p| p.team)
    }

    /// The own units that "select all" takes (C++ CommandXlat SELECT_ALL and SELECT_ALL_AIRCRAFT).
    pub fn select_all_ids(&self, aircraft_only: bool) -> Vec<ObjectId> {
        self.own_selectable_ids(|unit| {
            unit.is_mass_selectable()
                && !unit.ignores_select_all()
                && (!aircraft_only || unit.has_kind(KindOf::Aircraft))
        })
    }

    /// Project IDs into the current view (C++ `iterateDrawablesInRegion` screen pass).
    pub fn filter_ids_on_screen(
        &self,
        ids: &[ObjectId],
        view_matrix: Mat4,
        projection_matrix: Mat4,
        viewport_size: Vec2,
    ) -> Vec<ObjectId> {
        let viewport_width = viewport_size.x.max(1.0);
        let viewport_height = viewport_size.y.max(1.0);
        let view_projection = projection_matrix * view_matrix;
        if !view_projection.is_finite() {
            return Vec::new();
        }
        ids.iter()
            .copied()
            .filter(|id| {
                self.objects.matching(*id, |object| {
                    project_position_to_screen(
                        view_projection,
                        object.position,
                        viewport_width,
                        viewport_height,
                    )
                    .is_some_and(|screen| {
                        screen.x >= 0.0
                            && screen.y >= 0.0
                            && screen.x <= viewport_width
                            && screen.y <= viewport_height
                    })
                }).is_some()
            })
            .collect()
    }

    /// Runtime host commands query faction rather than controller ownership.
    /// Keep repeated IDs, unlike the selection hotkeys.
    fn live_team_objects(&self, team: Team) -> impl Iterator<Item = &RenderableObject> {
        self.objects.iter()
            .filter(move |o| o.team == team && !o.destroyed && !o.construction.sold)
    }

    fn live_team_ids(
        &self,
        team: Team,
        accept: impl Fn(&RenderableObject) -> bool,
    ) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self.live_team_objects(team)
            .filter(|o| accept(o))
            .map(|o| o.id)
            .collect();
        ids.sort_unstable_by_key(|id| id.0);
        ids
    }

    pub fn alive_sellable_friendly_structure_ids(&self, team: Team) -> Vec<ObjectId> {
        self.live_team_ids(team, |o| {
            // During construction, building identity can precede selectable flags.
            let building = o.is_structure
                || o.production.building_type.is_some()
                || o.commands.object_type == PresentationObjectType::Building;
            !o.construction.under_construction
                && (building
                    || (o.has_kind(KindOf::Structure)
                        && o.is_selectable()))
                && !o.has_kind(KindOf::CommandCenter)
                && o.production.building_type != Some(PresentationBuildingType::CommandCenter)
        })
    }

    fn can_offer_upgrade(o: &RenderableObject) -> bool {
        !o.disables.disabled
            && !o.construction.under_construction
            && (o.has_kind(KindOf::Structure)
                || o.commands.object_type == PresentationObjectType::Building
                || o.production.can_produce
                || o.production.building_type.is_some())
    }

    pub fn alive_upgrade_producer_structure_ids(&self, team: Team) -> Vec<ObjectId> {
        self.live_team_ids(team, Self::can_offer_upgrade)
    }

    pub(crate) fn first_local_upgrade_producer(&self) -> Option<ObjectId> {
        self.live_team_objects(self.local_team())
            .filter(|o| Self::can_offer_upgrade(o))
            .map(|o| o.id)
            .min_by_key(|id| id.0)
    }

    pub fn alive_construct_builder_ids(&self, team: Team) -> Vec<ObjectId> {
        self.live_team_ids(team, |o| {
            !o.disables.disabled && o.is_builder()
        })
    }

    pub fn box_select_unit_ids(
        &self,
        player_team: crate::game_logic::Team,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> Vec<ObjectId> {
        let _ = player_team;
        let mut candidates = Vec::new();
        for o in &self.objects {
            let pos = o.position;
            if pos.x < min_x || pos.x > max_x || pos.z < min_z || pos.z > max_z {
                continue;
            }
            if let Some(picked) = self.resolve_box_pick_object(o) {
                candidates.push(picked);
            }
        }
        self.finalize_box_selection(candidates)
    }

    /// Select units inside the actual screen-space drag rectangle.
    ///
    /// C++ `SelectionTranslator` sends an `IRegion2D` pixel region to
    /// `TacticalView::iterateDrawablesInRegion`; it does not turn the two
    /// ground-ray intersections into a world X/Z rectangle.  More
    /// specifically, `W3DView::iterateDrawablesInRegion` projects each
    /// drawable's center and compares that point to the normalized region;
    /// drag selection does not inflate the region by geometry or selection
    /// radius. The presentation object list remains frozen, while the current
    /// camera matrices only project those frozen positions into the input/UI
    /// coordinate system.
    ///
    /// Selection membership follows `SelectionXlat.cpp:628-693` / `761-795`:
    /// friendlies win; a lone locally-owned building or FireBase container
    /// can be selected; otherwise exactly one enemy, civilian, or ally.
    pub fn box_select_unit_ids_in_screen_rect(
        &self,
        player_team: crate::game_logic::Team,
        view_matrix: Mat4,
        projection_matrix: Mat4,
        start: Vec2,
        end: Vec2,
        viewport_size: Vec2,
    ) -> Vec<ObjectId> {
        let _ = player_team;
        let viewport_width = viewport_size.x.max(1.0);
        let viewport_height = viewport_size.y.max(1.0);
        let view_projection = projection_matrix * view_matrix;
        if !view_projection.is_finite() {
            return Vec::new();
        }
        // C++ W3DView requires CameraClass::INSIDE_FRUSTUM before checking
        // the region. Intersect it with the viewport, retaining inclusive edges.
        let min_x = start.x.min(end.x).max(0.0);
        let max_x = start.x.max(end.x).min(viewport_width);
        let min_y = start.y.min(end.y).max(0.0);
        let max_y = start.y.max(end.y).min(viewport_height);

        let mut candidates = Vec::new();
        for object in &self.objects {
            let Some(screen_position) = project_position_to_screen(
                view_projection,
                object.position,
                viewport_width,
                viewport_height,
            ) else {
                continue;
            };
            // The box takes whoever it touches, not only those whose feet it
            // holds. Buildings still go by their middle.
            let (mut body, mut reach) = (screen_position, 0.);
            if self.poses.enhanced_physics() && object.is_mobile {
                let look = |offset: Vec3| project_position_to_screen(
                    view_projection, object.position + offset, viewport_width, viewport_height,
                );
                let radius = object.bounds.selection_radius * 0.6;
                if let (Some(middle), Some(x), Some(z)) = (
                    look(Vec3::Y * object.bounds.max_height_above_position * 0.5), look(Vec3::X * radius), look(Vec3::Z * radius),
                ) {
                    body = middle;
                    reach = x.distance(screen_position).max(z.distance(screen_position));
                }
            }
            if body.distance(body.clamp(Vec2::new(min_x, min_y), Vec2::new(max_x.max(min_x), max_y.max(min_y)))) > reach {
                continue;
            }
            if let Some(picked) = self.resolve_box_pick_object(object) {
                candidates.push(picked);
            }
        }
        self.finalize_box_selection(candidates)
    }

    /// C++ `ActionManager::canPlayerGarrison` residual for `SelectionInfo.cpp:129-131`.
    /// Used only by live box-select to leave infantry+one-garrisonable as enter.
    pub fn garrisonable_building_ids_in_screen_rect(
        &self,
        view_matrix: Mat4,
        projection_matrix: Mat4,
        start: Vec2,
        end: Vec2,
        viewport_size: Vec2,
    ) -> Vec<ObjectId> {
        let viewport_width = viewport_size.x.max(1.0);
        let viewport_height = viewport_size.y.max(1.0);
        let view_projection = projection_matrix * view_matrix;
        if !view_projection.is_finite() {
            return Vec::new();
        }
        // This query uses the same clipped drawable region as box selection.
        let min_x = start.x.min(end.x).max(0.0);
        let max_x = start.x.max(end.x).min(viewport_width);
        let min_y = start.y.min(end.y).max(0.0);
        let max_y = start.y.max(end.y).min(viewport_height);

        let mut ids = Vec::new();
        for object in &self.objects {
            if !self.presentation_can_player_garrison(object) {
                continue;
            }
            let Some(screen_position) = project_position_to_screen(
                view_projection,
                object.position,
                viewport_width,
                viewport_height,
            ) else {
                continue;
            };
            if screen_position.x < min_x
                || screen_position.x > max_x
                || screen_position.y < min_y
                || screen_position.y > max_y
            {
                continue;
            }
            if !ids.contains(&object.id) {
                ids.push(object.id);
            }
        }
        ids
    }

    fn presentation_can_player_garrison(&self, object: &RenderableObject) -> bool {
        use crate::game_logic::KindOf;
        if object.drawable_hidden || object.destroyed || object.construction.sold {
            return false;
        }
        if !object.capture.capture_garrisonable && object.occupants.max_garrison == 0 {
            return false;
        }
        let is_structure = Self::presentation_is_structure(object)
            || object.capture.capture_garrisonable
            || object.has_kind(KindOf::GarrisonableUntilDestroyed);
        if !is_structure {
            return false;
        }
        if self.is_owned_by_local(object) {
            return true;
        }
        if self.is_enemy_of_local(object) {
            return false;
        }
        object.occupants.occupant_count == 0 && object.occupants.garrisoned_units.is_empty()
    }

    /// C++ `addDrawableToList` + FireBase non-enclosing container prop
    /// (`SelectionInfo.cpp:336-346`). Occupants that are not independently
    /// selectable promote their visible container.
    fn resolve_box_pick_object<'a>(
        &'a self,
        object: &'a RenderableObject,
    ) -> Option<&'a RenderableObject> {
        if object.drawable_hidden {
            return None;
        }
        if object.is_selectable() && object.occupants.contained_by.is_none() {
            if self.box_pick_hides_non_local(object) {
                return None;
            }
            return Some(object);
        }
        let container_id = object.occupants.contained_by?;
        let container = self
            .objects
            .iter()
            .find(|candidate| candidate.id == container_id)?;
        if !crate::game_logic::host_fire_base::is_fire_base_template(&container.template_name) {
            return None;
        }
        self.resolve_box_pick_object(container)
    }

    /// C++ `addDrawableToList` fog / undetected-stealth peel for neutrals and enemies.
    pub fn box_pick_hides_non_local(&self, object: &RenderableObject) -> bool {
        if self.is_owned_by_local(object) {
            return false;
        }
        let fogged = matches!(
            object.vision.drawable_shroud.raw_status,
            PresentationObjectShroudStatus::Fogged
                | PresentationObjectShroudStatus::Shrouded
                | PresentationObjectShroudStatus::InvalidButPreviousValid
        ) || object.vision.fow_visibility.visibility_alpha < 0.95;
        let stealthed = object.stealth.stealthed && !object.stealth.detected;
        fogged || stealthed
    }

    fn presentation_is_structure(object: &RenderableObject) -> bool {
        use crate::game_logic::KindOf;
        object.is_structure
            || object.has_kind(KindOf::Structure)
            || object.commands.object_type == PresentationObjectType::Building
    }

    /// C++ `SelectionXlat.cpp:628-693` then the `761-795` emit filter.
    fn finalize_box_selection(&self, candidates: Vec<&RenderableObject>) -> Vec<ObjectId> {
        use crate::game_logic::Team;

        let mut unique = candidates;
        let mut seen = std::collections::HashSet::with_capacity(unique.len());
        unique.retain(|candidate| seen.insert(candidate.id));

        let mut mine = 0u32;
        let mut mine_buildings = 0u32;
        let mut enemies = 0u32;
        let mut civilians = 0u32;
        let mut friends = 0u32;
        for object in &unique {
            if self.is_owned_by_local(object) {
                mine += 1;
                if Self::presentation_is_structure(object) {
                    mine_buildings += 1;
                }
            } else if self.is_enemy_of_local(object) {
                enemies += 1;
            } else if object.team == Team::Neutral {
                civilians += 1;
            } else if self.is_allied_with_local(object) {
                friends += 1;
            }
        }

        let mut select_mine = false;
        let mut select_mine_buildings = false;
        let mut select_enemies = false;
        let mut select_civilians = false;
        let mut select_friends = false;
        if mine > 0 {
            select_mine = true;
            if mine_buildings == 1 && mine == 1 {
                select_mine_buildings = true;
            } else if mine_buildings > 0 {
                let mut only_one_building_selectable = true;
                let mut building_id = None;
                for object in &unique {
                    if Self::presentation_is_structure(object) {
                        match building_id {
                            None => building_id = Some(object.id),
                            Some(id) if id != object.id => only_one_building_selectable = false,
                            _ => {}
                        }
                    } else if object.is_selectable() {
                        only_one_building_selectable = false;
                    }
                    if !only_one_building_selectable {
                        break;
                    }
                }
                if only_one_building_selectable {
                    select_mine_buildings = true;
                }
            }
        } else if enemies > 0 && civilians > 0 && friends > 0 {
            return Vec::new();
        } else if enemies == 1 {
            select_enemies = true;
        } else if civilians == 1 {
            select_civilians = true;
        } else if friends == 1 {
            select_friends = true;
        }

        if !(select_mine || select_enemies || select_civilians || select_friends) {
            return Vec::new();
        }

        unique
            .into_iter()
            .filter_map(|object| {
                if object.occupants.contained_by.is_some() {
                    return None;
                }
                if select_mine && self.is_owned_by_local(object) {
                    if !Self::presentation_is_structure(object) || select_mine_buildings {
                        return Some(object.id);
                    }
                    return None;
                }
                if select_enemies && self.is_enemy_of_local(object) {
                    return Some(object.id);
                }
                if select_civilians && object.team == Team::Neutral {
                    return Some(object.id);
                }
                if select_friends
                    && self.is_allied_with_local(object)
                    && !self.is_owned_by_local(object)
                {
                    return Some(object.id);
                }
                None
            })
            .collect()
    }

}

pub(super) fn project_position_to_screen(
    view_projection: Mat4,
    position: Vec3,
    viewport_width: f32,
    viewport_height: f32,
) -> Option<Vec2> {
    let clip = view_projection * position.extend(1.0);
    // A non-positive W is behind the camera for Main's right-handed WGPU
    // projection.  Keeping the sign is essential: `abs(w)` would mirror
    // behind-camera objects into a legitimate drag rectangle.
    if !clip.is_finite() || clip.w <= f32::EPSILON {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.is_finite() || !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    let screen = Vec2::new(
        (ndc.x + 1.0) * 0.5 * viewport_width,
        (1.0 - ndc.y) * 0.5 * viewport_height,
    );
    screen.is_finite().then_some(screen)
}
