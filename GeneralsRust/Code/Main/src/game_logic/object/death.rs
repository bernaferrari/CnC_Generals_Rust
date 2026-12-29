use generals_game_domain::math::PortableMath as _;
use super::*;

/// A script can override fall direction without moving the initial burst.
#[derive(Default)]
pub(in crate::game_logic) struct ToppleImpact {
    pub attacker_pos: Option<(f32, f32)>,
    pub override_direction: Option<(f32, f32)>,
    pub delay: u32,
    pub burst_location: Option<glam::Vec3>,
}

impl Object {
    /// Bounded adapters cannot execute world callbacks. Complete only local
    /// Die slots and leave the world latch untouched; shared slot receipts
    /// prevent a later installed onDie from replaying delivered effects.
    pub(in crate::game_logic) fn complete_standalone_die_with_body_fx(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        use crate::game_logic::native_die_definition::NativeDieKind;
        let Some(declarations) = self.thing.template.modules.native_die_declarations.clone() else {
            body_fx(self, BodyStateFx::FxListDie, source);
            self.fire_create_object_die();
            // Physics performs the source-aware CrushDie callback once after
            // its attemptDamage. Full-world onDie handles authored Crush slots.

            return;
        };
        for declaration in declarations.iter() {
            if self
                .life.native_die_runtime
                .completed
                .contains(&declaration.source_index)
                || !declaration.allows(self, self.status.death.kind)
            {
                continue;
            }
            match &declaration.kind {
                NativeDieKind::Fx(fx) => {
                    self.life.native_die_runtime
                        .completed
                        .insert(declaration.source_index);
                    body_fx(self, BodyStateFx::FxListDieSlot(fx.configuration()), source);
                }
                NativeDieKind::Create {
                    config: Some(config),
                } if self.life.native_die_runtime.pending_create.is_none() => {
                    self.life.demise.create_object_die = Some(Box::new(config.standalone_configuration()));
                    self.fire_create_object_die();
                    self.life.native_die_runtime.pending_create = Some(declaration.source_index);
                }
                _ => {}
            }
        }
    }

    /// C++ StructureCollapseUpdate::onDie / beginStructureCollapse.
    pub fn begin_structure_collapse(
        &mut self,
        current_frame: u32,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
        rng: &game_engine::common::random_value::SessionRandom,
    ) -> bool {
        let Some((started, _detached_retirement)) =
            self.prepare_structure_collapse(current_frame, rng)
        else {
            return false;
        };
        if !started {
            return true;
        }
        self.dispatch_pending_collapse_fx_with(&mut Self::standalone_object_fx);
        true
    }
    pub(in crate::game_logic) fn prepare_structure_collapse(
        &mut self,
        current_frame: u32,
        rng: &game_engine::common::random_value::SessionRandom,
    ) -> Option<(
        bool,
        crate::game_logic::host_bone_fx_damage::BoneParticleRetirement,
    )> {
        if !self.is_kind_of(crate::game_logic::KindOf::Structure) {
            return None;
        }
        if !self.thing.template.destruction.authored_structure_collapse {
            return None;
        }
        if self
            .display.collapse.structure_collapse_data
            .as_ref()
            .map(|d| !d.is_standing())
            .unwrap_or(false)
        {
            return Some((
                false,
                crate::game_logic::host_bone_fx_damage::BoneParticleRetirement::empty(),
            ));
        }
        // StructureCollapseUpdate.cpp:228 deliberately reads the immutable
        // template geometry, not health, selection radius, or the object's
        // mutable geometry stamp.
        let template = &self.thing.template;
        let mut data = crate::game_logic::host_structure_collapse::HostStructureCollapseData {
            building_height: template.geometry.geometry_info.max_height_above_position(),
            ..Default::default()
        };
        let ini = template
            .draw.receiving_client_template
            .as_ref()
            .and_then(|receiving| {
                crate::game_logic::host_structure_collapse::receiving_collapse_ini(
                    receiving,
                    template.modules.receiving_object_definition.as_deref(),
                )
            })
            .or_else(|| {
                template.modules.receiving_object_definition.as_deref().and_then(
                    crate::game_logic::host_structure_collapse::collapse_ini_from_definition,
                )
            });
        if let Some(ini) = ini {
            data.bind_ini(&ini);
        }
        // C++ onDie marks AI dead and deselects before beginStructureCollapse
        // starts the collapse phase and emits its initial FX.
        self.mark_ai_dead();
        self.status.selected = false;
        // StructureCollapseUpdate.cpp:116 consumes one inclusive GameLogic
        // draw before SCPHASE_INITIAL, even when min == max.
        let collapse_delay = rng.next_int(
            data.min_collapse_delay as i32,
            data.max_collapse_delay as i32,
        ) as u32;
        data.begin(current_frame, collapse_delay, rng);
        self.display.collapse.structure_collapse_data = Some(Box::new(data));
        let retired = self
            .condition.damage.bone_fx_damage
            .as_mut()
            .map(|bfx| {
                let ids = bfx.take_running_particle_systems();
                bfx.stop_all_bone_fx();
                ids
            })
            .unwrap_or_else(crate::game_logic::host_bone_fx_damage::BoneParticleRetirement::empty);
        Some((true, retired))
    }

    /// C++ StructureCollapseUpdate::update. Animation completion does not request deletion.
    pub fn tick_structure_collapse(
        &mut self,
        current_frame: u32,
        rng: &game_engine::common::random_value::SessionRandom,
    ) -> bool {
        self.tick_structure_collapse_with_fx(current_frame, &mut Self::standalone_object_fx, rng)
    }

    pub(in crate::game_logic) fn tick_structure_collapse_with_fx(
        &mut self,
        current_frame: u32,
        fx: &mut dyn FnMut(&str, &Object, bool),
        rng: &game_engine::common::random_value::SessionRandom,
    ) -> bool {
        let gravity = self.gravity_per_tick_squared();
        let Some(sc) = self.display.collapse.structure_collapse_data.as_mut() else {
            return false;
        };
        let done = sc.tick(current_frame, rng, gravity);
        self.dispatch_pending_collapse_fx_with(fx);
        if !done {
            return false;
        }
        // C++ StructureCollapseUpdate.cpp:229-247 completion: the drawable
        // clears RUBBLE and sets POST_COLLAPSE so the sunken really-damaged
        // mesh is replaced by the authored flattened post-collapse model.
        // Bone-FX retirement, the transform-notification orientation rewrite
        // and body-particle refresh belong to the owning world; deletion
        // remains with the authored Die modules.
        self.model_condition_bits &=
            !(1u128 << crate::game_logic::host_enum_table_residual::rubble_model_bit());
        self.model_condition_bits |=
            1u128 << crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
        true
    }

    /// Drain INITIAL/BURST/DELAY/FINAL when a dual-peel owns sink motion.
    pub fn poll_structure_collapse_phase_fx(
        &mut self,
        current_frame: u32,
        rng: &game_engine::common::random_value::SessionRandom,
    ) {
        self.poll_structure_collapse_phase_with_fx(
            current_frame,
            &mut Self::standalone_object_fx,
            rng,
        )
    }

    pub(in crate::game_logic) fn poll_structure_collapse_phase_with_fx(
        &mut self,
        current_frame: u32,
        fx: &mut dyn FnMut(&str, &Object, bool),
        rng: &game_engine::common::random_value::SessionRandom,
    ) {
        let Some(sc) = self.display.collapse.structure_collapse_data.as_mut() else {
            return;
        };
        sc.poll_phase_fx(current_frame, rng);
        self.dispatch_pending_collapse_fx_with(fx);
    }

