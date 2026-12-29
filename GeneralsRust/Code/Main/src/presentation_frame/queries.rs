use super::*;
use game_engine::common::fast_hash::FxHashMap;

fn template_uses_overlord_draw(template: &str) -> bool {
    let t = template.to_ascii_lowercase();
    t.contains("overlord") || t.contains("helix") || t.contains("spectregunship")
}

impl PresentationFrame {
    /// Physics-visual inputs frozen from this session's current Object state.
    #[cfg(feature = "game_client")]
    pub fn physics_visual_facts(&self, id: ObjectId) -> Option<HostPhysicsVisualFacts> {
        self.poses.host_physics_visuals
            .objects
            .get(&id)
            .map(|object| object.facts)
    }

    /// C++ `ActionManager::canEnterObject(..., CHECK_CAPACITY)` expressed only
    /// through the immutable frame used by physical RMB input.
    ///
    /// This is intentionally a capability/capacity gate rather than a target
    /// name heuristic.  The authoritative command executor repeats legality
    /// when the queued order is consumed, but the cursor/translator must make
    /// the same decision before it posts `MSG_ENTER`.
    pub fn normal_enter_target_available_for_local(&self, target: &RenderableObject) -> bool {
        self.normal_enter_available_capacity_for_local(target)
            .is_some_and(|available| available > 0)
    }

    /// Remaining capacity in the frozen target for the local player's selected
    /// rider.  A normal transport reports remaining authored passenger slots;
    /// garrison/tunnel roles report remaining bodies.  Physical RMB compares a
    /// selected rider's frozen slot count against this before it emits Enter.
    pub fn normal_enter_available_capacity_for_local(
        &self,
        target: &RenderableObject,
    ) -> Option<usize> {
        if target.destroyed || target.construction.sold || target.construction.under_construction || target.disables.subdued {
            return None;
        }
        if !target.supports_normal_enter() {
            return None;
        }
        // Hidden UI counts cannot establish actual occupancy. A hostless or
        // deserialized frame must not manufacture a containment decision.
        let authoritative_count = target.occupants.normal_enter_authoritative_occupant_count?;
        let Some(capacity) = target.normal_enter_capacity() else {
            return None;
        };

        let same_controller = self.normal_enter_controller_matches_local(target);
        let shared_tracker = target.transport.is_tunnel_network
            || matches!(
                target.transport.contain_module_kind,
                crate::game_logic::ContainModuleKind::Cave
                    | crate::game_logic::ContainModuleKind::Tunnel
            );
        if shared_tracker {
            // ActionManager's foreign-controller rule precedes the tracker
            // eligibility check; Cave/Tunnel do not use OpenContain masks.
            let occupied = authoritative_count;
            if !same_controller && (occupied > 0 || target.is_faction_structure) {
                return None;
            }
            return capacity.checked_sub(occupied);
        }
        let relationship = self.normal_enter_relationship_for_local(target);
        if !target.normal_enter_allows_relationship(relationship) {
            return None;
        }
        if target.normal_enter_requires_exact_controller() && !same_controller {
            return None;
        }

        if target.transport.contain_module_kind == crate::game_logic::ContainModuleKind::RiderChange {
            // The selected source is checked against the frozen roster by the
            // input translator.  Do not use the occupied one-seat count here:
            // a legal RiderChange command replaces that payload atomically.
            return (!target.transport.rider_change_allowed_templates.is_empty()).then_some(usize::MAX);
        }

        // C++ ActionManager.cpp:656-675: non-owner may Enter a non-faction
        // container that is empty *or* only STEALTH_GARRISON occupied.
        // Frozen stealth count is independent of hide-from-nonallies.
        if !same_controller {
            if target.is_faction_structure {
                return None;
            }
            let stealth = target.occupants.stealth_garrison_occupant_count as usize;
            let contain_count = authoritative_count.max(stealth);
            let non_stealth = contain_count.saturating_sub(stealth);
            if non_stealth > 0 {
                return None;
            }
            if stealth > 0 && non_stealth == 0 {
                return Some(usize::MAX);
            }
        }

        if !target.normal_enter_uses_transport_slots() {
            return capacity.checked_sub(target.normal_enter_occupant_count());
        }

        // Mobile TransportContain tracks m_extraSlotsInUse.  The roster must
        // be complete enough to price every current passenger; old sparse
        // presentation records fail closed rather than charging one body per
        // vehicle.
        if target.normal_enter_occupant_count() != target.occupants.garrisoned_units.len() {
            return None;
        }
        let mut slots_in_use = 0usize;
        for occupant_id in &target.occupants.garrisoned_units {
            let occupant = self
                .objects.by_id(*occupant_id)?;
            let slots = occupant.transport.transport_slot_count;
            if slots == 0 {
                return None;
            }
            slots_in_use = slots_in_use.checked_add(slots)?;
        }
        capacity.checked_sub(slots_in_use)
    }

    /// Same exact controlling player check as the authority-side
    /// `GameLogic::normal_enter_controller_matches`, using only frozen player
    /// provenance.  Team fallback is allowed only when the whole frame is a
    /// genuinely ownerless, unambiguous legacy snapshot.
    fn normal_enter_controller_matches_local(&self, target: &RenderableObject) -> bool {
        match target.owner_player_id {
            Some(owner_player_id) => {
                self.normal_enter_valid_explicit_owner(target) == Some(owner_player_id)
                    && owner_player_id == self.local.player_id
            }
            None => {
                self.uses_legacy_team_ownership_fallback()
                    && target.team == self.local.team
                    && self.normal_enter_unique_live_player_for_team(target.team)
                        == Some(self.local.player_id)
            }
        }
    }

