// Included by `game_client/impl_update.rs`: presentation shroud, pose, drawable sync, binding lifecycle, and residual stamping.

impl GameClient {
    /// Apply presentation-owned FOW shroud to bound drawables (no OBJECT_REGISTRY).
    ///
    /// C++ GameClient::update shroud residual (Fogged|Shrouded → fully obscured)
    /// driven by frozen `PresentationFrame` unit FOW instead of live object locks.
    pub fn apply_presentation_shroud_to_drawables<I>(&mut self, entries: I)
    where
        I: IntoIterator<Item = (u32, bool)>,
    {
        for (object_id, fully_obscured) in entries {
            let Some(drawable_id) = self.drawables.drawable_object_map.get(&object_id).copied()
            else {
                continue;
            };
            let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) else {
                continue;
            };
            drawable.set_fully_obscured_by_shroud(fully_obscured);
        }
    }

    /// Apply C++ `GameClient::update` direct-object shroud visibility from a
    /// frozen presentation frame.
    ///
    /// Each entry carries the full runtime binding key returned after the
    /// presentation sync.  It is accepted only if the host epoch, object id,
    /// Drawable id, binding generation, object map, and Drawable inverse map
    /// still agree.  This does not alter ordinary drawable visibility, hidden
    /// state, scene candidates, or clear-frame timestamps.  The latter remain
    /// owned by the W3D direct-scene dispatch that will be wired separately.
    ///
    /// Returns the number of current drawable associations whose direct shroud
    /// state accepted the update.
    fn presentation_direct_drawable_mut(
        &mut self,
        binding_key: PresentationDirectDrawableBindingKey,
    ) -> Option<&mut Box<dyn Drawable>> {
        if binding_key.host_epoch == 0 {
            return None;
        }
        let drawable_id = *self
            .drawables
            .drawable_object_map
            .get(&binding_key.object_id)?;
        let binding = self
            .drawables
            .presentation_direct_drawable_bindings
            .get(&drawable_id)?;
        if binding.binding_key != binding_key || binding_key.drawable_id != drawable_id {
            return None;
        }
        let drawable = self.drawables.drawable_map.get_mut(&drawable_id)?;
        if drawable.get_object_id() != Some(binding_key.object_id) {
            return None;
        }
        let _ = drawable.scene_effectively_hidden()?;
        let _ = drawable.fully_obscured_by_shroud()?;
        Some(drawable)
    }

    pub fn apply_frozen_direct_shroud_statuses<I>(&mut self, logic_frame: u32, entries: I) -> usize
    where
        I: IntoIterator<Item = FrozenDirectShroudStatus>,
    {
        let mut applied = 0;

        for entry in entries {
            let Some(drawable) = self.presentation_direct_drawable_mut(entry.binding_key) else {
                continue;
            };
            if drawable
                .apply_frozen_direct_shroud_status(
                    logic_frame,
                    entry.raw_status,
                    entry.effectively_dead,
                )
                .is_some()
            {
                applied += 1;
            }
        }

        applied
    }

    /// Admit the Object's icon geometry for the current drawable association.
    pub fn admit_drawable_icon_geometry(
        &mut self,
        binding_key: PresentationDirectDrawableBindingKey,
        health_box_position: [f32; 3],
        center_height: f32,
    ) {
        if let Some(drawable) = self
            .presentation_direct_drawable_mut(binding_key)
            .and_then(|drawable| drawable.downcast_mut::<BasicDrawable>())
        {
            drawable.set_presentation_icon_geometry(health_box_position, center_height);
        }
    }

    /// Evaluate one frozen direct candidate at the C++ W3D scene boundary.
    ///
    /// Main invokes this only after its immutable presentation candidate has
    /// passed frustum culling and produced at least one real render item. The
    /// full runtime binding key prevents a stale frame from refreshing a
    /// replacement Drawable's volatile clear history. The concrete Drawable
    /// still owns its source-equivalent effective-hidden check.
    #[must_use]
    pub fn evaluate_frozen_direct_scene_candidate(
        &mut self,
        logic_frame: u32,
        binding_key: PresentationDirectDrawableBindingKey,
        raw_status: generals_sim::object::ObjectShroudStatus,
        effectively_dead: bool,
    ) -> Option<crate::drawable::SceneShroudDecision> {
        self.drawables.evaluate_frozen_direct_scene_candidate(
            logic_frame,
            binding_key,
            raw_status,
            effectively_dead,
        )
    }

    /// Consume one immutable Main scene-candidate ledger.
    ///
    /// The caller has already deduplicated candidates by full binding key and
    /// selected a single frozen view/pass. This client boundary validates the
    /// association again so a stale ledger can never refresh a replacement
    /// Drawable's clear-frame state.
    #[must_use]
    pub fn evaluate_frozen_direct_scene_shroud_candidates<I>(
        &mut self,
        logic_frame: u32,
        candidates: I,
    ) -> Vec<FrozenDirectSceneShroudDecision>
    where
        I: IntoIterator<Item = FrozenDirectSceneShroudCandidate>,
    {
        self.drawables
            .evaluate_frozen_direct_scene_shroud_candidates(logic_frame, candidates)
    }

    /// Read a direct presentation Drawable state guarded by frozen host-world
    /// and object identities.
    ///
    /// An unbound/objectless drawable, an unknown object, a host epoch from a
    /// previous world, a stale association, or a drawable without base direct
    /// shroud state returns `None` rather than being treated as clear.
    #[must_use]
    pub fn presentation_direct_drawable_state(
        &self,
        host_epoch: u64,
        object_id: ObjectID,
    ) -> Option<PresentationDirectDrawableState> {
        self.drawables
            .presentation_direct_drawable_state(host_epoch, object_id)
    }

    /// Compatibility reader for callers that do not yet retain a host epoch.
    ///
    /// New presentation code should use
    /// [`Self::presentation_direct_drawable_state`] and retain its full key.
    #[must_use]
    pub fn presentation_direct_fully_obscured(&self, object_id: ObjectID) -> Option<bool> {
        self.drawables.presentation_direct_fully_obscured(object_id)
    }

    /// Apply a frozen direct visual pose only when its full runtime binding
    /// key still resolves to the same Drawable.
    ///
    /// This is the keyed counterpart to the legacy
    /// [`Self::apply_presentation_pose_to_drawables`] helper for independent
    /// pose updates outside direct Drawable synchronization.
    pub fn apply_frozen_direct_presentation_poses<I>(&mut self, entries: I) -> usize
    where
        I: IntoIterator<Item = FrozenDirectPresentationPose>,
    {
        let mut updated = 0usize;
        for entry in entries {
            let Some(drawable) = self.presentation_direct_drawable_mut(entry.binding_key) else {
                continue;
            };
            let position = Vector3::new(entry.position[0], entry.position[1], entry.position[2]);
            drawable.set_position(position);
            let transform = Matrix4::rotation_y(entry.orientation);
            drawable.set_base_transform(transform);
            updated = updated.saturating_add(1);
        }
        updated
    }

    /// Apply presentation-owned world pose to bound drawables (no OBJECT_REGISTRY).
    ///
    /// C++ drawable instance transform residual driven by frozen `PresentationFrame`
    /// positions/orientation instead of live GameLogic object locks.
    pub fn apply_presentation_pose_to_drawables<I>(&mut self, entries: I) -> usize
    where
        I: IntoIterator<Item = (u32, [f32; 3], f32)>,
    {
        let mut updated = 0usize;
        for (object_id, pos, orientation) in entries {
            let Some(drawable_id) = self.drawables.drawable_object_map.get(&object_id).copied()
            else {
                continue;
            };
            let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) else {
                continue;
            };
            let position = Vector3::new(pos[0], pos[1], pos[2]);
            drawable.set_position(position);
            // C++ `Drawable::draw` starts with the owning Thing/Object world
            // transform, then post-multiplies only the local instance matrix.
            // `BasicDrawable::get_transform()` already supplies the world
            // translation from `set_position`, so carrying it in the instance
            // matrix as well would translate every host-synced drawable twice.
            let transform = Matrix4::rotation_y(orientation);
            drawable.set_base_transform(transform);
            updated += 1;
        }
        updated
    }

    /// Wave 962/963: host presentation drawable ensure (no OBJECT_REGISTRY dual-world).
    ///
    /// Creates missing drawables bound to presentation object ids so pose/shroud
    /// residuals apply without populating the dual-world registry.
    pub fn ensure_presentation_drawables<I>(&mut self, entries: I) -> GameClientResult<usize>
    where
        I: IntoIterator<Item = (u32, String, [f32; 3], f32)>,
    {
        let sync = entries
            .into_iter()
            .map(|(id, tmpl, pos, ori)| PresentationDrawableSync {
                receiving_science_player: None,
                module_admission:
                    crate::core::game_client::PresentationModuleAdmission::Compatibility,
                // The explicit tuple Compatibility adapter has no simulation
                // observations. Authored native admission supplies these facts.
                draw_logic_frame: 0,
                draw_indicator_color: [0; 3],
                draw_physics: Default::default(),
                draw_velocity_magnitude_squared: 0.,
                object_id: id,
                ambient_audio_locality: None,
                host_epoch: 0,
                resident: true,
                visual_template_name: tmpl.clone(),
                template_name: tmpl,
                position: pos,
                orientation: ori,
                float_yaw: 0.0,
                float_pitch: 0.0,
                destroyed: false,
                model_condition_bits: 0,
                body_damage_state: 0,
                kind_names: std::sync::Arc::new(Vec::new()),
                team_color: [1.0, 1.0, 1.0, 1.0],
                effectively_stealthed: false,
                scene_hidden_by_stealth: false,
                health_current: 0.0,
                health_max: 0.0,
                selected: false,
                veterancy_level: 0,
                under_construction: false,
                construction_percent: 0.0,
                sold: false,
                ammo_pip_total: 0,
                ammo_pip_full: 0,
                occupant_count: 0,
                max_garrison: 0,
                disabled: false,
                is_carbomb: false,
                bomb_type: 0,
                bomb_timer_seconds: 0,
                weapon_bonus_enthusiastic: false,
                show_healing: false,
                healing_icon_type: 0,
                garrisoned_ids: Vec::new(),
                emoticon_name: String::new(),
                emoticon_frames_left: 0,
                formation_id: 0,
                caption: String::new(),
                draw_module_names: std::sync::Arc::new(Vec::new()),
                health_box_width: 0.0,
                health_box_z_offset: 0.0,
            });
        Ok(self.sync_presentation_drawables(sync)?.0)
    }

    /// Wave 963: presentation drawable sync residual (ensure + pose/model + prune).
    ///
    /// Direct visual residency is controlled solely by
    /// [`PresentationDrawableSync::resident`].  In particular, `destroyed`
    /// is diagnostic/render data and must not remove an active slow-death or
    /// rubble visual.  Returns `(created, updated, pruned)`. No
    /// OBJECT_REGISTRY dual-world populate.
    pub fn sync_presentation_drawables<I>(
        &mut self,
        entries: I,
    ) -> GameClientResult<(usize, usize, usize)>
    where
        I: IntoIterator<Item = PresentationDrawableSync>,
    {
        self.sync_presentation_drawables_observed(entries, 0, |_| {})
    }

    /// Same actual admission, with a synchronous receiving native-render owner.
    pub fn sync_presentation_drawables_observed<I>(
        &mut self,
        entries: I,
        sync_ms: u32,
        mut observe: impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<(usize, usize, usize)>
    where
        I: IntoIterator<Item = PresentationDrawableSync>,
    {
        self.sync_presentation_drawables_with_content_inner(
            entries,
            sync_ms,
            None,
            None,
            &[],
            observe,
        )
    }

    /// Exact authored admission. The same mutable content owner crosses loading-worker handoff.
    pub fn sync_presentation_drawables_observed_with_content<I>(
        &mut self,
        entries: I,
        sync_ms: u32,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        policy: ReceivingDrawablePolicy,
        observe: impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<(usize, usize, usize)>
    where
        I: IntoIterator<Item = PresentationDrawableSync>,
    {
        self.sync_presentation_drawables_with_content_inner(
            entries,
            sync_ms,
            Some(content),
            Some(policy),
            &[],
            observe,
        )
    }

    /// Unmodified associations remain in the live set. The caller has
    /// checked their full binding keys since the last client publication.
    pub fn sync_presentation_delta<I>(
        &mut self,
        entries: I,
        retained: &[PresentationDirectDrawableBindingKey],
        sync_ms: u32,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        policy: ReceivingDrawablePolicy,
        observe: impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<(usize, usize, usize)>
    where
        I: IntoIterator<Item = PresentationDrawableSync>,
    {
        self.sync_presentation_drawables_with_content_inner(
            entries,
            sync_ms,
            Some(content),
            Some(policy),
            retained,
            observe,
        )
    }

    fn for_each_owned_terrain_draw_mutation<'a>(
        drawable: &mut BasicDrawable,
        source: &'a PresentationDrawableSync,
        observe: &mut impl FnMut(PresentationDrawableMutation<'a>),
    ) {
        use gamelogic::object::draw::{w3d_prop_draw::W3DPropDraw, w3d_tree_draw::W3DTreeDraw};

        let drawable_id = drawable.get_id().0;
        let scale = drawable.get_instance_scale();
        // Presentation is Y-up. Terrain draw requests use the original X/Y
        // ground plane and Z height.
        let position =
            glam::Vec3::new(source.position[0], source.position[2], source.position[1]);
        for slot in drawable.get_draw_modules_mut().iter_mut() {
            let Some(module) = slot.logic_module_mut() else {
                continue;
            };
            let module = module.as_any_mut();
            if let Some(prop) = module.downcast_mut::<W3DPropDraw>() {
                if let Some(request) =
                    prop.react_to_owned_transform(drawable_id, position, source.orientation, scale)
                {
                    observe(PresentationDrawableMutation::TerrainPropAdded { source, request });
                }
            } else if let Some(tree) = module.downcast_mut::<W3DTreeDraw>() {
                if let Some(request) =
                    tree.react_to_owned_transform(drawable_id, position, source.orientation, scale)
                {
                    observe(PresentationDrawableMutation::TerrainTreeAdded { source, request });
                }
            }
        }
    }

    fn owned_terrain_draw_mutations<'a>(
        drawable: &mut BasicDrawable,
        source: &'a PresentationDrawableSync,
    ) -> Vec<PresentationDrawableMutation<'a>> {
        let mut mutations = Vec::new();
        Self::for_each_owned_terrain_draw_mutation(drawable, source, &mut |mutation| {
            mutations.push(mutation);
        });
        mutations
    }

    fn sync_presentation_drawables_with_content_inner<I>(
        &mut self,
        entries: I,
        sync_ms: u32,
        mut content: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        policy: Option<ReceivingDrawablePolicy>,
        retained: &[PresentationDirectDrawableBindingKey],
        mut observe: impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<(usize, usize, usize)>
    where
        I: IntoIterator<Item = PresentationDrawableSync>,
    {
        use crate::drawable::DrawableExt;

        let mut created = 0usize;
        let mut updated = 0usize;
        let entries = entries.into_iter();
        let mut live_bindings =
            game_engine::common::fast_hash::FxHashSet::with_capacity_and_hasher(
                entries.size_hint().0 + retained.len(),
                Default::default(),
            );
        live_bindings.extend(retained.iter().map(|key| (key.host_epoch, key.object_id)));
        let policy_tod = policy.and_then(|policy| policy.time_of_day);

        for e in entries {
            let receiving_tod = if e.module_admission.authored_template().is_some() {
                Some(policy_tod.ok_or_else(|| {
                    GameClientError::InvalidOperation(
                        "authored Drawable requires receiving time of day".into(),
                    )
                })?)
            } else {
                None
            };

            let visual_template_name = Self::presentation_visual_template_name(&e);
            let existing_drawable_id = self
                .drawables
                .drawable_object_map
                .get(&e.object_id)
                .copied();
            let (semantic_lifetime, same_owner, binding_needs_adopt, binding_header_matches) =
                existing_drawable_id
                    .and_then(|drawable_id| {
                        self.drawables
                            .presentation_direct_drawable_bindings
                            .get(&drawable_id)
                            .map(|binding| {
                                let id_match = binding.binding_key.object_id == e.object_id
                                    && binding.binding_key.drawable_id == drawable_id;
                                let epoch_eq = binding.binding_key.host_epoch == e.host_epoch;
                                let epoch_zero = binding.binding_key.host_epoch == 0;
                                (
                                    binding.semantic_lifetime && epoch_eq,
                                    epoch_eq && id_match,
                                    epoch_zero,
                                    (epoch_eq || epoch_zero)
                                        && id_match
                                        && binding.visual_template_name == visual_template_name,
                                )
                            })
                    })
                    .unwrap_or((false, false, false, false));
            if !e.resident && !semantic_lifetime {
                continue;
            }
            let needs_science_check = e.module_admission.authored_template().is_some()
                && e.receiving_science_player.is_none();

            if let Some(drawable_id) = existing_drawable_id {
                if binding_header_matches {
                    let drawable_state = &mut self.drawables.state;
                    if let Some(drawable) = drawable_state.drawable_map.get_mut(&drawable_id) {
                        let admitted_plan = match &e.module_admission {
                            PresentationModuleAdmission::Authored(plan) => Some(plan),
                            PresentationModuleAdmission::Compatibility => None,
                        };
                        let retains_binding = drawable.get_object_id() == Some(e.object_id)
                            && drawable
                                .as_any()
                                .downcast_ref::<BasicDrawable>()
                                .is_some_and(|basic| basic.receiving_template_matches(admitted_plan));
                        if retains_binding {
                            if needs_science_check {
                                // LOD is a constructor choice. A retained High-LOD module
                                // still needs facts after the receiving policy becomes Low.
                                let requires_player = drawable
                                    .as_any_mut()
                                    .downcast_mut::<BasicDrawable>()
                                    .is_some_and(|drawable| {
                                        drawable.get_draw_modules_mut().iter_mut().any(|slot| {
                                            slot.logic_module_mut().is_some_and(|module| {
                                                module
                                                    .get_module_data()
                                                    .as_any()
                                                    .downcast_ref::<W3DScienceModelDrawModuleData>()
                                                    .is_some_and(|data| {
                                                        data.required_science
                                                            != game_engine::common::rts::SCIENCE_INVALID
                                                    })
                                            })
                                        })
                                    });
                                if requires_player {
                                    return Err(GameClientError::InvalidOperation(
                                        "authored science Drawable requires its receiving local-player observation"
                                            .into(),
                                    ));
                                }
                            }
                            live_bindings.insert((e.host_epoch, e.object_id));

                            // An epoch-0 binding was seeded by Client Xfer for a
                            // Drawable this host has never observed (Xfer replaced the
                            // object's Drawable). Its key is new to every renderer, so
                            // announce the replacement before ordinary updates: the
                            // renderer retires the predecessor's constructor receipt
                            // and binds this lifetime instead of rejecting a changed
                            // key. Reused Drawables keep their key and are not adopted.
                            let mut adopted = false;
                            if binding_needs_adopt {
                                if let Some(binding) = drawable_state
                                    .presentation_direct_drawable_bindings
                                    .get_mut(&drawable_id)
                                {
                                    if binding.binding_key.host_epoch == 0 {
                                        binding.binding_key.host_epoch = e.host_epoch;
                                        adopted = true;
                                    }
                                }
                            }
                            if adopted {
                                observe(PresentationDrawableMutation::Destroyed {
                                    host_epoch: e.host_epoch,
                                    object_id: e.object_id,
                                    terrain_tracks: &[],
                                });
                                if let Some(basic) = drawable.downcast_ref::<BasicDrawable>() {
                                    observe(PresentationDrawableMutation::Creating {
                                        source: &e,
                                        initial_transform: basic.native_base_transform(),
                                        sync_ms,
                                    });
                                }
                            }
                            if let Some(basic) = drawable.downcast_mut::<BasicDrawable>() {
                                // Preserve both setter boundaries (translation, then yaw).
                                // A retained stationary resident publishes neither transform.
                                let previous = basic.get_position();
                                let moved = [previous.x, previous.y, previous.z].map(f32::to_bits)
                                    != e.position.map(f32::to_bits);
                                let mut current = basic.native_base_transform();
                                let mut publish = |next: Matrix4| {
                                    if adopted || next.elements.map(|row| row.map(f32::to_bits))
                                        != current.elements.map(|row| row.map(f32::to_bits))
                                    {
                                        observe(PresentationDrawableMutation::TransformInstalled {
                                            source: &e,
                                            transform: next,
                                        });
                                    }
                                    current = next;
                                };
                                if moved || adopted {
                                    basic.set_position(Vector3::new(e.position[0], e.position[1], e.position[2]));
                                    publish(basic.native_base_transform());
                                }
                                basic.set_base_transform(Matrix4::rotation_y(e.orientation));
                                publish(basic.native_base_transform());
                                Self::for_each_owned_terrain_draw_mutation(
                                    basic,
                                    &e,
                                    &mut observe,
                                );
                                basic.admit_receiving_time_of_day(receiving_tod);
                                // retains_binding already verified the exact admitted definition.
                                if !visual_template_name.is_empty()
                                    && basic.get_template_name() != Some(visual_template_name)
                                {
                                    basic.set_template_name_with_receiving(
                                        Some(visual_template_name.to_owned()),
                                        match &e.module_admission {
                                            PresentationModuleAdmission::Authored(template) => {
                                                Some(template.clone())
                                            }
                                            PresentationModuleAdmission::Compatibility => None,
                                        },
                                    );
                                }
                                if e.selected && !basic.is_selected() {
                                    basic.flash_as_selected(None);
                                    for &id in &e.garrisoned_ids {
                                        if id != 0 && !self.host_contained_flash_queue.contains(&id)
                                        {
                                            self.host_contained_flash_queue.push(id);
                                        }
                                    }
                                }
                                // ConditionsMarked stays unconditional: cold-asset
                                // condition installs retry through re-marking, and the
                                // receiver already fast-paths settled same-bit marks.
                                Self::stamp_presentation_object_residual(basic, &e, true);
                                observe(PresentationDrawableMutation::ConditionsMarked {
                                    source: &e,
                                    bits: basic.get_model_condition_flags().low_bits(),
                                });
                            }
                            updated = updated.saturating_add(1);
                            continue;
                        }
                    }
                }
            }

            if needs_science_check && Self::fresh_drawable_requires_science(&e, policy) {
                return Err(GameClientError::InvalidOperation(
                    "authored science Drawable requires its receiving local-player observation"
                        .into(),
                ));
            }
            live_bindings.insert((e.host_epoch, e.object_id));

            let mut inherited_material_opacity = None;
            if let Some(drawable_id) = existing_drawable_id {
                // C++ Drawable::imitateStealthLook copies the second pass
                // across an ordinary visual replacement of the same Object.
                // A different host epoch is a new world and inherits nothing.
                if same_owner {
                    inherited_material_opacity = self
                        .drawables
                        .drawable_map
                        .get(&drawable_id)
                        .filter(|drawable| drawable.get_object_id() == Some(e.object_id))
                        .and_then(|drawable| drawable.as_any().downcast_ref::<BasicDrawable>())
                        .map(BasicDrawable::material_pass_opacity);
                }
                // The successor is created only after complete destruction of
                // the installed Client Drawable.
                self.destroy_presentation_drawable_observed(
                    drawable_id,
                    e.host_epoch,
                    e.object_id,
                    &mut observe,
                )?;
                if self
                    .drawables
                    .drawable_object_map
                    .get(&e.object_id)
                    .copied()
                    == Some(drawable_id)
                {
                    self.drawables.drawable_object_map.remove(&e.object_id);
                }
                self.drawables
                    .presentation_direct_drawable_bindings
                    .remove(&drawable_id);
            }

            self.borrow_native_drawable_owner().admit_fresh_drawable(
                &e,
                sync_ms,
                content.as_deref_mut(),
                policy,
                semantic_lifetime,
                NativeConstructorAmbientPolicy::PresentationStartup,
                inherited_material_opacity,
                &mut NativeParticleRetirementService,
                &mut |event| {
                    observe(event);
                    Ok(())
                },
            )?;
            if e.selected {
                if let Some(drawable_id) = self.get_drawable_for_object(e.object_id) {
                    if let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) {
                        use crate::drawable::drawable::DrawableExt;
                        if let Some(basic) = drawable.downcast_mut::<BasicDrawable>() {
                            basic.flash_as_selected(None);
                        }
                    }
                }
                self.queue_host_contained_flash_object_ids(e.garrisoned_ids.iter().copied());
            }
            created = created.saturating_add(1);
        }

        let stale: Vec<(DrawableId, PresentationDirectDrawableBindingKey)> = self
            .drawables
            .presentation_direct_drawable_bindings
            .iter()
            .filter_map(|(&drawable_id, binding)| {
                let binding_key = binding.binding_key;
                if binding.semantic_lifetime
                    || live_bindings.contains(&(binding_key.host_epoch, binding_key.object_id))
                {
                    None
                } else {
                    Some((drawable_id, binding_key))
                }
            })
            .collect();
        let pruned = self.destroy_presentation_bindings(stale, &mut observe)?;
        // Draw-module binding may have published a dynamic-light override
        // before this sync created the receiving Drawable. Apply the exact
        // bound world's persistent states after admission, preserving the C++
        // constructor-time property before any subsequent render.
        self.apply_receives_dynamic_light_states();

        Ok((created, updated, pruned))
    }

    /// Hand off the old ModelDraw's terrain handles at physical Client removal,
    /// before the renderer constructs a replacement for the same Object.
    fn destroy_presentation_drawable_observed(
        &mut self,
        drawable_id: DrawableId,
        host_epoch: u64,
        object_id: u32,
        observe: &mut impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<()> {
        let terrain_tracks = self
            .drawables
            .drawable_map
            .get_mut(&drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
            .map_or_else(Vec::new, BasicDrawable::receiving_track_bindings);
        let result = self.destroy_drawable(drawable_id);
        // Preflight failures keep the previous owner. If teardown reports a
        // later error after removal, its receiver still has to retire.
        if !self.drawables.drawable_map.contains_key(&drawable_id) {
            observe(PresentationDrawableMutation::Destroyed {
                host_epoch,
                object_id,
                terrain_tracks: &terrain_tracks,
            });
        }
        result
    }

    /// Destroy presentation-direct Drawables and their bindings, reporting
    /// each to the native observers as the sync's prune does.
    fn destroy_presentation_bindings(
        &mut self,
        stale: Vec<(DrawableId, PresentationDirectDrawableBindingKey)>,
        observe: &mut impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<usize> {
        let mut pruned = 0usize;
        for (drawable_id, binding_key) in stale {
            self.destroy_presentation_drawable_observed(
                drawable_id,
                binding_key.host_epoch,
                binding_key.object_id,
                observe,
            )?;
            if self
                .drawables
                .drawable_object_map
                .get(&binding_key.object_id)
                .copied()
                == Some(drawable_id)
            {
                self.drawables
                    .drawable_object_map
                    .remove(&binding_key.object_id);
            }
            self.drawables
                .presentation_direct_drawable_bindings
                .remove(&drawable_id);
            pruned = pruned.saturating_add(1);
        }
        Ok(pruned)
    }

    /// C++ destroys an Object's Drawable when the Object is destroyed
    /// (GameLogic::sendObjectDestroyed -> GameClient::destroyDrawable,
    /// GameLogic.cpp:4134-4151, GameClient.cpp:799-805), so no Draw walks a
    /// Drawable whose owner is gone. A Draw that runs between presentation
    /// syncs (the shell map steps logic between renders) first retires the
    /// direct Drawables of `host_epoch` whose owner `owner_alive` rejects,
    /// exactly as the next sync's prune would. Semantic-lifetime Drawables
    /// outlive their Object in C++ and are kept.
    pub fn destroy_presentation_drawables_of_dead_owners(
        &mut self,
        host_epoch: u64,
        owner_alive: impl Fn(ObjectID) -> bool,
        mut observe: impl FnMut(PresentationDrawableMutation<'_>),
    ) -> GameClientResult<usize> {
        let stale: Vec<(DrawableId, PresentationDirectDrawableBindingKey)> = self
            .drawables
            .presentation_direct_drawable_bindings
            .iter()
            .filter(|(_, binding)| {
                !binding.semantic_lifetime
                    && binding.binding_key.host_epoch == host_epoch
                    && !owner_alive(binding.binding_key.object_id)
            })
            .map(|(&drawable_id, binding)| (drawable_id, binding.binding_key))
            .collect();
        self.destroy_presentation_bindings(stale, &mut observe)
    }

    fn presentation_visual_template_name(e: &PresentationDrawableSync) -> &str {
        if e.visual_template_name.is_empty() {
            &e.template_name
        } else {
            &e.visual_template_name
        }
    }

    fn alloc_presentation_direct_binding_generation(&mut self) -> u64 {
        self.drawables.alloc_binding_generation()
    }

    fn stamp_presentation_object_residual(
        drawable: &mut BasicDrawable,
        e: &PresentationDrawableSync,
        advance_specialized: bool,
    ) {
        use game_engine::common::bit_flags::ModelConditionFlags;
        use generals_sim::object::BodyDamageType;

        // Main's authored receiving entry carries its session TOD. Core-only
        // compatibility Drawables retain the original ambient client NIGHT.
        // SNOW remains client-owned until its separate producer migration.
        let receiving = e.module_admission.authored_template().is_some();
        let mut mask = !(1u128 << ModelConditionFlags::SNOW);
        if !receiving {
            mask &= !(1u128 << ModelConditionFlags::NIGHT);
        }
        drawable.assign_model_condition_bits(mask, e.model_condition_bits);

        let body = match e.body_damage_state {
            1 => BodyDamageType::Damaged,
            2 => BodyDamageType::ReallyDamaged,
            3 => BodyDamageType::Rubble,
            _ => BodyDamageType::Pristine,
        };
        drawable.react_to_body_damage_state_change(body);

        // Wave 965: host residual cache for kind/stealth/color/health without dual-world.
        let r = (e.team_color[0].clamp(0.0, 1.0) * 255.0) as u8;
        let g = (e.team_color[1].clamp(0.0, 1.0) * 255.0) as u8;
        let b = (e.team_color[2].clamp(0.0, 1.0) * 255.0) as u8;
        let health_pct = if e.health_max > 0.0 {
            (e.health_current / e.health_max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        drawable.set_presentation_host_residual(
            std::sync::Arc::clone(&e.kind_names),
            Some((r, g, b)),
            e.effectively_stealthed,
            e.scene_hidden_by_stealth,
            health_pct,
            e.selected,
            e.veterancy_level,
            e.under_construction,
            e.construction_percent,
            e.ammo_pip_total,
            e.ammo_pip_full,
            e.occupant_count,
            e.max_garrison,
            e.disabled,
            e.is_carbomb,
            e.bomb_type,
            e.bomb_timer_seconds,
            e.weapon_bonus_enthusiastic,
            e.orientation,
            e.show_healing,
            e.healing_icon_type,
            e.garrisoned_ids.clone(),
            e.emoticon_name.clone(),
            e.emoticon_frames_left,
            e.formation_id,
            e.caption.clone(),
        );
        drawable.set_presentation_health_box(e.health_box_width, e.health_box_z_offset);
        // Wave 1115: sold residual after host overlay stamp (C++ OBJECT_STATUS_SOLD).
        drawable.set_presentation_sold(e.sold);
        // Factory birth binds modules; ClientUpdate belongs to the later
        // presentation update, not sendObjectCreated/friend_bindToObject.
        if advance_specialized {
            Self::tick_presentation_specialized_draw_modules(drawable, e);
        }
        let visual = if e.visual_template_name.is_empty() {
            e.template_name.as_str()
        } else {
            e.visual_template_name.as_str()
        };
        if e.module_admission.authored_template().is_none() {
            if let Some(data) = leftover_science_model_data(visual) {
                if tick_live_host_science_model_hide(visual, Some(&data)) {
                    drawable.set_drawable_hidden(true);
                }
            }
        }
        // Authored science gates its actual typed module at doDrawModule, not
        // this whole Drawable or an unbound temporary compatibility module.
    }
}