    /// C++ `doPhaseStuff` → `FXList::doFXPos` at the building position.
    pub(in crate::game_logic) fn dispatch_pending_collapse_fx_with(
        &mut self,
        dispatch: &mut dyn FnMut(&str, &Object, bool),
    ) {
        let Some(sc) = self.display.collapse.structure_collapse_data.as_mut() else {
            return;
        };
        for fx in sc.take_pending_phase_fx() {
            if !fx.is_empty() && !fx.eq_ignore_ascii_case("None") {
                dispatch(&fx, self, false);
            }
        }
    }

    /// Presentation vertical offset from structure collapse.
    pub fn presentation_collapse_height_offset(&self) -> f32 {
        self.display.collapse.structure_collapse_data
            .as_ref()
            .map(|d| {
                // C++ StructureCollapseUpdate.cpp:243-246 resets the instance
                // translation to zero at completion: the flattened POST_COLLAPSE
                // rubble mesh sits at ground level instead of staying sunk with
                // the collapsed tower. The machine's serialized current_height
                // remains clamped; only the presentation translation resets.
                if matches!(
                    d.state,
                    crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
                ) {
                    0.0
                } else {
                    d.collapse_height_offset()
                }
            })
            .unwrap_or(0.0)
    }

    pub(crate) fn broken_side(&self) -> Option<[f32; 2]> {
        crate::game_logic::physical_consequences::weakened_side(&self.condition.damage.section_damage)
    }

    /// Render-only collapse tilt as a ground vector: direction times radians.
    pub fn presentation_collapse_lean(&self) -> [f32; 2] {
        if self.is_alive()
            && self.is_kind_of(crate::game_logic::KindOf::Structure)
            && let Some([x, z]) = self.broken_side()
        {
            // Failure starts while the building still stands. Repairs
            // reduce the visible sag without changing its combat profile.
            let damage = 1. - self.active_body_ledger.health.current / self.active_body_ledger.health.maximum.max(1.);
            let lean = ((damage - 0.35) / 0.65).clamp(0., 1.).powi(2) * 0.105;
            // The slab it stands on tips with it. A tower may visibly lean, but
            // the yard of a wide building must not dive into the ground.
            let lean = lean.min(0.4 / self.geometry_info().bounding_circle_radius().max(1.));
            return [x * lean, z * lean];
        }
        self.display.collapse.structure_collapse_data
            .as_ref()
            .and_then(|d| {
                let [x, z] = d.fall_dir.or_else(|| self.broken_side())?;
                let lean = d.lean_radians();
                Some([x * lean, z * lean])
            })
            .unwrap_or([0.0, 0.0])
    }

    pub fn presentation_collapse_shudder(&self) -> (f32, f32) {
        self.display.collapse.structure_collapse_data
            .as_ref()
            .map(|d| {
                let (x, z) = d.slump_offset();
                (d.shudder_x + x, d.shudder_z + z)
            })
            .unwrap_or((0.0, 0.0))
    }