    /// Frozen C++ `Player::getRelationship` for OpenContain admission.
    fn normal_enter_relationship_for_local(
        &self,
        target: &RenderableObject,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;

        match target.owner_player_id {
            Some(target_owner)
                if self.normal_enter_valid_explicit_owner(target) == Some(target_owner) =>
            {
                if target_owner == self.local.player_id {
                    return Relationship::Allies;
                }
                let Some(local) = self
                    .player_info(self.local.player_id)
                    .filter(|player| player.is_alive)
                else {
                    return Relationship::Neutral;
                };
                let Some(owner) = self
                    .player_info(target_owner)
                    .filter(|player| player.is_alive)
                else {
                    return Relationship::Neutral;
                };
                if local.alliance_team >= 0 && local.alliance_team == owner.alliance_team {
                    Relationship::Allies
                } else {
                    Relationship::Enemies
                }
            }
            None if self.uses_legacy_team_ownership_fallback()
                && self.normal_enter_unique_live_player_for_team(self.local.team)
                    == Some(self.local.player_id)
                && self
                    .normal_enter_unique_live_player_for_team(target.team)
                    .is_some() =>
            {
                if target.team == self.local.team {
                    Relationship::Allies
                } else if target.team == Team::Neutral || self.local.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
            _ => Relationship::Neutral,
        }
    }

    /// Explicit ownership must identify a live player with the matching
    /// faction.  A stale owner is intentionally not reinterpreted through
    /// team/faction fallback.
    fn normal_enter_valid_explicit_owner(&self, object: &RenderableObject) -> Option<u32> {
        object.owner_player_id.and_then(|player_id| {
            self.player_info(player_id)
                .filter(|player| player.is_alive && player.team == object.team)
                .map(|player| player.id)
        })
    }

    fn normal_enter_unique_live_player_for_team(&self, team: Team) -> Option<u32> {
        if team == Team::Neutral {
            return None;
        }
        let mut players = self
            .players
            .iter()
            .filter(|player| player.is_alive && player.team == team)
            .map(|player| player.id);
        let first = players.next()?;
        players.next().is_none().then_some(first)
    }

    pub fn alive_object_count(&self) -> usize {
        // Alive count residual excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Stable object-id list for the production render collect path.
    /// Presentation owns unit identity + unit FOW; mesh asset load may still
    /// consult asset systems (not live object transform / shroud re-read).
    pub fn renderable_object_ids(&self) -> Vec<ObjectId> {
        self.drawable_objects()
            .filter(|o| !o.destroyed)
            .map(|o| o.id)
            .collect()
    }

    pub(crate) fn drawable_objects(&self) -> impl Iterator<Item = &RenderableObject> {
        self.objects.iter().filter(|object| !object.drawable_hidden)
    }

    /// Main unit mesh pass inputs from the snapshot only (no GameLogic / shroud borrow).
    ///
    /// The ordinary GameWorld roster filters gameplay-destroyed and
    /// engine-bridged objects (RenderBridge owns the latter).  A resident
    /// direct-host record may fill an omitted ordinary row so its C++ Drawable
    /// can remain visible during deferred death/rubble lifetime, but it never
    /// bypasses bridge, containment, or stealth ownership gates.
    /// Includes local-player FOW alpha for skip/darkening without mid-render queries.
    pub fn unit_render_inputs(&self) -> Vec<UnitRenderInput> {
        if self.scene.render_memo.is_armed() {
            return self.unit_render_inputs_shared().as_ref().clone();
        }
        self.compute_unit_render_inputs()
    }

    /// Read-only view of `unit_render_inputs()`; inside an armed render the
    /// derivation runs once for every consumer of this frame.
    pub fn unit_render_inputs_shared(&self) -> std::sync::Arc<Vec<UnitRenderInput>> {
        if !self.scene.render_memo.is_armed() {
            return std::sync::Arc::new(self.compute_unit_render_inputs());
        }
        self.scene.render_memo
            .unit_inputs(|| self.compute_unit_render_inputs())
    }

    /// Finish the immutable input reads and hand the collector its mutable rows.
    pub(crate) fn take_unit_render_inputs(&self) -> Vec<UnitRenderInput> {
        self.scene.render_memo
            .take_unit_inputs()
            .unwrap_or_else(|| self.compute_unit_render_inputs())
    }

    /// Start a render during which this frame is not mutated.
    pub fn arm_render_memo(&self) {
        self.scene.render_memo.arm();
    }

    pub fn disarm_render_memo(&self) {
        self.scene.render_memo.disarm();
    }

    fn compute_unit_render_inputs(&self) -> Vec<UnitRenderInput> {
        self.take_prepared()
            .unwrap_or_else(|| self.build_unit_render_inputs())
    }

    /// Pure projection of a published frame. The worker never reads host or
    /// drawable state, nor does it consult the render memo it is filling.
    pub(super) fn build_unit_render_inputs(&self) -> Vec<UnitRenderInput> {
        self.project_unit_rows(|| false).expect("inline projection cannot be cancelled")
    }

    pub(super) fn project_unit_rows(&self, cancelled: impl Fn() -> bool) -> Option<Vec<UnitRenderInput>> {
        self.project_unit_rows_into(Vec::new(), cancelled)
    }

    pub(super) fn project_unit_rows_into<'a>(
        &'a self,
        mut inputs: Vec<UnitRenderInput>,
        cancelled: impl Fn() -> bool,
    ) -> Option<Vec<UnitRenderInput>> {
        debug_assert!(inputs.is_empty());
        let make_input =
            |object: &RenderableObject| {
                let mut input = UnitRenderInput::from_renderable_with_environment(
                    self.scene.asset_owner.0.as_deref(),
                    object,
                    self.world_env.is_snow,
                    self.world_env.night_model_condition,
                    self.frame.0,
                );
                input.object_pose = self.poses.object_poses.get(&object.id).copied();
                // The spectator camera has no player to signal camouflage to.
                // Keep explicit script fades and actual visibility filtering.
                if self.match_info.game_mode != crate::game_logic::GameMode::Shell
                    && self.local_viewer_uses_friendly_stealth_look(object)
                {
                    // Leftover setEffectiveOpacity result lives on the host
                    // (SetVisionCamo / camo_friendly_opacity), including mines.
                    input.presentation_opacity = object.stealth.camo_friendly_opacity.clamp(0.0, 1.0);
                }
                // The receiving Drawable owns the mutable second-material
                // residual. RenderPipeline joins its completed full-keyed value
                // after building inputs; host stealth flags cannot recreate it.
                input.presentation_opacity *= object.drawable_opacity(self.frame.0);
                // Compatibility fallback for a GameWorld-only record with no
                // resident direct Drawable identity. The normal direct-host
                // path applies `visual_template_name` below regardless of
                // viewer relation, matching C++ changeVisualDisguise.
                if object.stealth.disguised && !self.is_allied_with_local(object) {
                    if let Some(ref disguise_template) = object.stealth.disguise_as_template {
                        if !disguise_template.is_empty() {
                            let fallback_model_key =
                                crate::assets::mesh_asset_resolve::model_key_from_presentation(
                                    self.scene.asset_owner.0.as_deref(),
                                    Some(disguise_template.as_str()),
                                    disguise_template,
                                );
                            let fallback_draw_models = (!fallback_model_key.trim().is_empty())
                                .then(|| crate::assets::AuthoredDrawModel {
                                    module_index: 0,
                                    model_key: fallback_model_key,
                                    ..Default::default()
                                });
                            input.resolve_draw_models_for_template(
                                self.scene.asset_owner.0.as_deref(),
                                disguise_template,
                                fallback_draw_models.as_slice(),
                            );
                        }
                    }
                }
                input
            };
        let apply_visual_template = |input: &mut UnitRenderInput,
                                     visual_template_name: &str,
                                     visual_mesh_scale: f32,
                                     receiving: &Option<
            std::sync::Arc<crate::game_logic::thing::ReceivingDrawModels>,
        >| {
            if !visual_template_name.trim().is_empty()
                && (visual_template_name != input.template_name || receiving.is_some())
            {
                if let Some(models) = receiving {
                    if visual_template_name != input.template_name {
                        input.template_name = visual_template_name.to_owned();
                    }
                    if !input.receiving_draw_models.as_ref().is_some_and(|current| {
                        std::sync::Arc::ptr_eq(current, models)
                    }) {
                        input.receiving_draw_models = Some(models.clone());
                        input.resolve_draw_models_for_frozen_conditions(self.scene.asset_owner.0.as_deref());
                    }
                } else {
                    let fallback_model_key =
                        crate::assets::mesh_asset_resolve::model_key_from_presentation(
                            self.scene.asset_owner.0.as_deref(),
                            Some(visual_template_name),
                            visual_template_name,
                        );
                    let fallback_draw_models = (!fallback_model_key.trim().is_empty()).then(|| {
                        crate::assets::AuthoredDrawModel {
                            module_index: 0,
                            model_key: fallback_model_key,
                            ..Default::default()
                        }
                    });
                    input.resolve_draw_models_for_template(
                        self.scene.asset_owner.0.as_deref(),
                        visual_template_name,
                        fallback_draw_models.as_slice(),
                    );
                }
            }
            if visual_mesh_scale.is_finite() {
                input.mesh_scale = visual_mesh_scale;
            }
        };

        let apply_direct = |input: &mut UnitRenderInput, direct: &PresentationDirectHostDrawable| {
            apply_visual_template(
                input,
                &direct.visual_template_name,
                direct.visual_mesh_scale,
                &direct.receiving_visual_draw_models,
            );
            input.apply_debris_model_override(direct.debris_model_override.as_deref());
        };

        let assemble = |shadows: &mut super::shadow::ShadowCatalog<'a>,
                        object: &'a RenderableObject,
                        direct: Option<&'a PresentationDirectHostDrawable>| {
            let mut input = make_input(object);
            if let Some(row) = direct {
                apply_direct(&mut input, row);
            }
            input.shadow = shadows.resolve(object, direct, input.presentation_opacity);
            input
        };
        // Admission owns the visual override and fallback order. Only project
        // immutable rows in parallel, with a separate shadow catalog per job.
        // Indexed collection writes directly into the recycled output arena.
        let capacity = self.objects.len().max(self.poses.direct_host_drawables.len());
        if capacity >= 512 && rayon::current_num_threads() > 1 {
            use rayon::prelude::*;
            let mut sources = Vec::with_capacity(capacity);
            self.visit_unit_sources(&cancelled, |object, direct| sources.push((object, direct)))?;
            if cancelled() {
                return None;
            }
            sources.par_iter().with_min_len(192)
                .map_init(super::shadow::ShadowCatalog::default, |catalog, &(object, direct)| {
                    assemble(catalog, object, direct)
                })
                .collect_into_vec(&mut inputs);
            if cancelled() {
                return None;
            }
        } else {
            let mut shadows = super::shadow::ShadowCatalog::default();
            inputs.reserve(capacity);
            self.visit_unit_sources(cancelled, |object, direct| {
                inputs.push(assemble(&mut shadows, object, direct));
            })?;
        }
        Some(inputs)
    }

