use super::*;
use game_engine::common::fast_hash::FxHashMap;

// Replays can have multiple rows per ID. Containment falls back to the
// first archived row. Riders use the first resident, meshes the last named one.
struct DirectRows<'a> {
    archived: &'a RenderableObject,
    resident: Option<&'a PresentationDirectHostDrawable>,
    visual: Option<&'a PresentationDirectHostDrawable>,
    owned: bool,
}

fn index_drawables(rows: &[PresentationDirectHostDrawable]) -> FxHashMap<ObjectId, DirectRows<'_>> {
    let mut index = FxHashMap::with_capacity_and_hasher(rows.len(), Default::default());
    for row in rows {
        let entry = index.entry(row.object.id).or_insert(DirectRows {
            archived: &row.object,
            resident: None,
            visual: None,
            owned: false,
        });
        if row.resident {
            entry.resident.get_or_insert(row);
            if !row.visual_template_name.trim().is_empty() {
                entry.visual = Some(row);
            }
        }
    }
    index
}

fn template_uses_overlord_draw(template: &str) -> bool {
    ["overlord", "helix", "spectregunship"].iter().any(|name| {
        template
            .as_bytes()
            .windows(name.len())
            .any(|w| w.eq_ignore_ascii_case(name.as_bytes()))
    })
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
        let capacity = target.normal_enter_capacity()?;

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
            if !same_controller && (occupied > 0 || target.selection.is_faction_structure) {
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
            if target.selection.is_faction_structure {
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
        let apply_template = |input: &mut UnitRenderInput, template: &str| {
            let assets = self.scene.asset_owner.0.as_deref();
            let model_key = crate::assets::mesh_asset_resolve::model_key_from_presentation(
                assets, Some(template), template,
            );
            let fallback = (!model_key.trim().is_empty()).then(|| crate::assets::AuthoredDrawModel {
                module_index: 0,
                model_key,
                ..Default::default()
            });
            input.resolve_draw_models_for_template(assets, template, fallback.as_slice());
        };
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
                if object.stealth.disguised && !self.is_allied_with_local(object)
                    && let Some(template) = object.stealth.disguise_as_template.as_deref()
                    && !template.is_empty()
                {
                    apply_template(&mut input, template);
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
                    apply_template(input, visual_template_name);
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
        let mesh_allowed = |object: &RenderableObject,
                            allow_destroyed: bool,
                            rows: &FxHashMap<ObjectId, DirectRows<'_>>| {
            (allow_destroyed || !object.destroyed)
                && !object.drawable_hidden
                && !object.visual.engine_bridged
                && object.occupants.contained_by.is_none_or(|id| {
                    self.rider_should_draw(object.id, id, rows.get(&id))
                })
                && !self.local_viewer_hides_stealthed(object)
        };
        // C++ StealthUpdate::changeVisualDisguise destroys/recreates the
        // Drawable with `m_disguiseAsTemplate` before it decides only the
        // viewer-relative indicator color. A GameWorld-primary row may still
        // carry the original gameplay template, so make the frozen direct
        // visual identity authoritative for every matching resident row—not
        // merely for an absent/deferred-death fallback row.
        let mut rows = index_drawables(&self.poses.direct_host_drawables);

        for (index, object) in self.drawable_objects().enumerate() {
            if index % 64 == 0 && cancelled() {
                return None;
            }
            if object.visual.engine_bridged {
                // RenderBridge owns this ID even if a host Drawable is resident.
                if let Some(entry) = rows.get_mut(&object.id) {
                    entry.owned = true;
                }
                continue;
            }
            if !mesh_allowed(object, false, &rows) {
                continue;
            }
            let direct = rows.get_mut(&object.id).and_then(|entry| {
                entry.owned = true;
                entry.visual
            });
            visit(object, direct);
        }

        for (index, direct) in self.poses.direct_host_drawables.iter().enumerate() {
            if index % 64 == 0 && cancelled() {
                return None;
            }
            if !direct.resident
                || rows.get(&direct.object.id).is_none_or(|entry| entry.owned)
                || !mesh_allowed(&direct.object, true, &rows)
            {
                continue;
            }
            if let Some(entry) = rows.get_mut(&direct.object.id) {
                entry.owned = true;
            }
            visit(&direct.object, Some(direct));
        }
        Some(())
    }

    /// ControlBar::showRallyPoint creates a client-only drawable.
    pub(crate) fn rally_point_marker_inputs(&self) -> Vec<UnitRenderInput> {
        #[cfg(feature = "game_client")]
        {
            let leftovers = gamelogic::helpers::TheGameClient
                .leftover_drawables_named(UnitRenderInput::RALLY_POINT_MARKER);
            if !leftovers.is_empty() {
                let Some(base) = self.objects.iter()
                    .find(|o| o.selected && o.production.rally_point.is_some())
                    .or_else(|| self.objects.iter().find(|o| o.production.rally_point.is_some()))
                else {
                    return Vec::new();
                };
                return leftovers.into_iter().map(|(draw_id, state)| {
                    let position = glam::Vec3::new(state.position.x, state.position.y, state.position.z);
                    let mut input = UnitRenderInput::rally_point_marker(self, base, draw_id, position);
                    input.orientation = state.orientation;
                    input.team_color = [
                        state.indicator_color.r as f32 / 255.0,
                        state.indicator_color.g as f32 / 255.0,
                        state.indicator_color.b as f32 / 255.0,
                        1.0,
                    ];
                    input
                }).collect();
            }
        }

        self.objects.iter().filter_map(|object| {
            let point = object.production.rally_point?;
            if object.destroyed || !object.selected
                || !(object.is_structure
                    || object.has_kind(crate::game_logic::KindOf::AutoRallypoint))
            {
                return None;
            }
            Some(UnitRenderInput::rally_point_marker(self, object, object.id.0, point))
        }).collect()
    }

    /// Fire Base and ParachuteContain expose all occupants. W3DOverlordTankDraw
    /// exposes only the first portable rider, using the carrier's installed draw plan.
    fn rider_should_draw(
        &self,
        rider: ObjectId,
        carrier: ObjectId,
        rows: Option<&DirectRows<'_>>,
    ) -> bool {
        let Some(container) = self.objects.by_id(carrier).or_else(|| rows.map(|row| row.archived)) else {
            return false;
        };
        if container.transport.contain_module_kind == crate::game_logic::ContainModuleKind::Parachute {
            return true;
        }
        let exposes_first_rider = || match rows.and_then(|row| row.resident) {
            Some(PresentationDirectHostDrawable { receiving_client_template: Some(template), .. }) => {
                template.uses_overlord_rider_draw()
            }
            Some(row) if row.authored_client_template_required => false,
            Some(row) if !row.visual_template_name.trim().is_empty() => {
                template_uses_overlord_draw(&row.visual_template_name)
            }
            _ => template_uses_overlord_draw(&container.template_name),
        };
        (container.occupants.garrisoned_units.first() == Some(&rider) && exposes_first_rider())
            || crate::game_logic::host_fire_base::is_fire_base_template(&container.template_name)
    }

    /// Projectile mesh pass inputs from frozen in-flight projectiles (model_key residual).
    pub fn projectile_render_inputs(&self) -> Vec<ProjectileRenderInput> {
        let mut inputs: Vec<_> = self.effects.projectiles.iter()
            .filter_map(ProjectileRenderInput::from_presentation)
            .collect();
        inputs.sort_by_key(|p| p.id.0);
        inputs
    }

    pub(crate) fn standalone_projectile_render_inputs(&self) -> Vec<ProjectileRenderInput> {
        self.objects.filter_standalone_projectiles(self.projectile_render_inputs())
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
            || !clicked.is_mass_selectable()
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
                    && o.is_mass_selectable()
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

    /// Runtime-host residual: first alive mobile friendly (select_local_unit).
    pub fn first_mobile_friendly_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        self.objects
            .iter()
            .find(|o| {
                o.team == player_team
                    && o.is_mobile
                    && o.is_selectable()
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
                    && o.production.building_type
                        .map(PresentationBuildingType::is_unit_producer)
                        .unwrap_or(false)
            })
            .or_else(|| self.objects.iter().find(usable))
            .map(|o| o.id)
    }

    pub fn first_enemy_attackable_id(
        &self,
        player_team: crate::game_logic::Team,
    ) -> Option<ObjectId> {
        let _ = player_team;
        // Fail-closed on non-local FOW unless Clear (is_enemy_attackable parity).
        self.objects
            .iter()
            .find(|o| {
                self.is_enemy_of_local(o)
                    && o.vision.fow_visibility.visibility_alpha >= 0.95
                    && o.is_attackable()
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
        let _ = player_team;
        // Fail-closed on non-local FOW unless Clear (is_enemy_attackable /
        // first_enemy_attackable_id parity). Force-attack object residual must not
        // pick fogged/black enemies the local player cannot see.
        let visible_enemy = |o: &&RenderableObject| {
            self.is_enemy_of_local(o)
                && o.vision.fow_visibility.visibility_alpha >= 0.95
                && o.is_attackable()
        };
        let mobile = self.objects.iter().find(|o| {
            visible_enemy(o)
                && !o.has_kind(KindOf::Structure)
                && o.commands.object_type != PresentationObjectType::Building
        });
        mobile
            .or_else(|| self.objects.iter().find(visible_enemy))
            .map(|o| o.id)
    }
}