    /// C++ StructureToppleUpdate::onDie / beginStructureTopple.
    /// Call when a structure reaches lethal damage instead of instant destroy.
    /// Returns true if structure topple was started (caller should not destroy yet).
    #[cfg(test)]
    pub fn begin_structure_topple(
        &mut self,
        current_frame: u32,
        attacker_pos: Option<(f32, f32)>,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> bool {
        let prepared = self.prepare_structure_topple_with_direction(
            current_frame,
            ToppleImpact {
                attacker_pos,
                ..Default::default()
            },
            None,
            client_random,
        );
        if prepared {
            self.dispatch_pending_structure_topple_fx();
            if let Some(st) = self.display.collapse.structure_topple_data.as_mut() {
                st.finish_start_fx_dispatch(current_frame, client_random);
            }
        }
        prepared
    }

    pub(crate) fn prepare_structure_topple_with_direction(
        &mut self,
        current_frame: u32,
        impact: ToppleImpact,
        weapon_catalog: Option<&generals_sim::weapon::WeaponCatalog>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> bool {
        let ToppleImpact {
            attacker_pos,
            override_direction,
            delay,
            burst_location,
        } = impact;
        if !self.is_kind_of(crate::game_logic::KindOf::Structure) {
            return false;
        }
        if !self.thing.template.destruction.authored_structure_topple {
            return false;
        }
        if self
            .display.collapse.structure_topple_data
            .as_ref()
            .map(|d| !d.is_standing())
            .unwrap_or(false)
        {
            return true; // already toppling
        }
        if !self.structure_topple_die_is_applicable() {
            return false;
        }
        let pos = self.get_position();
        let (mut dx, mut dz) = match attacker_pos {
            Some((ax, az)) => (pos.x - ax, pos.z - az),
            None => (1.0, 0.0),
        };
        // CPP applies the named override when death begins, never when the
        // script records it. The driving owner supplies this canonical value.
        if let Some((sx, sy)) = override_direction
            && sx * sx + sy * sy > 1e-12
        {
            dx = sx;
            dz = sy;
        }
        let mut data = crate::game_logic::host_structure_topple::HostStructureToppleData::default();
        let geom = self.geometry_info();
        data.bind_geometry(
            geom.max_height_above_position(),
            geom.major_radius,
            geom.minor_radius,
            self.get_orientation(),
        );
        data.bind_world_pos(pos.x, pos.y, pos.z);
        let definition = self.thing.template.destruction.structure_topple_definition.clone();
        let default_definition =
            crate::game_logic::host_structure_topple::definition::StructureToppleDefinition::default();
        let definition = match &definition {
            Some(Ok(definition)) => definition.as_ref(),
            Some(Err(_)) => return false,
            None => &default_definition,
        };
        let (damage, radius) =
            generals_sim::structure_topple::resolve_crushing_weapon(
                weapon_catalog,
                &definition.fx.weapon,
            );
        data.bind_crushing_weapon(&definition.fx.weapon, damage, radius);
        data.crushing_fx = definition.fx.fx.clone();
        data.bind_topple_fx(&definition.fx);
        data.structural_decay = definition.decay;
        // Original onDie marks AI dead and deselects BEFORE Start FX.
        self.mark_ai_dead();
        self.status.selected = false;
        data.begin(current_frame, dx, dz, delay, client_random);
        data.structural_integrity = definition.integrity;
        if let Some(location) = burst_location {
            data.delay_burst_x = location.x;
            data.delay_burst_y = location.y;
            data.delay_burst_z = location.z;
        }
        self.display.collapse.structure_topple_data = Some(Box::new(data));
        // ActiveBody has already committed lethal HP/dead state before onDie.
        // The independently scheduled structure update must not revive that body.
        true
    }

    /// Install the fallback HeightDie state for a detached template.
    pub fn ensure_height_die(&mut self, current_frame: u32) {
        self.ensure_height_die_with_ini(current_frame, self.legacy_height_die_ini());
    }

    #[inline]
    pub(in crate::game_logic) fn legacy_height_die_ini(
        &self,
    ) -> Option<crate::game_logic::host_height_die::HeightDieIni> {
        (self.life.demise.height_die.is_some()
            || (self.life.native_lifecycle.is_none()
                && self.thing.template.modules.native_lifecycle_definitions.is_none()))
        .then(|| {
            self.thing
                .template
                .legacy_traits_for_name(&self.identity.template_name)
                .map_or_else(
                    || {
                        crate::game_logic::host_height_die::height_die_ini_for_template(
                            &self.identity.template_name,
                        )
                    },
                    |traits| traits.height_die,
                )
        })
        .flatten()
    }

    fn ensure_height_die_with_ini(
        &mut self,
        current_frame: u32,
        ini: Option<crate::game_logic::host_height_die::HeightDieIni>,
    ) {
        if self.life.native_lifecycle.is_some()
            || self.thing.template.modules.native_lifecycle_definitions.is_some()
            || self.life.demise.height_die.is_some()
        {
            return;
        }
        if let Some(ini) = ini {
            let delay = (ini.initial_delay_ms as f32 * 30.0 / 1000.0).round() as u32;
            self.life.demise.height_die = Some(
                crate::game_logic::host_height_die::HostHeightDieData::with_target(
                    ini.target_height,
                    ini.only_when_descending,
                    current_frame.saturating_add(delay),
                ),
            );
        }
    }

    /// C++ HeightDieUpdate residual. True when should die from altitude.
    /// C++ FuelAir gas SlowDeathBehavior residual install.
    pub fn ensure_fuel_air_gas_slow_death(&mut self, current_frame: u32) {
        if self.life.demise.fuel_air_gas_slow_death.is_some() {
            return;
        }
        if let Some(data) =
            crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasSlowDeathData::for_template(
                &self.identity.template_name,
                current_frame,
            )
        {
            self.life.demise.fuel_air_gas_slow_death = Some(data);
            // Retail HeightDie TargetHeight 15 on gas.
            if self.life.demise.height_die.is_none() && self.thing.template.modules.native_lifecycle_definitions.is_none() {
                self.life.demise.height_die = Some(
                    crate::game_logic::host_height_die::HostHeightDieData::with_target(
                        crate::game_logic::host_fuel_air_gas_slow_death::FUEL_AIR_GAS_HEIGHT_DIE,
                        false,
                        current_frame,
                    ),
                );
            }
        }
    }

    pub fn tick_height_die(&mut self, current_frame: u32, terrain_height: f32) -> bool {
        if !self.height_die_due(current_frame, terrain_height, self.legacy_height_die_ini()) {
            return false;
        }
        self.finish_height_die(current_frame);
        true
    }

    pub(in crate::game_logic) fn height_die_due(
        &mut self,
        current_frame: u32,
        terrain_height: f32,
        ini: Option<crate::game_logic::host_height_die::HeightDieIni>,
    ) -> bool {
        if self.life.native_lifecycle.is_some() {
            return false;
        }
        self.ensure_height_die_with_ini(current_frame, ini);
        let pos = self.get_position();
        let hat = pos.y - terrain_height;
        let contained = self.transit.contained_by.is_some();
        let Some(hd) = self.life.demise.height_die.as_mut() else {
            return false;
        };
        hd.tick(current_frame, hat, contained)
    }

    pub(in crate::game_logic) fn finish_height_die(&mut self, current_frame: u32) {
        self.active_body_ledger.health.current = 0.0;
        self.status.destroyed = true;
        self.refresh_model_condition_bits_with_source(None, current_frame);
    }

    /// C++ DieModule admission for one authored die class. Native declarations
    /// are authoritative when bound; the raw receiving definition is the legacy
    /// fallback source and uses the same DeathTypes/VeterancyLevels/
    /// ExemptStatus/RequiredStatus parser. Template names never participate.
    pub(crate) fn authored_die_module_is_applicable(
        &self,
        class_name: &str,
        kind_matches: impl Fn(&crate::game_logic::native_die_definition::NativeDieKind) -> bool,
    ) -> bool {
        let death_type = self.status.death.kind;
        if let Some(declarations) = self.thing.template.modules.native_die_declarations.as_deref() {
            return declarations.iter().any(|declaration| {
                kind_matches(&declaration.kind) && declaration.allows(self, death_type)
            });
        }
        let Some(definition) = self.thing.template.modules.receiving_object_definition.as_deref() else {
            return false;
        };
        let veterancy = self.veterancy.experience.level;
        let status_bits = self.object_status_mask_for_queries();
        definition
            .behavior_modules
            .iter()
            .filter(|module| module.class_name.eq_ignore_ascii_case(class_name))
            .any(|module| {
                let attrs: Vec<_> = module
                    .attributes
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect();
                crate::game_logic::host_fx_list_die::fx_list_die_from_behavior_attrs(&attrs)
                    .leftover_die_mux_allows(death_type, veterancy, status_bits)
            })
    }

    /// C++ KeepObjectDie: leave rubble instead of DestroyDie remove.
    pub fn begin_keep_object_die(
        &mut self,
        current_frame: u32,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        if !self.authored_die_module_is_applicable("KeepObjectDie", |kind| {
            matches!(
                kind,
                crate::game_logic::native_die_definition::NativeDieKind::Keep
            )
        }) {
            return false;
        }
        if self.status.death.keep_as_rubble {
            return true;
        }
        let mut data = crate::game_logic::host_keep_object_die::HostKeepObjectDieData::default();
        data.mark_rubble(current_frame);
        self.life.death_effects.keep_object_die = Some(data);
        if self.active_body_ledger.health.current > 0.0 {
            self.internal_change_health(-self.active_body_ledger.health.current);
        }
        self.status.effectively_dead = true;
        self.status.death.keep_as_rubble = true;
        // C++ ActiveBody::setCorrectDamageState rubble: collapse Z +
        // OBJECT_STATUS_NO_COLLISIONS (ActiveBody.cpp:190-208).
        self.apply_structure_rubble_collision_effects();
        // Not destroyed: remains in world. Unselectable rubble husk.
        self.status.destroyed = false;
        self.status.selected = false;
        self.targeting.target = None;
        self.refresh_model_condition_bits();
        true
    }

    /// C++ `ActiveBody::setCorrectDamageState` structure-rubble side effects.
    pub fn apply_structure_rubble_collision_effects(&mut self) {
        if !self.is_kind_of(crate::game_logic::KindOf::Structure) {
            return;
        }
        let rubble_h = if self.thing.template.destruction.structure_rubble_height > 0 {
            self.thing.template.destruction.structure_rubble_height as f32
        } else {
            self.motion.physics.physics_rules.default_structure_rubble_height
        };
        // Object::setGeometryInfoZ changes the canonical live shape and cached
        // bounds but deliberately does not unregister/re-dirty PartitionData.
        self.set_geometry_info_z(rubble_h);
        self.set_status_no_collisions(true);
    }

    /// C++ SlowDeathBehavior::beginSlowDeath.
    /// Returns true if slow death started (caller should defer destroy).
    /// Starts only when Object INI authors `SlowDeathBehavior`.
    pub(in crate::game_logic) fn begin_slow_death(
        &mut self,
        current_frame: u32,
        input: Option<crate::game_logic::object::OnDieInput>,
        rng: &game_engine::common::random_value::SessionRandom,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        // C++ SlowDeathBehavior.cpp:163-164: Int(dealt - clipped) / maxHealth.
        let overkill_fraction =
            input.map_or(0.0, |input| input.overkill_fraction(self.active_body_ledger.health.maximum));
        let template = &self.thing.template;
        let ini = if let Some(definition) = template.modules.receiving_object_definition.as_deref() {
            crate::game_logic::host_slow_death::slow_death_ini_for_definition(definition)
        } else {
            template.destruction.authored_slow_death.as_ref().and_then(|modules| {
                crate::game_logic::host_slow_death::select_slow_death_ini(
                    modules,
                    self.status.death.kind,
                    self.veterancy.experience.level,
                    self.object_status_mask_for_queries(),
                    overkill_fraction,
                    |lo, hi| rng.next_int(lo, hi),
                )
            })
        };
        let Some(ini) = ini else {
            return self
                .life.slow_death
                .as_ref()
                .map(|s| s.is_active())
                .unwrap_or(false);
        };
        self.begin_slow_death_with_deadlines_and_rng(current_frame, &ini, false, None, Some(rng))
    }

    /// C++ SlowDeathBehavior::beginSlowDeath with authored module data.
    pub fn begin_slow_death_from_ini(
        &mut self,
        current_frame: u32,
        ini: &crate::game_logic::host_slow_death::HostSlowDeathIni,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        self.begin_slow_death_from_ini_with_removal(current_frame, ini, false, audio)
    }

    pub(in crate::game_logic) fn begin_slow_death_from_ini_with_removal(
        &mut self,
        current_frame: u32,
        ini: &crate::game_logic::host_slow_death::HostSlowDeathIni,
        deletion_queued: bool,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        self.begin_slow_death_with_deadlines_and_rng(current_frame, ini, deletion_queued, None, None)
    }

    pub(in crate::game_logic) fn begin_slow_death_with_deadlines(
        &mut self,
        current_frame: u32,
        ini: &crate::game_logic::host_slow_death::HostSlowDeathIni,
        deletion_queued: bool,
        deadlines: Option<&crate::game_logic::host_slow_death::SlowDeathDeadlines>,
    ) -> bool {
        self.begin_slow_death_with_deadlines_and_rng(
            current_frame,
            ini,
            deletion_queued,
            deadlines,
            None,
        )
    }

    fn begin_slow_death_with_deadlines_and_rng(
        &mut self,
        current_frame: u32,
        ini: &crate::game_logic::host_slow_death::HostSlowDeathIni,
        deletion_queued: bool,
        deadlines: Option<&crate::game_logic::host_slow_death::SlowDeathDeadlines>,
        rng: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> bool {
        if self
            .life.slow_death
            .as_ref()
            .map(|s| s.is_active() || s.is_done())
            .unwrap_or(false)
        {
            return self
                .life.slow_death
                .as_ref()
                .map(|s| s.is_active())
                .unwrap_or(false);
        }
        if self.ai_death_pending() {
            return false;
        }
        self.mark_ai_dead();
        // Retire the motor without changing the body's momentum or pending impulses.
        if self.motion.locomotor.horizontal_stepped_frame.is_some() || self.thrust_controls_motion() {
            self.motion.locomotor.horizontal_stepped_frame = None;
            self.movement.clear_path();
            self.movement.target_position = None;
        }
        let mut sd = crate::game_logic::host_slow_death::HostSlowDeathData::from_ini_with_deadlines(
            current_frame, ini, deadlines,
        );
        if self.slow_death_hides_shadow(sd.sink_rate_per_frame) {
            self.set_terrain_decal_fade_target(0.0, -0.2);
        }
        if deadlines.is_none() && ini.fling_force > 0.0 {
            if let Some(rng) = rng {
                // C++ SlowDeathBehavior.cpp:171-181, :277: draw angle, pitch, magnitude
                // from GameLogicRandomValueReal.
                sd.apply_fling_force_from_rng(ini, |lo, hi| rng.next_real(lo, hi));
            } else {
                let ang = (self.id.0 as f32) * 0.618_034;
                sd.apply_fling_angle(ang);
            }
        }
        if let Some((fx, fy, fz)) = sd.take_fling_impulse() {
            self.add_velocity(glam::Vec3::new(fx, fy, fz) * generals_sim::time::LOGIC_FRAMES_PER_SECOND);
            // C++ SlowDeathBehavior.cpp:282 setExtraFriction(-3 * SECONDS_PER_LOGICFRAME).
            self.set_extra_friction(-3.0 * (1.0 / 30.0));
            self.motion.physics_motion.allow_to_fall = true;
            self.motion.shock.allow_bounce = true;
        }
        self.apply_slow_death_phase_fx(&mut sd);
        self.life.slow_death = Some(Box::new(sd));
        // CPP SlowDeath retains the dead Body. Its owned timer and Physics
        // continue without healing HP or replaying a damage-state transition.
        // The AI_DEAD state transition is deferred until the next AI update.
        self.status.selected = false;
        if !deletion_queued {
            self.status.destroyed = false;
        }
        true
    }

    /// The timer still owns scheduled death events and removal. The physical
    /// shell and its shadow leave together, even during a long SlowDeath.
    pub(in crate::game_logic) fn retire_death_shell(&mut self) {
        self.set_status_no_collisions(true);
        self.set_drawable_hidden(true);
    }

    /// C++ SlowDeathBehavior::update residual. True when ready to destroyObject.
    pub fn tick_slow_death(&mut self, current_frame: u32) -> bool {
        let Some(sd) = self.life.slow_death.as_mut() else {
            return false;
        };
        let done = sd.tick(current_frame);
        let fx = sd.take_pending_phase_fx();
        if let Some(name) = fx.into_iter().last() {
            self.life.death_effects.pending_death_fx = Some(name);
        }
        if !done {
            return false;
        }
        // CPP SlowDeathBehavior359–381: final phase requests destroyObject.
        // The driving owner admits deletion; the timer does not damage the body.
        true
    }

    fn apply_slow_death_phase_fx(
        &mut self,
        sd: &mut crate::game_logic::host_slow_death::HostSlowDeathData,
    ) {
        if let Some(name) = sd.take_pending_phase_fx().into_iter().last() {
            self.life.death_effects.pending_death_fx = Some(name);
        }
    }

    /// Drain INITIAL/MIDPOINT/FINAL when a dual-peel owns sink motion.
    #[inline]
    pub fn poll_slow_death_phase_fx(&mut self, current_frame: u32) {
        if self.life.native_die_runtime.slow_death.is_some() {
            return;
        }
        let Some(sd) = self.life.slow_death.as_mut() else {
            return;
        };
        sd.poll_phase_fx(current_frame);
        if let Some(name) = sd.take_pending_phase_fx().into_iter().last() {
            self.life.death_effects.pending_death_fx = Some(name);
        }
    }

    /// Feather the final two seconds of a grounded body. Flight pushes the
    /// sink deadline forward, so airborne casualties stay fully opaque.
    pub(crate) fn sinking_body_opacity(&self, frame: u32) -> f32 {
        let Some(timer) = self.life.slow_death.as_ref() else { return 1.0 };
        if timer.sink_rate_per_frame <= 0.0 || frame < timer.sink_at_frame {
            return 1.0;
        }
        let duration = timer.destroy_at_frame.saturating_sub(timer.sink_at_frame).clamp(1, 60);
        let t = (timer.destroy_at_frame.saturating_sub(frame) as f32 / duration as f32).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }

    pub fn presentation_slow_death_sink_offset(&self) -> f32 {
        self.life.slow_death
            .as_ref()
            .map(|s| s.sink_offset)
            .unwrap_or(0.0)
    }

    /// Logic frame the authored lifetime or slow death removes this object,
    /// if one is scheduled. Enhanced sinking wrecks settle before it.
    pub fn presentation_removal_frame(&self) -> Option<u32> {
        use generals_sim::object::slow_death::HostSlowDeathPhase as Phase;
        let native = self.life.native_lifecycle.as_ref().and_then(|l| l.first_lifetime_deadline());
        let fallback = self
            .life.demise.lifetime_update
            .as_ref()
            .filter(|l| l.active)
            .map(|l| l.expire_at_frame);
        let slow = self
            .life.slow_death
            .as_ref()
            .filter(|s| !matches!(s.phase, Phase::Inactive | Phase::Done))
            .map(|s| s.destroy_at_frame);
        [native, fallback, slow].into_iter().flatten().filter(|f| *f != 0).min()
    }

    /// Logic frame an ordinary slow death began, while it is running.
    pub fn presentation_slow_death_began(&self) -> Option<u32> {
        use generals_sim::object::slow_death::HostSlowDeathPhase as Phase;
        self.life.slow_death
            .as_ref()
            .filter(|s| !matches!(s.phase, Phase::Inactive))
            .map(|s| s.begin_frame)
    }

    pub fn ensure_create_object_die(&mut self) {
        // Receiving Object definitions own their Die declarations. The
        // legacy template-name fallback reads the process AssetManager and
        // can attach another session's authored OCL to this Object.
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return;
        }
        if self.life.demise.create_object_die.is_some() {
            return;
        }
        if let Some(cfg) =
            crate::game_logic::host_create_object_die::create_object_die_config_for_template(
                &self.identity.template_name,
            )
        {
            self.life.demise.create_object_die = Some(Box::new(cfg));
        }
    }

    /// Initialize the fallback lifetime using the owning GameLogic's script override.
    pub fn ensure_lifetime_update_with_hulk_override(
        &mut self,
        current_frame: u32,
        hulk_override_frames: i32,
    ) {
        if self.life.native_lifecycle.is_some()
            || self.thing.template.modules.native_lifecycle_definitions.is_some()
            || self.life.demise.lifetime_update.is_some()
        {
            return;
        }
        let range = self
            .thing
            .template
            .legacy_traits_for_name(&self.identity.template_name)
            .map_or_else(
                || lifetime_msec_range_for_template(&self.identity.template_name),
                |traits| traits.lifetime_msec_range,
            );
        if let Some(range) = range {
            let is_hulk = self.identity.template_name.to_ascii_lowercase().contains("hulk");
            let hulk_override =
                (is_hulk && hulk_override_frames >= 0).then_some(hulk_override_frames as u32);
            self.life.demise.lifetime_update = Some(
                generals_sim::object::lifetime::LifetimeTimer::from_msec_range(
                    current_frame, range, hulk_override, |min, max| {
                        // C++ LifetimeUpdate.cpp:61 — one shared logic stream
                        // draw per calcSleepDelay, inclusive [min, max].
                        game_engine::common::random_value::get_game_logic_random_value(min, max)
                    },
                ),
            );
        }
    }

    /// C++ CreateObjectDie::onDie residual — queues spawn templates.
    pub fn fire_create_object_die(&mut self) {
        self.ensure_create_object_die();
        let Some(cod) = self.life.demise.create_object_die.as_mut() else {
            return;
        };
        let transfer = cod.transfer_previous_health;
        if let Some(spawns) = cod.on_die() {
            self.life.death_effects.pending_create_object_die_spawns = spawns;
            if transfer {
                let max_h = self.active_body_ledger.health.maximum.max(self.active_body_ledger.max_health).max(1.0);
                // C++ getPreviousHealth: health before last damage, not current (often 0).
                let prev = if self.active_body_ledger.previous_health > 0.0 {
                    self.active_body_ledger.previous_health
                } else if self.active_body_ledger.health.current > 0.01 {
                    self.active_body_ledger.health.current
                } else {
                    max_h
                };
                self.life.death_effects.create_object_die_transfer_damage = (max_h - prev).max(0.0);
                self.life.death_effects.create_object_die_transfer_subdual = self.active_body_ledger.subdual_damage.max(0.0);
                self.life.death_effects.create_object_die_transfer_source = self.condition.damage.last_damage_source;
            }
        }
    }

    pub fn take_pending_create_object_die_spawns(
        &mut self,
    ) -> (
        Vec<String>,
        f32,
        bool,
        f32,
        Option<crate::game_logic::ObjectId>,
    ) {
        let spawns = std::mem::take(&mut self.life.death_effects.pending_create_object_die_spawns);
        let dmg = self.life.death_effects.create_object_die_transfer_damage;
        self.life.death_effects.create_object_die_transfer_damage = 0.0;
        let subdual = self.life.death_effects.create_object_die_transfer_subdual;
        self.life.death_effects.create_object_die_transfer_subdual = 0.0;
        let source = self.life.death_effects.create_object_die_transfer_source.take();
        let transfer = self
            .life.demise.create_object_die
            .as_ref()
            .map(|c| c.transfer_previous_health)
            .unwrap_or(false);
        (spawns, dmg, transfer, subdual, source)
    }

    /// Tick the fallback lifetime against the receiving session's override.
    pub fn tick_lifetime_update_with_hulk_override(
        &mut self,
        current_frame: u32,
        hulk_override_frames: i32,
    ) -> bool {
        if self.life.native_lifecycle.is_some() {
            return false;
        }
        self.ensure_lifetime_update_with_hulk_override(current_frame, hulk_override_frames);
        self.life.demise.lifetime_update
            .as_mut()
            .is_some_and(|lifetime| lifetime.take_expiration(current_frame))
    }

    pub fn ensure_transition_damage_fx(&mut self) {
        if self.condition.damage.transition_damage_fx.is_some() {
            return;
        }
        let is_structure = self.is_kind_of(crate::game_logic::KindOf::Structure);
        let is_vehicle = self.is_kind_of(crate::game_logic::KindOf::Vehicle);
        if let Some(cfg) =
            crate::game_logic::host_transition_damage_fx::transition_damage_fx_config_for_template(
                self.get_template(),
                is_structure,
                is_vehicle,
            )
        {
            self.condition.damage.transition_damage_fx = Some(Box::new(cfg));
        }
    }

    pub fn ensure_fx_list_die(&mut self) {
        if self.life.demise.fx_list_die.is_some() {
            return;
        }
        self.life.demise.fx_list_die = self
            .thing
            .template
            .modules.receiving_object_definition
            .as_deref()
            .and_then(crate::game_logic::host_fx_list_die::fx_list_die_config_for_definition).map(Box::new);
    }

    pub fn take_pending_transition_damage_fx(
        &mut self,
    ) -> Vec<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent> {
        self.life.death_effects
            .present_mut()
            .map(|effects| std::mem::take(&mut effects.pending_transition_damage_fx))
            .unwrap_or_default()
    }

    pub fn take_pending_death_fx_audio(&mut self) -> (Option<String>, Option<String>) {
        self.life.death_effects.present_mut().map_or((None, None), |effects| {
            (effects.pending_death_fx.take(), effects.pending_death_audio.take())
        })
    }

    pub fn take_pending_death_audio_stop(&mut self) -> bool {
        self.life.death_effects
            .present_mut()
            .is_some_and(|effects| std::mem::take(&mut effects.pending_death_audio_stop))
    }

    pub fn fire_fx_list_die(&mut self) {
        self.ensure_fx_list_die();
        let upgrades: Vec<String> = self.armament.upgrades.applied_upgrades.iter().cloned().collect();
        let death_type = self.status.death.kind;
        // C++ FXListDie::onDie → doFXObj when OrientToObject, else doFXPos.
        let killer = self.condition.damage.last_damage_source.map(|id| id.0);
        let pos = self.get_position();
        let leftover_status = self.object_status_mask_for_queries();
        let Some(fx) = self.life.demise.fx_list_die.as_mut() else {
            return;
        };
        let hits = fx.collect_applicable_mux_hits(
            &upgrades, death_type, self.veterancy.experience.level, leftover_status,
        );
        for (i, hit) in hits.into_iter().enumerate() {
            if !hit.orient_to_object {
                if let Some(name) = hit.death_fx {
                    let _ = crate::game_logic::dispatch_fx_list_at_pos(&name, pos);
                }
                if self.life.death_effects.pending_death_audio.is_none() {
                    self.life.death_effects.pending_death_audio = hit.death_audio;
                }
                continue;
            }
            if i == 0 {
                if self.life.death_effects.pending_death_fx.is_none() {
                    self.life.death_effects.pending_death_fx = hit.death_fx;
                }
                if self.life.death_effects.pending_death_audio.is_none() {
                    self.life.death_effects.pending_death_audio = hit.death_audio;
                }
            } else if let Some(name) = hit.death_fx {
                let _ = crate::game_logic::dispatch_fx_list_at_object(&name, self.id.0, killer);
                if self.life.death_effects.pending_death_audio.is_none() {
                    self.life.death_effects.pending_death_audio = hit.death_audio;
                }
            }
        }
    }

    /// Native FXListDie runs every applicable module inline, including the
    /// first object-oriented module (FXListDie.cpp:51-78). No replay name is
    /// admitted to the end-of-frame presentation drain.
    pub(in crate::game_logic) fn fire_fx_list_die_with_fx(
        &mut self,
        dispatch: &mut dyn FnMut(&str, &Object, bool) -> bool,
    ) {
        self.ensure_fx_list_die();
        let Some(mut fx) = self.life.demise.fx_list_die.take() else {
            return;
        };
        self.fire_fx_list_die_config_with_player_upgrades(&mut fx, &[], dispatch);
        self.life.demise.fx_list_die = Some(fx);
    }

    /// C++ `FXListDie.cpp:49-59`: checks BOTH object upgrades and the controlling
    /// player's completed upgrade mask against `ConflictsWith` / `TriggeredBy`.
    pub(in crate::game_logic) fn fire_fx_list_die_config_with_player_upgrades(
        &mut self,
        fx: &mut crate::game_logic::host_fx_list_die::HostFxListDieData,
        player_upgrades: &[String],
        dispatch: &mut dyn FnMut(&str, &Object, bool) -> bool,
    ) {
        let mut upgrades: Vec<String> = self.armament.upgrades.applied_upgrades.iter().cloned().collect();
        for upg in player_upgrades {
            if !upgrades.iter().any(|existing| existing.eq_ignore_ascii_case(upg)) {
                upgrades.push(upg.clone());
            }
        }
        let hits = fx.collect_applicable_mux_hits(
            &upgrades,
            self.status.death.kind,
            self.veterancy.experience.level,
            self.object_status_mask_for_queries(),
        );
        for hit in hits {
            if let Some(name) = hit.death_fx {
                // FXListDie.cpp invokes the authored list once at this point.
                // An absent receiving list does not authorize another catalog
                // to synthesize a replacement sound.
                let _ = dispatch(&name, self, hit.orient_to_object);
            }
            if self.life.death_effects.pending_death_audio.is_none() {
                self.life.death_effects.pending_death_audio = hit.death_audio;
            }
        }
    }

    pub fn ensure_crush_die(&mut self) {
        if self.life.demise.crush_die.is_some() {
            return;
        }
        if let Some(cfg) =
            crate::game_logic::host_crush_die::crush_die_config_for_template(&self.identity.template_name)
        {
            self.life.demise.crush_die = Some(Box::new(cfg));
        }
    }

    /// C++ CrushDie::onDie — location check, body flags, model bits, sound.
    pub fn fire_crush_die(&mut self) {
        self.fire_crush_die_from_crusher(None);
    }

    /// `crusher_xz` is the dealer host XZ (C++ `damageDealer` position).
    /// Missing dealer defaults to `TOTAL_CRUSH` when neither end is stamped.
    pub fn fire_crush_die_from_crusher(&mut self, crusher_xz: Option<(f32, f32)>) {
        if !matches!(
            self.status.death.kind,
            crate::game_logic::host_usa_pilot::HostDeathType::Crushed
        ) {
            return;
        }
        self.apply_crush_die_from_crusher(crusher_xz);
    }

    /// CPP CrushDie142 checks incoming DAMAGE_CRUSH independently of DeathType.
    pub(crate) fn fire_crush_die_from_input(
        &mut self,
        damage_type: crate::game_logic::combat::DamageType,
        crusher_xz: Option<(f32, f32)>,
    ) {
        if damage_type == crate::game_logic::combat::DamageType::Crush {
            self.apply_crush_die_from_crusher(crusher_xz);
        }
    }

    fn apply_crush_die_from_crusher(&mut self, crusher_xz: Option<(f32, f32)>) {
        self.ensure_crush_die();
        let kind = if let Some(crusher_xz) = crusher_xz {
            let victim = self.get_position();
            let geom = self.geometry_info();
            let major = if geom.authored {
                geom.major_radius
            } else {
                self.display.selection_radius.max(1.0)
            };
            match crate::game_logic::host_crush_die::crush_location_check(
                crusher_xz,
                (victim.x, victim.z),
                self.unit_direction_xz(),
                major,
                self.active_body_ledger.front_crushed,
                self.active_body_ledger.back_crushed,
            ) {
                Some(kind) => kind,
                None => return,
            }
        } else {
            // CrushDie.cpp:148-151: an unresolved damage dealer is always
            // TOTAL_CRUSH, even when one end was already stamped crushed.
            crate::game_logic::host_crush_die::HostCrushKind::Total
        };
        let (front, back) = crate::game_logic::host_crush_die::flags_from_crush_kind(kind);
        self.active_body_ledger.front_crushed = front;
        self.active_body_ledger.back_crushed = back;
        self.apply_crush_die_model_conditions();
        let Some(crush) = self.life.demise.crush_die.as_mut() else {
            return;
        };
        if let Some(sound) = crush.on_die(kind)
            && self.life.death_effects.pending_death_audio.is_none()
        {
            self.life.death_effects.pending_death_audio = Some(sound);
        }
    }

    /// C++ InstantDeathBehavior::onDie residual — queues FX/OCL/Weapon.
    pub fn fire_instant_death(&mut self, audio: &mut crate::game_logic::ObjectAudio<'_>) -> bool {
        self.fire_instant_death_for(self.status.death.kind, audio)
    }

    pub(crate) fn fire_instant_death_for(
        &mut self,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        self.fire_instant_death_for_with_random(death_type, None, audio)
    }

    pub(crate) fn fire_instant_death_for_with_random(
        &mut self,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        random: Option<&game_engine::common::random_value::SessionRandom>,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        let status_bits = self.object_status_mask_for_queries();
        let veterancy = self.veterancy.experience.level;
        let ini = match &self.thing.template.destruction.authored_instant_death {
            Some(modules) => modules
                .iter()
                .find(|module| {
                    module.is_applicable_with_mux(
                        self.status.under_construction,
                        death_type,
                        veterancy,
                        status_bits,
                    )
                })
                .cloned(),
            None => crate::game_logic::host_instant_death::first_applicable_instant_death_with_mux(
                &self.identity.template_name,
                self.status.under_construction,
                death_type,
                veterancy,
                status_bits,
            ),
        };
        let Some(ini) = ini else { return false };
        if self.ai_death_pending() {
            return false;
        }
        self.mark_ai_dead();
        // C++ InstantDeathBehavior.cpp:115-148: draw from GameLogicRandomValue in FX -> OCL -> Weapon order.
        let burst = match random {
            Some(rng) => ini.pick_with_random(rng),
            None => ini.pick(self.id.0),
        };
        if let Some(fx) = burst.fx
            && self.life.death_effects.pending_death_fx.is_none()
        {
            self.life.death_effects.pending_death_fx = Some(fx);
        }
        if let Some(ocl) = burst.ocl {
            let templates =
                crate::game_logic::host_create_object_die::peel_ocl_spawn_templates(&ocl);
            if !templates.is_empty() {
                self.life.death_effects.pending_create_object_die_spawns = templates;
            } else {
                self.life.death_effects.pending_create_object_die_spawns = vec![ocl];
            }
        }
        self.life.death_effects.pending_instant_death_weapon = burst.weapon;
        true
    }

    /// Drain C++ applyCrushingDamage residual samples for this frame.
    pub fn take_structure_topple_crush_samples(
        &mut self,
    ) -> Vec<crate::game_logic::host_structure_topple::StructureToppleCrushSample> {
        let pos = self.get_position();
        let Some(st) = self.display.collapse.structure_topple_data.as_mut() else {
            return Vec::new();
        };
        if !(st.is_active()
            || matches!(
                st.state,
                crate::game_logic::host_structure_topple::HostStructureToppleState::Done
            ))
        {
            return Vec::new();
        }
        st.take_crush_sweep_samples(pos.x, pos.z)
    }

    /// C++ StructureToppleUpdate::update residual. True when fall completes.
    pub fn tick_structure_topple(
        &mut self,
        current_frame: u32,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> bool {
        let finished = {
            let Some(st) = self.display.collapse.structure_topple_data.as_mut() else {
                return false;
            };
            st.tick(current_frame, client_random)
        };
        self.dispatch_pending_structure_topple_fx();
        if !finished {
            return false;
        }
        // C++ StructureToppleUpdate.cpp:265-296 enters DONE and sleeps;
        // doToppleDoneStuff does not destroy or issue another death callback.
        true
    }

    fn dispatch_pending_structure_topple_fx(&mut self) {
        if !self.structure_topple_fx_is_allowed() {
            if let Some(data) = self.display.collapse.structure_topple_data.as_mut() {
                let _ = data.take_pending_fx();
            }
            return;
        }
        let pos = self.get_position();
        let ori = self.get_orientation();
        let player = self.owner_player_id.map(|p| p as i32).unwrap_or(-1);
        let id = self.id.0;
        if let Some(st) = self.display.collapse.structure_topple_data.as_mut() {
            crate::game_logic::host_structure_topple::dispatch_pending_fx(st, id, pos, ori, player);
        }
    }

    pub(crate) fn restore_owned_structure_topple(
        &mut self,
        runtime: crate::game_logic::host_structure_topple::HostStructureToppleData,
        matrix: glam::Mat4,
    ) {
        self.display.collapse.structure_topple_data = Some(Box::new(runtime));
        self.thing.set_transform_matrix(matrix);
        self.notify_native_pose_installed();
    }

    pub(crate) fn apply_owned_structure_topple_rotation(
        &mut self,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(data) = self.display.collapse.structure_topple_data.as_mut() else {
            return;
        };
        let velocity = data.topple_velocity;
        let (dx, dy) = (data.dir_x, data.dir_y);
        data.lean_radians += velocity;
        let matrix = crate::game_logic::host_structure_topple::pose::rotate_toppling_basis(
            self.thing.get_transform_matrix(),
            velocity,
            dx,
            dy,
        );
        self.set_transform_matrix_with_effects(matrix, frame, effects);
    }
    pub(crate) fn finish_owned_structure_topple_pose(
        &mut self,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.model_condition_bits &=
            !(1u128 << crate::game_logic::host_enum_table_residual::rubble_model_bit());
        self.model_condition_bits |=
            1u128 << crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
        if let Some(bfx) = self.condition.damage.bone_fx_damage.as_mut() {
            bfx.stop_all_bone_fx_with_owner(effects);
        }
        let Some(data) = self.display.collapse.structure_topple_data.as_ref() else {
            return;
        };
        let angle = data.dir_y.p_atan2(data.dir_x);
        let original = self.get_orientation();
        self.set_orientation_with_effects(original, effects);
        let matrix = crate::game_logic::host_structure_topple::pose::rotate_done_basis(
            self.thing.get_transform_matrix(),
            angle - original,
        );
        self.set_transform_matrix_with_effects(matrix, frame, effects);
    }

    /// Combined presentation lean (tree topple or structure topple).
    pub fn presentation_topple_lean_radians(&self) -> f32 {
        if let Some(st) = self.display.collapse.structure_topple_data.as_ref()
            && (st.is_active()
                || matches!(
                    st.state,
                    crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                ))
        {
            return st.lean_radians;
        }
        self.display.collapse.topple_data
            .as_ref()
            .map(|t| t.lean_radians)
            .unwrap_or(0.0)
    }

    /// Attach residual ToppleUpdate when template is topple-capable.
    pub fn ensure_topple_data(&mut self) {
        if self.display.collapse.topple_data.is_none()
            && self.plays(crate::game_logic::Role::Topples)
        {
            let mut td = crate::game_logic::host_topple::HostToppleData::default();
            td.bind_authored_for_template(&self.identity.template_name);
            self.display.collapse.topple_data = Some(Box::new(td));
        }
        if let Some(td) = self.display.collapse.topple_data.as_mut() {
            td.bind_authored_for_template(&self.identity.template_name);
        }
    }

    pub fn presentation_ash(&self) -> f32 {
        self.display.collapse.topple_data.as_ref().map_or(0., |t| t.ash)
    }

    pub fn presentation_topple_dir(&self) -> (f32, f32) {
        self.display.collapse.topple_data
            .as_ref()
            .map(|t| (t.dir_x, t.dir_y))
            .unwrap_or((1.0, 0.0))
    }

    fn slow_death_hides_shadow(&self, sink_rate: f32) -> bool {
        sink_rate != 0.0 && self.is_kind_of(crate::game_logic::KindOf::Infantry)
    }

    pub fn presentation_shadows_enabled(&self) -> bool {
        let bits = self
            .display.appearance.debris_draw
            .as_ref()
            .map(|debris| debris.shadow_type)
            .unwrap_or_else(|| {
                crate::game_logic::host_battlemaster::template_shadow_type(
                    &self.identity.template_name,
                    self.thing.template.draw.shadow_type,
                )
            });
        self.presentation_shadows_enabled_for(bits)
    }

    pub(crate) fn presentation_shadows_enabled_for(&self, bits: u32) -> bool {
        // SlowDeathBehavior::beginSlowDeath disables the shadow for sinking
        // ground infantry so a decal does not float over a sinking corpse.
        // Keep the shadow active while an explosion-flung soldier is flying
        // through the air and bouncing/landing back until sinking actually begins.
        let airborne_or_landing_fling = self
            .life.native_die_runtime
            .slow_death
            .is_some_and(|sd| {
                matches!(
                    sd.flight,
                    crate::game_logic::native_die_definition::SlowDeathFlight::Flailing
                        | crate::game_logic::native_die_definition::SlowDeathFlight::Bouncing
                        | crate::game_logic::native_die_definition::SlowDeathFlight::BouncingWithParachute
                )
            })
            || self.get_position().y > self.motion.surface.ground_height + 0.25;
        if self.life.slow_death.as_ref().is_some_and(|death| {
            let sinking = matches!(
                death.phase,
                crate::game_logic::host_slow_death::HostSlowDeathPhase::Sinking
                    | crate::game_logic::host_slow_death::HostSlowDeathPhase::Done
            ) || death.sink_offset < 0.0;
            (death.is_active() || death.is_done())
                && self.slow_death_hides_shadow(death.sink_rate_per_frame)
                && (sinking || !airborne_or_landing_fling)
        }) {
            return false;
        }
        self.shadow_receiver_visible(bits)
    }

    /// Sinking turns off the original flat decal. A posed infantry contact
    /// can instead fade per limb as it descends below the receiving terrain.
    pub(crate) fn sinking_infantry_contact(&self, bits: u32) -> bool {
        self.life.slow_death.as_ref().is_some_and(|death| {
            death.is_active() && self.slow_death_hides_shadow(death.sink_rate_per_frame)
        }) && self.shadow_receiver_visible(bits)
    }

    pub(crate) fn shadow_receiver_visible(&self, bits: u32) -> bool {
        // C++ W3DModelDraw::allocateShadows / setModelState: Shadow == NONE allocates nothing.
        if bits == 0 {
            return false;
        }
        let topple = self
            .display.collapse.topple_data
            .as_ref()
            .map(|t| t.shadows_enabled && t.ash < 0.6)
            .unwrap_or(true);
        if !topple {
            return false;
        }
        // C++ WaveGuideUpdate.cpp:647-648: flooded objects disable shadows alongside MODELCONDITION_FLOODED.
        if (self.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::flooded_model_bit()))
            != 0
        {
            return false;
        }
        // C++ Drawable::draw: setShadowsEnabled(look != STEALTHLOOK_VISIBLE_DETECTED)
        // only while the bound object is not effectively dead.
        if self.is_alive()
            && crate::game_logic::host_upgrades::HostCamoStealthLook::from_u8(
                self.display.appearance.camo_stealth_look,
            ) == crate::game_logic::host_upgrades::HostCamoStealthLook::VisibleDetected
        {
            return false;
        }
        true
    }

    /// C++ Object::topple.
    /// Returns true if the object should be destroyed immediately (start-topple kill).
    pub fn apply_topple(
        &mut self,
        dir_x: f32,
        dir_y: f32,
        topple_speed: f32,
        options: u32,
    ) -> bool {
        self.apply_topple_with_fx(
            dir_x,
            dir_y,
            topple_speed,
            options,
            &mut Self::standalone_object_fx,
        )
    }

    pub(in crate::game_logic) fn apply_topple_with_fx(
        &mut self,
        dir_x: f32,
        dir_y: f32,
        topple_speed: f32,
        options: u32,
        dispatch: &mut dyn FnMut(&str, &Object, bool),
    ) -> bool {
        if self.status.destroyed || !self.is_alive() {
            return false;
        }
        self.ensure_topple_data();
        let burned = {
            use crate::game_logic::host_enum_table_residual::burned_model_bit;
            (self.model_condition_bits & (1u128 << burned_model_bit())) != 0
                || self.has_object_status_bit("BURNED")
        };
        let pos = self.get_position();
        let kill_now = {
            let Some(td) = self.display.collapse.topple_data.as_mut() else {
                return false;
            };
            if !td.is_able_to_be_toppled() {
                return false;
            }
            td.burned_at_topple = burned;
            td.apply_toppling_force(dir_x, dir_y, topple_speed, options)
        };
        self.dispatch_pending_topple_fx_with(dispatch);
        if kill_now {
            self.internal_change_health(-self.active_body_ledger.health.current);
            self.status.destroyed = true;
            self.status.death.kind = crate::game_logic::host_usa_pilot::HostDeathType::Toppled;
        }
        kill_now
    }

    fn dispatch_pending_topple_fx_with(&mut self, dispatch: &mut dyn FnMut(&str, &Object, bool)) {
        let (topple, bounce) = {
            let Some(td) = self.display.collapse.topple_data.as_mut() else {
                return;
            };
            (td.take_pending_topple_fx(), td.take_pending_bounce_fx())
        };
        // C++ ToppleUpdate.cpp:189/324 FXList::doFXObj — tree transform,
        // object-shroud, Sound player index.
        for fx in [topple, bounce].into_iter().flatten() {
            dispatch(&fx, self, true);
        }
    }

    /// C++ ToppleUpdate::update residual. Returns true if death-by-topple this frame.
    pub fn tick_topple(&mut self) -> bool {
        self.tick_topple_with_fx(&mut Self::standalone_object_fx)
    }

    pub(in crate::game_logic) fn tick_topple_with_fx(
        &mut self,
        fx: &mut dyn FnMut(&str, &Object, bool),
    ) -> bool {
        let gravity = self.gravity_per_second_squared().abs();
        let Some(td) = self.display.collapse.topple_data.as_mut() else {
            return false;
        };
        let died = td.tick_with_gravity(gravity);
        self.dispatch_pending_topple_fx_with(fx);
        if !died {
            return false;
        }
        // deathByToppling: UNRESISTABLE + DEATH_TOPPLED
        self.internal_change_health(-self.active_body_ledger.health.current);
        self.status.destroyed = true;
        self.status.death.kind = crate::game_logic::host_usa_pilot::HostDeathType::Toppled;
        true
    }

    /// C++ ToppleUpdate::onCollide residual when other crushes this prop.
    pub fn try_topple_from_crusher(
        &mut self,
        crusher_level: u8,
        from_x: f32,
        from_z: f32,
        speed: f32,
    ) -> bool {
        if !crate::game_logic::host_topple::crusher_can_topple(crusher_level) {
            return false;
        }
        self.ensure_topple_data();
        let Some(td) = self.display.collapse.topple_data.as_ref() else {
            return false;
        };
        if !td.is_able_to_be_toppled() {
            return false;
        }
        let pos = self.get_position();
        let dx = pos.x - from_x;
        let dz = pos.z - from_z;
        self.apply_topple_with_fx(
            dx,
            dz,
            // Per-frame crusher speed (C++ has no floor). A tiny floor keeps a
            // crusher stopped at the instant of contact from leaving the prop
            // falling forever with zero angular velocity and acceleration.
            speed.max(crate::game_logic::host_topple::TOPPLE_MIN_CRUSH_SPEED),
            crate::game_logic::host_topple::TOPPLE_OPTIONS_NONE,
            &mut Self::standalone_object_fx,
        )
    }
}

/// Retail INI MinLifetime / MaxLifetime (msec) for common LifetimeUpdate users.
pub(in crate::game_logic) fn lifetime_msec_range_for_template(name: &str) -> Option<(u32, u32)> {
    let n = name.to_ascii_lowercase();
    if n.contains("sneakattack") && n.contains("start") {
        return Some((5_000, 5_000));
    }
    if n.contains("poisonfieldmedium") {
        return Some((30_000, 30_000));
    }
    if n.contains("poisonfieldsmall") {
        return Some((20_000, 20_000));
    }
    if n.contains("poisonfieldlarge") {
        return Some((40_000, 40_000));
    }
    if n.contains("firestorm") {
        return Some((6_000, 6_000));
    }
    if n.contains("tntsticky") || (n.contains("sticky") && n.contains("bomb")) {
        return Some((10_000, 10_000));
    }
    if n.contains("timeddemocharge") || n.contains("timeddemo") {
        return Some((10_000, 10_000));
    }
    if n.contains("radiationfield") || n.contains("radiationpool") {
        return Some((30_000, 30_000));
    }
    None
}