    /// Interpolation and full draws must choose identical visible objects,
    /// including resident overrides, without projecting unused material data.
    pub(super) fn visit_unit_sources<'a>(
        &'a self,
        cancelled: impl Fn() -> bool,
        mut visit: impl FnMut(&'a RenderableObject, Option<&'a PresentationDirectHostDrawable>),
    ) -> Option<()> {
        // Stealth mesh residual from frozen presentation only.
        // Skip passengers enclosed by their containers.
        // C++ StealthUpdate computes a viewer-relative look. Invisible
        // stealthed units are omitted; a visible-friendly/inactive-viewer look
        // remains in the mesh pass with a separate frozen presentation
        // opacity. FOW alpha must remain untouched for this path.
        let mesh_allowed = |object: &RenderableObject, allow_destroyed: bool| {
            (allow_destroyed || !object.destroyed)
                && !object.drawable_hidden
                && !object.engine_bridged
                // Contained units are not drawn as free world meshes
                // unless they are the C++ OverlordContain friend_getRider()
                // (W3DOverlordTankDraw.cpp:45-78 draws the rider after the hull)
                // or the container leaves its riders visible.
                && (object.occupants.contained_by.is_none()
                    || self.overlord_rider_should_draw(object)
                    || self.non_enclosing_occupant_should_draw(object))
                && !self.local_viewer_hides_stealthed(object)
        };
        // C++ StealthUpdate::changeVisualDisguise destroys/recreates the
        // Drawable with `m_disguiseAsTemplate` before it decides only the
        // viewer-relative indicator color. A GameWorld-primary row may still
        // carry the original gameplay template, so make the frozen direct
        // visual identity authoritative for every matching resident row—not
        // merely for an absent/deferred-death fallback row.
        // Only resident IDs need a fallback check. Track ownership in
        // the same lookup as the visual override, including blank names.
        let mut residents = FxHashMap::with_capacity_and_hasher(
            self.poses.direct_host_drawables.len(), Default::default(),
        );
        for direct in self.poses.direct_host_drawables.iter().filter(|d| d.resident) {
            let (visual, _) = residents.entry(direct.object.id).or_insert((None, false));
            if !direct.visual_template_name.trim().is_empty() {
                *visual = Some(direct);
            }
        }

        for (index, object) in self.drawable_objects().enumerate() {
            if index % 64 == 0 && cancelled() {
                return None;
            }
            if object.engine_bridged {
                // RenderBridge owns this ID even if a host Drawable is resident.
                if let Some((_, owned)) = residents.get_mut(&object.id) {
                    *owned = true;
                }
                continue;
            }
            if !mesh_allowed(object, false) {
                continue;
            }
            let direct = residents.get_mut(&object.id).and_then(|(visual, owned)| {
                *owned = true;
                *visual
            });
            visit(object, direct);
        }

        for (index, direct) in self.poses.direct_host_drawables.iter().enumerate() {
            if index % 64 == 0 && cancelled() {
                return None;
            }
            if !direct.resident {
                continue;
            }
            let Some((_, owned)) = residents.get_mut(&direct.object.id) else { continue };
            if *owned || !mesh_allowed(&direct.object, true) {
                continue;
            }
            *owned = true;

            visit(&direct.object, Some(direct));
        }
        Some(())
    }

    /// ControlBar::showRallyPoint creates a client-only drawable.
    pub(crate) fn rally_point_marker_inputs(&self) -> Vec<UnitRenderInput> {
        let mut inputs = Vec::new();
        let mut leftover_any = false;
        #[cfg(feature = "game_client")]
        {
            for (draw_id, state) in
                gamelogic::helpers::TheGameClient.leftover_drawables_named("RallyPointMarker")
            {
                leftover_any = true;
                let Some(base) = self
                    .objects
                    .iter()
                    .find(|o| o.selected && o.production.rally_point.is_some())
                    .or_else(|| self.objects.iter().find(|o| o.production.rally_point.is_some()))
                else {
                    continue;
                };
                let mut marker = base.clone();
                marker.id = crate::game_logic::ObjectId(0xC000_0000 | draw_id);
                marker.template_name = "RallyPointMarker".to_string();
                marker.position =
                    glam::Vec3::new(state.position.x, state.position.y, state.position.z);
                marker.orientation = state.orientation;
                marker.team_color = [
                    state.indicator_color.r as f32 / 255.0,
                    state.indicator_color.g as f32 / 255.0,
                    state.indicator_color.b as f32 / 255.0,
                    1.0,
                ];
                marker.selected = false;
                marker.production.rally_point = None;
                marker.destroyed = false;
                marker.occupants.contained_by = None;
                marker.draw_playback_identity = None;
                marker.receiving_draw_models = None;
                marker.drawable_shroud = Default::default();
                let mut input = UnitRenderInput::from_renderable_with_environment(
                    self.scene.asset_owner.0.as_deref(),
                    &marker,
                    self.world_env.is_snow,
                    self.world_env.night_model_condition,
                    self.frame.0,
                );
                input.draw_models = crate::assets::resolve_presentation_draw_models_for_conditions(
                    self.scene.asset_owner.0.as_deref(),
                    "RallyPointMarker",
                    &[],
                    input.model_condition_bits_with_combat_flags(),
                )
                .into();
                input.model_key = input
                    .draw_models
                    .first()
                    .map(|model| model.model_key.clone())
                    .unwrap_or_default();
                inputs.push(input);
            }
        }
        if leftover_any {
            return inputs;
        }
        for object in &self.objects {
            if object.destroyed || !object.selected {
                continue;
            }
            let Some(rp) = object.production.rally_point else {
                continue;
            };
            if !object.is_structure
                && !Self::object_has_kind(object, crate::game_logic::KindOf::AutoRallypoint)
            {
                continue;
            }
            let mut marker = object.clone();
            marker.id = crate::game_logic::ObjectId(0xC000_0000 | object.id.0);
            marker.template_name = "RallyPointMarker".to_string();
            marker.position = rp;
            marker.selected = false;
            marker.production.rally_point = None;
            marker.occupants.contained_by = None;
            marker.draw_playback_identity = None;
            marker.receiving_draw_models = None;
            marker.drawable_shroud = Default::default();
            let mut input = UnitRenderInput::from_renderable_with_environment(
                self.scene.asset_owner.0.as_deref(),
                &marker,
                self.world_env.is_snow,
                self.world_env.night_model_condition,
                self.frame.0,
            );
            input.draw_models = crate::assets::resolve_presentation_draw_models_for_conditions(
                self.scene.asset_owner.0.as_deref(),
                "RallyPointMarker",
                &[],
                input.model_condition_bits_with_combat_flags(),
            )
            .into();
            input.model_key = input
                .draw_models
                .first()
                .map(|model| model.model_key.clone())
                .unwrap_or_default();
            inputs.push(input);
        }
        inputs
    }

    /// C++ `OverlordContain::friend_getRider` is the first contained portable
    /// structure. `W3DOverlordTankDraw::doDrawModule` draws that rider after
    /// the hull even though contain hides it from the normal Drawable walk.
    fn overlord_rider_should_draw(&self, object: &RenderableObject) -> bool {
        let Some(container_id) = object.occupants.contained_by else {
            return false;
        };
        let container = self
            .objects.by_id(container_id)
            .or_else(|| {
                self.poses.direct_host_drawables
                    .iter()
                    .find(|direct| direct.object.id == container_id)
                    .map(|direct| &direct.object)
            });
        let Some(container) = container else {
            return false;
        };
        let direct = self
            .poses.direct_host_drawables
            .iter()
            .find(|direct| direct.resident && direct.object.id == container_id);
        let uses_overlord_draw = match direct {
            Some(direct) => match &direct.receiving_client_template {
                Some(template) => template.uses_overlord_rider_draw(),
                None if direct.authored_client_template_required => false,
                None => template_uses_overlord_draw(
                    (!direct.visual_template_name.trim().is_empty())
                        .then_some(direct.visual_template_name.as_str())
                        .unwrap_or(container.template_name.as_str()),
                ),
            },
            None => template_uses_overlord_draw(&container.template_name),
        };
        if !uses_overlord_draw {
            return false;
        }
        container.occupants.garrisoned_units.first().copied() == Some(object.id)
    }

    /// C++ Fire Base GarrisonContain and ParachuteContain leave riders visible.
    fn non_enclosing_occupant_should_draw(&self, object: &RenderableObject) -> bool {
        let Some(container_id) = object.occupants.contained_by else {
            return false;
        };
        let container = self
            .objects.by_id(container_id)
            .or_else(|| {
                self.poses.direct_host_drawables
                    .iter()
                    .find(|direct| direct.object.id == container_id)
                    .map(|direct| &direct.object)
            });
        container.is_some_and(|c| {
            c.transport.contain_module_kind == crate::game_logic::ContainModuleKind::Parachute
                || crate::game_logic::host_fire_base::is_fire_base_template(&c.template_name)
        })
    }

    /// Projectile mesh pass inputs from frozen in-flight projectiles (model_key residual).
    pub fn projectile_render_inputs(&self) -> Vec<ProjectileRenderInput> {
        let mut out = Vec::new();
        for p in &self.effects.projectiles {
            if let Some(input) = ProjectileRenderInput::from_presentation(p) {
                out.push(input);
            }
        }
        out.sort_by_key(|p| p.id.0);
        out
    }

    /// A missile retained in the drawable roster already has a mesh owner.
    /// Leave the public flight and visibility records intact for other clients.
    pub(crate) fn standalone_projectile_render_inputs(&self) -> Vec<ProjectileRenderInput> {
        self.filter_standalone_projectiles(self.projectile_render_inputs())
    }

    pub(super) fn filter_standalone_projectiles(
        &self,
        mut inputs: Vec<ProjectileRenderInput>,
    ) -> Vec<ProjectileRenderInput> {
        if !inputs.is_empty() {
            // Only index the few flying IDs, even in large battles.
            let mut standalone: game_engine::common::fast_hash::FxHashSet<_> =
                inputs.iter().map(|input| input.id).collect();
            for object in &self.objects {
                standalone.remove(&object.id);
                if standalone.is_empty() {
                    break;
                }
            }
            inputs.retain(|input| standalone.contains(&input.id));
        }
        inputs
    }

    /// Structures with a non-empty production queue (ControlBar residual feed).
    pub fn structures_with_production(&self) -> Vec<&RenderableObject> {
        // Fail-closed on sold/disabled production-queue residual feed.
        self.objects
            .iter()
            .filter(|o| {
                o.is_structure
                    && !o.destroyed
                    && !o.construction.sold
                    && !o.disables.disabled
                    && !o.production.queue.is_empty()
            })
            .collect()
    }

    /// Structures currently holding garrisoned units (contain residual feed).
    pub fn garrisoned_structures(&self) -> Vec<&RenderableObject> {
        // Fail-closed on sold garrison residual feed.
        self.objects
            .iter()
            .filter(|o| o.is_structure && !o.destroyed && !o.construction.sold && !o.occupants.garrisoned_units.is_empty())
            .collect()
    }

    /// Net power from non-destroyed objects (presentation economy residual).
    /// Count presentation objects with host turret idle-scan.
    pub fn turret_idle_scan_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.turret.idle_scanning && !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Count presentation objects with host horde weapon-bonus.
    /// Count presentation objects with host detector.
    /// CommandSet name residual for the primary selected object.
    /// Prefers `command_set_override`; empty when unset (template default left to boot path).
    pub fn selected_command_set_name(&self) -> Option<&str> {
        // Primary selection residual fail-closed on sold/unselectable/
        // masked/disabled (not only destroyed) so ControlBar does not show a
        // command set for unusable selected objects.
        let usable = |o: &&RenderableObject| {
            o.selected && !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked && !o.disables.disabled
        };
        let primary = self
            .selected
            .first()
            .copied()
            .or_else(|| self.objects.iter().find(usable).map(|o| o.id))?;
        let o = self.objects.by_id(primary)?;
        if o.destroyed || o.construction.sold || o.selection.unselectable || o.masked || o.disables.disabled {
            return None;
        }
        if !o.commands.command_set_name.is_empty() {
            return Some(o.commands.command_set_name.as_str());
        }
        if o.commands.command_set_override.is_empty() {
            None
        } else {
            Some(o.commands.command_set_override.as_str())
        }
    }

    /// Each selected object's frozen command set, including empty sets.
    /// A missing set must clear the multi-selection intersection.
    pub fn selected_command_set_names(&self) -> Vec<String> {
        let usable = |o: &RenderableObject| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked;
        let mut names = Vec::with_capacity(self.selected.len());
        let mut append = |id| {
            let Some(ro) = self.objects.matching(id, usable) else {
                return;
            };
            names.push(if ro.commands.command_set_name.is_empty() {
                ro.commands.command_set_override.clone()
            } else {
                ro.commands.command_set_name.clone()
            });
        };
        if self.selected.is_empty() {
            for row in self.objects.iter().filter(|o| o.selected && usable(o)) {
                append(row.id);
            }
        } else {
            self.selected.iter().copied().for_each(append);
        }
        names
    }

    pub fn detector_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.stealth.is_detector && !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Count presentation objects with non-empty command_set_override.
    pub fn command_set_override_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| !o.commands.command_set_override.is_empty() && !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Count presentation objects with any Strategy Center battle-plan bonus.
    /// Count presentation objects with host hive-slave.
    /// Count presentation objects with host humvee transport.
    /// Count presentation objects with host innate_stealth.
    pub fn innate_stealth_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.stealth.innate_stealth && !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Count presentation objects with non-zero detection_rate_frames.
    pub fn timed_detector_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.stealth.detection_rate_frames > 0 && !o.destroyed && !o.construction.sold)
            .count()
    }

    pub fn humvee_transport_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.transport.is_humvee_transport && !o.destroyed && !o.construction.sold)
            .count()
    }

    /// Count presentation objects with continuous-fire residual > 0.
    pub fn continuous_fire_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.bonuses.continuous_fire_level > 0 && !o.destroyed && !o.construction.sold)
            .count()
    }

    pub fn battle_plan_bonus_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && !o.construction.sold
                    && (o.bonuses.battle_plan_bombardment
                        || o.bonuses.battle_plan_hold_the_line
                        || o.bonuses.battle_plan_search_and_destroy)
            })
            .count()
    }

    pub fn horde_bonus_object_count(&self) -> usize {
        // Residual counts exclude sold.
        self.objects
            .iter()
            .filter(|o| o.bonuses.horde && !o.destroyed && !o.construction.sold)
            .count()
    }

    pub fn net_power_from_objects(&self) -> i32 {
        // Power residual excludes sold structures (sell removes
        // power contribution from the residual power bar feed).
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold)
            .map(|o| o.power.provided - o.power.consumed)
            .sum()
    }

    /// Objects still under construction (dozer / structure residual).
    pub fn under_construction_objects(&self) -> Vec<&RenderableObject> {
        // UC residual excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && o.construction.under_construction)
            .collect()
    }

    /// Units at Veteran or higher (chevron residual feed).
    pub fn veteran_or_higher_units(&self) -> Vec<&RenderableObject> {
        // Veterancy residual excludes sold.
        self.objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && !o.construction.sold
                    && o.is_unit
                    && !matches!(o.experience.veterancy, PresentationVeterancy::Rookie)
            })
            .collect()
    }

    /// Units currently attacking (status residual).
    pub fn attacking_units(&self) -> Vec<&RenderableObject> {
        // Attacking residual excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && o.weapon.attacking)
            .collect()
    }

    /// Effectively stealthed units (hidden from non-allied targeting residual).
    pub fn effectively_stealthed_units(&self) -> Vec<&RenderableObject> {
        // Stealth residual excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && o.stealth.effectively_stealthed)
            .collect()
    }

    /// Contained (garrisoned/transported) units.
    pub fn contained_units(&self) -> Vec<&RenderableObject> {
        // Contained residual excludes sold containers/occupants.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && o.occupants.contained_by.is_some())
            .collect()
    }

    /// True when local player has any radar provider and radar is not disabled.
    pub fn local_radar_active(&self) -> bool {
        self.local.radar_count > 0 && !self.local.radar_disabled
    }

    /// Energy ratio (produced / max(consumed,1)) for power bar UI.
    pub fn local_energy_ratio(&self) -> f32 {
        let demand = self.local.power_consumed.max(1) as f32;
        self.local.power_produced as f32 / demand
    }

    /// Whether a science name is unlocked for the local player residual.
    pub fn local_has_science(&self, name: &str) -> bool {
        self.local.unlocked_sciences.iter().any(|s| s == name)
    }

    /// Generals rank residual frozen at snapshot.
    pub fn local_rank_level(&self) -> u32 {
        self.local.rank_level
    }

    /// GeneralsExperience skill points.
    pub fn local_skill_points(&self) -> i32 {
        self.local.skill_points
    }

    /// Remaining science purchase points.
    pub fn local_science_purchase_points(&self) -> i32 {
        self.local.science_purchase_points
    }

    /// ControlBar rank bar progress (0..100).
    pub fn local_rank_progress_percent(&self) -> i32 {
        self.local.rank_progress_percent
    }

    pub fn superweapon_timers(&self) -> &[PresentationSuperweaponTimer] {
        &self.indicators.superweapon_timers
    }

    /// Objects with a ready special power (UI / command button feed).
    pub fn special_power_ready_objects(&self) -> Vec<&RenderableObject> {
        // Fail-closed on sold/disabled SP-ready residual feed.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && !o.disables.disabled && o.special_power.ready)
            .collect()
    }

    /// Special-power cooldown fraction remaining in 0..1 (0 = ready).
    pub fn special_power_cooldown_fraction(obj: &RenderableObject) -> f32 {
        if obj.special_power.cooldown <= 0.0 {
            return 0.0;
        }
        (obj.special_power.cooldown_remaining / obj.special_power.cooldown).clamp(0.0, 1.0)
    }

    /// Objects that have applied at least one upgrade residual.
    pub fn upgraded_objects(&self) -> Vec<&RenderableObject> {
        // Upgrade residual feed excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && !o.applied_upgrades.is_empty())
            .collect()
    }

    /// Whether `upgrade` is applied on the object residual.
    pub fn object_has_upgrade(obj: &RenderableObject, upgrade: &str) -> bool {
        obj.applied_upgrades.iter().any(|u| u == upgrade)
    }

    /// Live mine / demo-trap presentation.
    pub fn mine_objects(&self) -> Vec<&RenderableObject> {
        // Mine residual feed excludes sold.
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && o.explosives.has_mine)
            .collect()
    }

    /// True when snapshot object carries `kind` residual.
    pub fn object_has_kind(obj: &RenderableObject, kind: crate::game_logic::KindOf) -> bool {
        match kind {
            crate::game_logic::KindOf::ForceAttackable => obj.is_force_attackable,
            crate::game_logic::KindOf::AlwaysSelectable => obj.selection.always_selectable,
            crate::game_logic::KindOf::RejectUnmanned => obj.capture.reject_unmanned,
            _ => obj.kind_of.iter().any(|k| *k == kind),
        }
    }

    /// C++ `Object::isMassSelectable` (`Object.cpp:3024`): selectable and not a structure.
    /// Double-click type-select refuses buildings (`SelectionXlat.cpp:475`).
    pub fn presentation_is_mass_selectable(obj: &RenderableObject) -> bool {
        use crate::game_logic::KindOf;
        use crate::unit_control::UnitControlSystem;
        UnitControlSystem::presentation_is_selectable(obj)
            && !obj.is_structure
            && !Self::object_has_kind(obj, KindOf::Structure)
            && obj.object_type != PresentationObjectType::Building
    }

    /// Same-template locally-owned mass-selectables (`similarUnitSelection`, InGameUI.cpp:150).
    /// Map-wide: C++ `selectMatchingAcrossRegion(NULL)` / ALT double-click.
    /// Matches `ThingTemplate::isEquivalentTo` plus `OBJECT_STATUS_IS_CARBOMB`,
    /// skips contained occupants (`!object->isContained()`), and skips
    /// `Object::isOffMap()` (playable extent via `world_env` bounds).
    pub fn similar_unit_ids(
        &self,
        clicked_id: ObjectId,
        _player_team: crate::game_logic::Team,
    ) -> Vec<ObjectId> {
        self.similar_unit_ids_where(clicked_id, |_, _| true)
    }

    /// Use the same ground radius as the nearby squad shortcut. Always anchor
    /// on the clicked unit, even when the selection grows across the screen.
    pub fn similar_unit_ids_nearby(
        &self,
        clicked_id: ObjectId,
        _player_team: crate::game_logic::Team,
    ) -> Vec<ObjectId> {
        self.similar_unit_ids_where(clicked_id, |clicked, candidate| {
            let delta = candidate.position - clicked.position;
            delta.x * delta.x + delta.z * delta.z <= 120.0 * 120.0
        })
    }

    fn similar_unit_ids_where(
        &self,
        clicked_id: ObjectId,
        in_scope: impl Fn(&RenderableObject, &RenderableObject) -> bool,
    ) -> Vec<ObjectId> {
        let Some(clicked) = self.objects.by_id(clicked_id) else {
            return Vec::new();
        };
        if clicked.occupants.contained_by.is_some()
            || !self.is_owned_by_local(clicked)
            || !Self::presentation_is_mass_selectable(clicked)
        {
            return Vec::new();
        }
        let clicked_is_carbomb = clicked.explosives.is_carbomb;
        let template = clicked.template_name.as_str();
        self.objects
            .iter()
            .filter(|o| {
                o.occupants.contained_by.is_none()
                    && self.is_owned_by_local(o)
                    && Self::presentation_is_mass_selectable(o)
                    && !self.presentation_is_off_map(o)
                    && in_scope(clicked, o)
                    && (Self::templates_equivalent_for_type_select(
                        template,
                        o.template_name.as_str(),
                    ) || (clicked_is_carbomb && o.explosives.is_carbomb))
            })
            .map(|o| o.id)
            .collect()
    }

    /// C++ `Object::isOffMap` — playable extent, not cargo-plane residual 0..500.
    fn presentation_is_off_map(&self, object: &RenderableObject) -> bool {
        let (world_min, world_max) = self.world_env.world_bounds_vec3();
        crate::game_logic::host_deliver_payload::is_off_map_residual(
            object.position,
            world_min.x,
            world_min.z,
            world_max.x,
            world_max.z,
        )
    }

    /// C++ `ThingTemplate::isEquivalentTo` (`ThingTemplate.cpp:1454-1494`).
    /// Identity plus leftover reskin / final-override / BuildVariations walk.
    /// Not a general-prefix stem compare.
    fn templates_equivalent_for_type_select(left: &str, right: &str) -> bool {
        crate::game_logic::weapon_bootstrap::splash_templates_equivalent(left, right)
    }

    /// C++ `selectMatchingAcrossScreen` (`InGameUI.cpp:4789`): same template, current view only.
    pub fn similar_unit_ids_across_screen(
        &self,
        clicked_id: ObjectId,
        _player_team: crate::game_logic::Team,
        view_matrix: glam::Mat4,
        projection_matrix: glam::Mat4,
        viewport_size: glam::Vec2,
    ) -> Vec<ObjectId> {
        let viewport_width = viewport_size.x.max(1.0);
        let viewport_height = viewport_size.y.max(1.0);
        let view_projection = projection_matrix * view_matrix;
        if !view_projection.is_finite() {
            return Vec::new();
        }
        self.similar_unit_ids_where(clicked_id, |_, object| {
            super::alive::project_position_to_screen(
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
        })
    }

    /// Double-click / ALT variant (`SelectionXlat.cpp:466,498-501`).
    pub fn similar_unit_ids_for_double_click(
        &self,
        clicked_id: ObjectId,
        player_team: crate::game_logic::Team,
        across_map: bool,
        view_matrix: glam::Mat4,
        projection_matrix: glam::Mat4,
        viewport_size: glam::Vec2,
    ) -> Vec<ObjectId> {
        if across_map {
            self.similar_unit_ids(clicked_id, player_team)
        } else {
            self.similar_unit_ids_across_screen(
                clicked_id,
                player_team,
                view_matrix,
                projection_matrix,
                viewport_size,
            )
        }
    }

    /// Right-click residual: enemy attackable under cursor id from snapshot.
    pub fn is_enemy_attackable(
        &self,
        target_id: ObjectId,
        player_team: crate::game_logic::Team,
    ) -> bool {
        use crate::unit_control::UnitControlSystem;
        let _ = player_team;
        // Fail-closed on non-local FOW unless Clear (pick parity).
        self.objects.by_id(target_id)
            .map(|o| {
                self.is_enemy_of_local(o)
                    && o.fow_visibility.visibility_alpha >= 0.95
                    && UnitControlSystem::presentation_is_attackable(o)
            })
            .unwrap_or(false)
    }

    /// Drag-box residual: friendly selectable units whose XZ pose is inside the rect.
    ///
    /// Prefer non-structures when any unit is in the box (C++ InGameUI drag residual).
    /// If only structures are hit, keep a single structure when exactly one is present.
    /// Filter stored ids to alive selectable friendlies (control-group recall residual).
    /// Script camera-slave: first non-destroyed object matching template (case-insensitive).
    /// Control-group double-tap: average XZ pose of listed alive objects.
    /// Runtime-host residual: first alive mobile friendly (select_local_unit).
    pub fn first_mobile_friendly_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        use crate::unit_control::UnitControlSystem;
        self.objects
            .iter()
            .find(|o| {
                o.team == player_team
                    && o.is_mobile
                    && UnitControlSystem::presentation_is_selectable(o)
            })
            .map(|o| o.id)
    }

    /// Runtime-host residual: first constructed structure with production capacity.
    pub fn first_constructed_producer_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        // Prefer barracks/warfactory/airfield; fall back to any can_produce structure.
        // Fail-closed on sold/UC/disabled producers (train UI residual).
        let usable = |o: &&RenderableObject| {
            o.team == player_team
                && !o.destroyed
                && !o.construction.sold
                && !o.construction.under_construction
                && !o.disables.disabled
                && o.production.can_produce
        };
        self.objects
            .iter()
            .find(|o| {
                usable(o)
                    && o.building_type
                        .map(PresentationBuildingType::is_unit_producer)
                        .unwrap_or(false)
            })
            .or_else(|| self.objects.iter().find(usable))
            .map(|o| o.id)
    }

    /// Structures that can produce units (ControlBar factory residual feed).
    pub fn unit_producer_structures(&self) -> Vec<&RenderableObject> {
        // Fail-closed on sold/UC/disabled factory residual feed.
        self.objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && !o.construction.sold
                    && !o.construction.under_construction
                    && !o.disables.disabled
                    && o.production.can_produce
                    && o.building_type
                        .map(PresentationBuildingType::is_unit_producer)
                        .unwrap_or(false)
            })
            .collect()
    }

    /// Runtime-host residual: first alive enemy attackable.

    /// Unique non-empty model keys from alive objects (GPU preload residual).
    pub fn unique_model_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for o in &self.objects {
            if o.destroyed {
                continue;
            }
            if o.draw_models.is_empty() {
                if let Some(k) = o.model_key.as_ref() {
                    if !k.is_empty() && seen.insert(k.clone()) {
                        keys.push(k.clone());
                    }
                }
            } else {
                for draw_model in o.draw_models.iter() {
                    if !draw_model.model_key.is_empty() && seen.insert(draw_model.model_key.clone())
                    {
                        keys.push(draw_model.model_key.clone());
                    }
                }
            }
        }
        keys
    }

    /// Structures holding supply crates (ControlBar / gather UI).
    pub fn supply_storage_structures(&self) -> Vec<&RenderableObject> {
        // Fail-closed on sold supply-storage residual feed.
        self.objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && !o.construction.sold
                    && (o.supply.authored_warehouse_boxes > 0 || o.supply.stored_supplies > 0)
                    && (o.is_structure
                        || o.building_type.is_some()
                        || o.object_type == PresentationObjectType::Building
                        || o.object_type == PresentationObjectType::Supply)
            })
            .collect()
    }

    /// Friendly workers (dozer / worker command feed by team).
    pub fn friendly_workers(&self, player_team: crate::game_logic::Team) -> Vec<&RenderableObject> {
        use crate::game_logic::KindOf;
        let _ = player_team;
        // Fail-closed on sold/disabled worker residual feed.
        self.objects
            .iter()
            .filter(|o| {
                self.is_owned_by_local(o)
                    && !o.destroyed
                    && !o.construction.sold
                    && !o.disables.disabled
                    && (Self::object_has_kind(o, KindOf::Worker)
                        || Self::object_has_kind(o, KindOf::Dozer))
            })
            .collect()
    }

    pub fn first_enemy_attackable_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        use crate::unit_control::UnitControlSystem;
        let _ = player_team;
        // Fail-closed on non-local FOW unless Clear (is_enemy_attackable parity).
        self.objects
            .iter()
            .find(|o| {
                self.is_enemy_of_local(o)
                    && o.fow_visibility.visibility_alpha >= 0.95
                    && UnitControlSystem::presentation_is_attackable(o)
            })
            .map(|o| o.id)
    }

    /// Host `attack_nearest_enemy`: FOW-clear attackable first, then force-attack.
    pub fn first_enemy_attack_command_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        // Prefer is_enemy_attackable parity, then force-attack fallback.
        self.first_enemy_attackable_id(player_team)
            .or_else(|| self.first_enemy_force_attack_id(player_team))
    }

    /// Runtime-host residual: prefer non-structure enemy, else any attackable enemy.
    pub fn first_enemy_force_attack_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        use crate::game_logic::KindOf;
        use crate::unit_control::UnitControlSystem;
        let _ = player_team;
        // Fail-closed on non-local FOW unless Clear (is_enemy_attackable /
        // first_enemy_attackable_id parity). Force-attack object residual must not
        // pick fogged/black enemies the local player cannot see.
        let visible_enemy = |o: &&RenderableObject| {
            self.is_enemy_of_local(o)
                && o.fow_visibility.visibility_alpha >= 0.95
                && UnitControlSystem::presentation_is_attackable(o)
        };
        let mobile = self.objects.iter().find(|o| {
            visible_enemy(o)
                && !Self::object_has_kind(o, KindOf::Structure)
                && o.object_type != PresentationObjectType::Building
        });
        mobile
            .or_else(|| self.objects.iter().find(visible_enemy))
            .map(|o| o.id)
    }
}
