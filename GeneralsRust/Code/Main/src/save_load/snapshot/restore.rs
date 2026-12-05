//! SnapshotBuilder: restore live GameLogic from a WorldSnapshot.

use super::*;
use crate::game_logic::pathfinding::PathPositionFootprint;
use crate::game_logic::*;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::base_type::real_to_int;
use generals_sim::pathfinding::PathfindLayerEnum;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::SystemTime;

#[cfg(test)]
#[path = "structure_topple_admission_tests.rs"]
mod structure_topple_admission_tests;

#[cfg(test)]
#[path = "armor_definition_owner_tests.rs"]
mod armor_definition_owner_tests;

fn validate_object_transform(object: &ObjectSnapshot) -> SaveLoadResult<()> {
    if object.modules.iter().any(|(key, value)| {
        matches!(value, ModuleSnapshot::ObjectTransform(_)) && key != "ObjectTransform"
    }) || object.modules.get("ObjectTransform").is_some_and(|value| {
        !matches!(value, ModuleSnapshot::ObjectTransform(_))
    }) {
        return Err(SaveLoadError::Corrupted("Invalid Object transform owner".into()));
    }
    // setOrientation normalizes to (-π, π], while setTransformMatrix may
    // derive the exact -π endpoint from atan2. Both are valid Thing caches.
    if !object.geometry.position.is_finite()
        || !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&object.geometry.rotation)
    {
        return Err(SaveLoadError::Corrupted("Invalid Object pose".into()));
    }
    if let Some(ModuleSnapshot::ObjectTransform(matrix)) = object.modules.get("ObjectTransform") {
        if !matrix.iter().all(|value| value.is_finite())
            || glam::Vec3::new(matrix[12], matrix[13], matrix[14]) != object.geometry.position
        {
            return Err(SaveLoadError::Corrupted("Invalid Object transform".into()));
        }
    }
    Ok(())
}

fn initial_moving_ground_footprint(
    object: &Object,
    snapshot: &ObjectSnapshot,
    game_logic: &GameLogic,
) -> Option<PathPositionFootprint> {
    let ground = PathfindLayerEnum::Ground as u8;
    // Restrict this continuation to ordinary, uncontained ground movers
    // with a single authored ground locomotor at construction.
    if !snapshot.status.moving
        || !matches!(snapshot.status.ai_state, AIState::Moving | AIState::AttackMoving)
        || snapshot.container_object.is_some()
        || snapshot.status.garrisoned
        || snapshot.status.disabled_held
        || snapshot.status.disabled_unmanned
        || snapshot.status.airborne_target
        || snapshot.status.destroyed
        || object.is_kind_of(KindOf::Aircraft)
        || object.is_kind_of(KindOf::Immobile)
        || object.is_kind_of(KindOf::Projectile)
        || object.is_kind_of(KindOf::Inert)
        || object.thing().template.authored_ai_update_interface() != Some(true)
    {
        return None;
    }
    let [name] = object.thing().template.locomotor_set_names.as_slice() else {
        return None;
    };
    let locomotor = game_logic.resolve_receiving_locomotor(name)?;
    if locomotor.locomotor_surfaces != crate::game_logic::object::LOCO_SURFACE_GROUND {
        return None;
    }
    let position = object.get_position();
    // C++ Object.cpp:220,2571–2577 requires a change from the initial
    // integer XY before the pose callback updates position cells.
    if [position.x, position.z].map(real_to_int) == [0, 0] {
        return None;
    }
    Some(PathPositionFootprint {
        unit_id: object.id.0,
        radius: object.geometry_info().bounding_circle_radius(),
        layer: ground,
        on_ground: true,
    })
}

impl SnapshotBuilder {
    pub(super) fn validate_receiving_object_templates(
        &self,
        objects: &BTreeMap<ObjectId, ObjectSnapshot>,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<()> {
        // Validate every original template before clearing a receiving roster.
        // A missing authored definition cannot be reconstructed from saved HP.
        if let Some(content) = &game_logic.receiving_module_content {
            let projections = game_logic
                .receiving_object_definitions
                .as_ref()
                .ok_or_else(|| {
                    SaveLoadError::Corrupted("Receiving restore lacks host definitions".into())
                })?;
            for snapshot in objects.values() {
                if content.admitted_template(&snapshot.template_name).is_none()
                    || projections.get(&snapshot.template_name).is_none()
                {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Saved Object '{}' is absent from receiving content",
                        snapshot.template_name,
                    )));
                }
            }
        }

        Ok(())
    }

    // Private helper methods for snapshot restoration

    #[allow(dead_code)] // Save system: will be wired to full save/load integration
    pub(super) fn restore_all_objects(
        &self,
        objects: &BTreeMap<ObjectId, ObjectSnapshot>,
        next_object_id: u32,
        body_kinds: &HashMap<ObjectId, crate::game_logic::thing::BodyKind>,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        self.restore_all_objects_with_native_lifecycle(
            objects,
            next_object_id,
            body_kinds,
            &HashMap::new(),
            None,
            game_logic,
        )
    }

    pub(super) fn restore_all_objects_with_native_lifecycle(
        &self,
        objects: &BTreeMap<ObjectId, ObjectSnapshot>,
        next_object_id: u32,
        body_kinds: &HashMap<ObjectId, crate::game_logic::thing::BodyKind>,
        native_lifecycle: &HashMap<
            ObjectId,
            crate::game_logic::native_lifecycle::NativeLifecycleRuntime,
        >,
        saved_order: Option<&[ObjectId]>,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        self.restore_all_objects_with_geometry(
            objects,
            next_object_id,
            body_kinds,
            native_lifecycle,
            saved_order,
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            false,
            game_logic,
        )
    }

    pub(super) fn restore_all_objects_with_geometry(
        &self,
        objects: &BTreeMap<ObjectId, ObjectSnapshot>,
        next_object_id: u32,
        body_kinds: &HashMap<ObjectId, crate::game_logic::thing::BodyKind>,
        native_lifecycle: &HashMap<
            ObjectId,
            crate::game_logic::native_lifecycle::NativeLifecycleRuntime,
        >,
        saved_order: Option<&[ObjectId]>,
        geometry: &HashMap<ObjectId, crate::game_logic::HostGeometryInfo>,
        script_status_flags: &HashMap<ObjectId, bool>,
        current_layers: &HashMap<ObjectId, u8>,
        pathfinder_ready: bool,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let containment_parents = self.validate_object_restore_admission(objects, game_logic)?;
        super::object_order_persist::validate(saved_order, objects)?;
        self.validate_receiving_object_templates(objects, game_logic)?;
        let ids: Vec<ObjectId> = match saved_order {
            Some(order) => order.to_vec(),
            None => {
                let mut ids: Vec<_> = objects.keys().copied().collect();
                ids.sort();
                ids
            }
        };

        // C++ ProductionUpdate::xfer rejects absent unit/upgrade definitions
        // (ProductionUpdate.cpp:1304–1328). A live object's synthesized template
        // cannot supply a queued unit's definition; an upgrade must resolve in
        // this candidate's own UpgradeCenter. Validate both catalogs before
        // restoring any objects, independently of their saved ID order.
        for id in &ids {
            if let Some(template) = game_logic.templates.get(&objects[id].template_name) {
                if let Some(Err(error)) = &template.structure_topple_definition {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Cannot restore object {id}: {error}"
                    )));
                }
            }
            for module in objects[id].modules.values() {
                if let ModuleSnapshot::Production(production) = module {
                    for entry in &production.production_queue {
                        if entry.is_upgrade {
                            if game_logic.upgrade_template(&entry.template_name).is_none() {
                                return Err(SaveLoadError::Corrupted(format!(
                                    "Queued upgrade '{}' is absent from loaded definitions",
                                    entry.template_name
                                )));
                            }
                        } else if !game_logic.templates.contains_key(&entry.template_name) {
                            return Err(SaveLoadError::Corrupted(format!(
                                "Queued production template '{}' is absent from loaded definitions",
                                entry.template_name
                            )));
                        }
                    }
                }
            }
        }
        game_logic.clear_all_objects();

        let mut max_id = 0u32;
        for id in ids {
            let snapshot = objects.get(&id).ok_or_else(|| {
                SaveLoadError::Corrupted(format!("Missing snapshot for object {}", id))
            })?;
            // Admit one checked saved shape before this Object's module
            // restoration. The row is operation-local reconstruction input.
            let mut shaped;
            let snapshot = if let Some(shape) = geometry.get(&id) {
                shaped = snapshot.clone();
                shaped.geometry.shape = Some(*shape);
                &shaped
            } else {
                snapshot
            };
            self.restore_object_with_body_kind(
                snapshot,
                body_kinds.get(&snapshot.id).copied(),
                native_lifecycle.get(&snapshot.id),
                script_status_flags.get(&snapshot.id).copied(),
                current_layers.get(&snapshot.id).copied(),
                pathfinder_ready,
                game_logic,
            )?;
            max_id = max_id.max(id.0);
        }

        // OpenContain restored the ordered passenger rosters with their
        // objects. Resolve the independent parent pointers before callbacks.
        for (child, parent) in containment_parents {
            if let Some(object) = game_logic.host_object_mut(child) {
                object.contained_by = Some(parent);
            }
        }

        for snapshot in objects.values() {
            self.restore_object_references(snapshot, game_logic)?;
        }

        // Occupants exist now. Re-apply ArmedRidersUpgradeMyWeaponSet so the
        // Listening Outpost dummy primary + PLAYER_UPGRADE survive load
        // (C++ TransportContain keeps that flag from the live rider list).
        let outpost_ids: Vec<ObjectId> = game_logic
            .host_objects()
            .registered()
            .filter(|(_, object)| object.is_listening_outpost_style_container())
            .map(|(id, _)| *id)
            .collect();
        for id in outpost_ids {
            game_logic.refresh_battle_bus_armed_riders_weapon_set(id);
        }

        // C++ `GameStateMap::xfer` moves the object-ID counter verbatim and
        // EARLY in the load (GameStateMap.cpp:372-383) so objects created
        // after the load (bridges, post-load production) can never overlap
        // an ID transferred from the save — including IDs of objects that
        // were destroyed before the save and are absent from `objects`.
        // The saved counter is authoritative; max-live-id + 1 remains only
        // as the pre-v22 fallback for saves that lack the field (0).
        let fallback_next = max_id.saturating_add(1);
        game_logic.set_next_object_id_for_restore(ObjectId(next_object_id.max(fallback_next)));
        // Loaded objects live in the host HashMap `host_authoritative_*` reads
        // when GameWorld is not coupled.
        Ok(())
    }

    #[allow(dead_code)] // Save system: will be wired to full save/load integration
    pub(super) fn restore_object(
        &self,
        snapshot: &ObjectSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        validate_object_transform(snapshot)?;
        self.restore_object_with_body_kind(
            snapshot, None, None, None, None, false, game_logic,
        )
    }

    pub(super) fn validate_object_restore_admission(
        &self,
        objects: &BTreeMap<ObjectId, ObjectSnapshot>,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<HashMap<ObjectId, ObjectId>> {
        // SnapshotBuilder has no native receiver. Production restores into a
        // detached candidate; live replacement must explicitly retire through
        // the receiving engine first, before this method mutates any state.
        if game_logic.requires_native_drawable_owner()
            && !game_logic.host_objects().registered_is_empty()
        {
            return Err(SaveLoadError::Corrupted(
                "live native Object roster must retire before snapshot replacement".into(),
            ));
        }
        if game_logic.has_pending_object_removals() {
            return Err(SaveLoadError::Corrupted(
                "receiving Object retirement must finish before restoring a world".into(),
            ));
        }
        for (id, object) in objects {
            validate_object_transform(object)?;
            super::dozer_task_module::validate(object, game_logic)?;
            if object.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::OpenContainEntered(_))
                    && key != "OpenContainEntered"
            }) || object
                .modules
                .get("OpenContainEntered")
                .is_some_and(|value| !matches!(value, ModuleSnapshot::OpenContainEntered(_)))
            {
                return Err(SaveLoadError::Corrupted(
                    "Invalid OpenContain entrant module owner".into(),
                ));
            }
            if object.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::OpenContainDoor(_)) && key != "OpenContainDoor"
            }) || object
                .modules
                .get("OpenContainDoor")
                .is_some_and(|value| !matches!(value, ModuleSnapshot::OpenContainDoor(_)))
            {
                return Err(SaveLoadError::Corrupted(
                    "Invalid OpenContain door module owner".into(),
                ));
            }
            if object.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::CaveContain { .. }) && key != "CaveContain"
            }) || object
                .modules
                .get("CaveContain")
                .is_some_and(|value| !matches!(value, ModuleSnapshot::CaveContain { .. }))
            {
                return Err(SaveLoadError::Corrupted(
                    "Invalid CaveContain module owner".into(),
                ));
            }
            if object.modules.contains_key("OpenContainEntered")
                || object.modules.contains_key("OpenContainDoor")
                || object.modules.contains_key("CaveContain")
            {
                let cached = game_logic.templates.get(&object.template_name);
                let rebuilt;
                let template = if let Some(content) = &game_logic.receiving_module_content {
                    let definition = game_logic
                        .receiving_object_definitions
                        .as_ref()
                        .and_then(|definitions| definitions.get(&object.template_name))
                        .ok_or_else(|| {
                            SaveLoadError::Corrupted(format!(
                                "Saved Object '{}' has no receiving definition",
                                object.template_name
                            ))
                        })?;
                    if let Some(template) = cached.filter(|template| {
                        template
                            .receiving_object_definition
                            .as_ref()
                            .is_some_and(|existing| std::sync::Arc::ptr_eq(existing, definition))
                    }) {
                        Some(template)
                    } else {
                        rebuilt = GameLogic::build_template_from_object_definition_with_receiving(
                            &object.template_name,
                            definition,
                            definition.get_primary_texture(),
                            Some(content),
                            game_logic.locomotor_definitions.receiving(),
                        )
                        .map_err(|error| {
                            SaveLoadError::Corrupted(format!(
                                "Saved Object '{}' has an invalid receiving definition: {error}",
                                object.template_name
                            ))
                        })?;
                        Some(&rebuilt)
                    }
                } else {
                    cached
                };
                if template.is_none_or(|template| {
                    template.contain_module.kind == crate::game_logic::ContainModuleKind::None
                }) {
                    return Err(SaveLoadError::Corrupted(
                        "OpenContain state is attached to a non-container template".into(),
                    ));
                }
                if object.modules.contains_key("CaveContain")
                    && template
                        .is_none_or(|template| !template.contain_module.kind.is_cave_contain())
                {
                    return Err(SaveLoadError::Corrupted(
                        "CaveContain state is attached to a non-cave template".into(),
                    ));
                }
            }
            if object.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::ActiveWeaponStatus(_))
                    && key != "ActiveWeaponStatus"
            }) || object
                .modules
                .get("ActiveWeaponStatus")
                .is_some_and(|value| !matches!(value, ModuleSnapshot::ActiveWeaponStatus(_)))
            {
                return Err(SaveLoadError::Corrupted(
                    "Invalid active weapon status owner".into(),
                ));
            }
            if id.0 == 0 || *id != object.id {
                return Err(SaveLoadError::Corrupted(
                    "saved Object roster key must equal its nonzero identity".into(),
                ));
            }
        }
        for snapshot in objects.values() {
            let capsule = match snapshot.modules.get("ReceivingBaseAI") {
                Some(ModuleSnapshot::BaseAi(value)) => value,
                _ => {
                    return Err(SaveLoadError::Corrupted(
                        "saved Object lacks ReceivingBaseAI owner".into(),
                    ));
                }
            };
            if snapshot.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::BaseAi(_)) && key != "ReceivingBaseAI"
            }) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate or foreign ReceivingBaseAI key".into(),
                ));
            }
            let cached = game_logic.templates.get(&snapshot.template_name);
            let rebuilt;
            let fallback;
            let template = if let Some(content) = &game_logic.receiving_module_content {
                let definition = game_logic
                    .receiving_object_definitions
                    .as_ref()
                    .and_then(|definitions| definitions.get(&snapshot.template_name))
                    .ok_or_else(|| SaveLoadError::Corrupted(format!(
                        "Saved Object '{}' has no receiving definition",
                        snapshot.template_name
                    )))?;
                if let Some(template) = cached.filter(|template| {
                    template.receiving_object_definition.as_ref()
                        .is_some_and(|existing| std::sync::Arc::ptr_eq(existing, definition))
                        && template.receiving_client_template.is_some()
                }) {
                    template
                } else {
                    let mut template = GameLogic::build_template_from_object_definition_with_receiving(
                        &snapshot.template_name,
                        definition,
                        definition.get_primary_texture(),
                        Some(content),
                        game_logic.locomotor_definitions.receiving(),
                    ).map_err(|error| SaveLoadError::Corrupted(format!(
                        "Saved Object '{}' has an invalid receiving definition: {error}",
                        snapshot.template_name
                    )))?;
                    let plan = content.admitted_template(&snapshot.template_name).ok_or_else(|| {
                        SaveLoadError::Corrupted(format!(
                            "Saved Object '{}' has no admitted receiving module definition",
                            snapshot.template_name
                        ))
                    })?;
                    template.receiving_client_template =
                        Some(crate::game_logic::thing::ReceivingClientTemplate::new(plan));
                    rebuilt = template;
                    &rebuilt
                }
            } else if let Some(template) = cached {
                template
            } else {
                fallback = ThingTemplate::new(&snapshot.template_name);
                &fallback
            };
            capsule.validate_for_template(template)?;
            capsule.validate_ai_state_projection(&snapshot.status.ai_state)?;
            if snapshot.modules.iter().any(|(key, value)| {
                matches!(value, ModuleSnapshot::FollowPath(_)) != (key == "FollowPath")
            }) {
                return Err(SaveLoadError::Corrupted(
                    "invalid FollowPath module identity".into(),
                ));
            }
            let index = match snapshot.modules.get("FollowPath") {
                Some(ModuleSnapshot::FollowPath(index)) => Some(*index),
                _ => None,
            };
            if let Some(control) = capsule.continuation() {
                control.validate_follow_path_index(index).map_err(SaveLoadError::Corrupted)?;
            } else if index.is_some() {
                return Err(SaveLoadError::Corrupted(
                    "FollowPath requires a receiving BaseAI owner".into(),
                ));
            }
        }
        super::containment_admission::resolve_parents(objects)
    }

    fn restore_object_with_body_kind(
        &self,
        snapshot: &ObjectSnapshot,
        body_kind: Option<crate::game_logic::thing::BodyKind>,
        native_lifecycle: Option<&crate::game_logic::native_lifecycle::NativeLifecycleRuntime>,
        script_status_disabled: Option<bool>,
        current_layer: Option<u8>,
        pathfinder_ready: bool,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        game_logic
            .validate_host_object_admission(snapshot.id)
            .map_err(|error| {
                SaveLoadError::Corrupted(format!("saved Object admission: {error}"))
            })?;
        // Prefer catalog templates when present. Map-spawned objects often have a
        // matching entry after load_map, but mid-match loads into a fresh GameLogic
        // may not have the full INI catalog — synthesize a minimal template so
        // retail map saves remain restorable. Queued unit definitions are
        // validated against the loaded catalog before this fallback can run.
        if game_logic.receiving_module_content.is_some()
            && !game_logic.ensure_host_spawn_template(&snapshot.template_name)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "Saved Object '{}' has no receiving template",
                snapshot.template_name,
            )));
        }
        if game_logic
            .templates
            .contains_key(snapshot.template_name.as_str())
        {
            game_logic
                .admit_object_client_template(&snapshot.template_name)
                .map_err(SaveLoadError::Corrupted)?;
        }
        let mut template =
            if let Some(t) = game_logic.templates.get(snapshot.template_name.as_str()) {
                t.clone()
            } else {
                if game_logic.receiving_module_content.is_some() {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Receiving template '{}' was not admitted",
                        snapshot.template_name,
                    )));
                }
                let mut t = ThingTemplate::new(&snapshot.template_name);
                t.set_health(snapshot.health.maximum.max(1.0));
                game_logic
                    .templates
                    .insert(snapshot.template_name.clone(), t.clone());
                log::debug!(
                    "Synthesized template '{}' while restoring object {}",
                    snapshot.template_name,
                    snapshot.id
                );
                t
            };

        if let Some(catalog) = game_logic.armor_definitions.as_ref() {
            template.armor_definitions = Some(catalog.clone());
        }

        if let Some(kind) = body_kind {
            template.body_kind = Some(kind);
        }
        if let Some(runtime) = native_lifecycle {
            template.native_lifecycle_definitions = Some(runtime.definitions.clone());
        }
        if let Some(catalog) = game_logic.weapon_definitions.as_ref() {
            template.bind_receiving_weapon_sets(catalog);
        }
        if let Some(Err(error)) = &template.structure_topple_definition {
            return Err(SaveLoadError::Corrupted(format!(
                "Cannot restore object {}: {error}",
                snapshot.id
            )));
        }
        // Native partition state is reconstructed from the same receiving
        // template as ordinary factory creation, not from a foreign catalog or
        // a serialized stale template observation.
        // Object::addValue reads friend_getBuildCost from this same template.
        // Restore must initialize the canonical payload just as factory birth
        // does; the saved previous-cell receipt is only the undo payload.
        let partition_cash = template.build_cost.supplies;
        let receiving_partition_threat = game_logic
            .receiving_module_content
            .as_ref()
            .map(|_| u32::from(template.get_threat_value()));
        let frame = game_logic.get_current_frame() as u32;
        let temporary_weapons = game_logic.temporary_weapon_runtime_for_template(&template, frame);
        let mut object = Object::new_with_initial_status_and_temporary_weapons(
            template,
            snapshot.id,
            snapshot.team,
            frame,
            ObjectStatus::default(),
            temporary_weapons,
            game_logic.body_damage_policy(),
        );
        // StealthUpdate constructor (InnateStealth CAN_STEALTH); the saved
        // m_stealthAllowedFrame overlays it in restore_object_status.
        object.construct_stealth_update(frame, &mut game_logic.session_view.client_random);
        object.partition_cash_value = partition_cash;
        if let Some(threat) = receiving_partition_threat {
            object.partition_threat_value = threat;
        }
        object.native_lifecycle = native_lifecycle.cloned();
        object.bind_physics_rules(
            game_logic.physics_definitions.effective,
            game_logic.physics_definitions.base.gravity,
        );
        // C++ Object::xfer (`Object.cpp:4068`) persists `m_name` independently
        // of the template. Constructor leaves it empty; the v11 world tail
        // writes the instance name after every object exists.
        object.name.clear();

        // C++ Object ctor instantiates template modules (TransportContain,
        // StealthUpdate, StealthDetectorUpdate) before those modules xfer
        // runtime (`Object.cpp` behaviors + `StealthDetectorUpdate.cpp:64-72`).
        // Live host identity is spawn-only `install_listening_outpost_transport`;
        // restore must reinstall before overlaying saved status/weapons so
        // stealth delay, dummy weapon, and occupants survive.
        if crate::game_logic::host_listening_outpost::is_listening_outpost_template(
            &snapshot.template_name,
        ) {
            object.install_listening_outpost_transport(game_logic.get_current_frame() as u32);
        }

        // TransportContain exists before runtime overlays, including a saved
        // pending InitialPayload latch. Reinstall capacity before passengers.
        if crate::game_logic::host_troop_crawler::is_troop_crawler_template(&snapshot.template_name)
        {
            object.install_troop_crawler_transport();
        }

        // Install the saved matrix before admission: the receiving partition
        // attaches the new Object using this pose, not a detached grid.
        if let Some(ModuleSnapshot::ObjectTransform(matrix)) = snapshot.modules.get("ObjectTransform") {
            object.restore_snapshot_transform(
                glam::Mat4::from_cols_array(matrix), snapshot.geometry.rotation,
            );
        } else {
            object.set_position(snapshot.geometry.position);
            object.set_orientation(snapshot.geometry.rotation);
        }
        // Object::xfer applies the saved pose before saved geometry, layer
        // and AI runtime (Object.cpp:4027,4115,4248,4348). Keep the constructor
        // footprint but publish it only for a successfully admitted Object.
        let initial_path_position = if pathfinder_ready {
            initial_moving_ground_footprint(&object, snapshot, game_logic)
                .map(|footprint| (footprint, object.get_position()))
        } else {
            None
        };
        // Object::xfer restores m_layer before its behavior modules.
        if let Some(layer) = current_layer {
            object.pathfind_layer = layer;
        }
        object.set_geometry_bounds_min(snapshot.geometry.bounds_min);
        object.set_geometry_bounds_max(snapshot.geometry.bounds_max);
        object.set_geometry_radius(snapshot.geometry.radius);
        if let Some(shape) = snapshot.geometry.shape {
            object.set_geometry_shape(shape);
        }
        // C++ Object ctor instantiates ChinookAIUpdate / TransportContain
        // before those modules xfer. Spawn-only install must run after pose
        // so default AI original_pos matches the saved hull, and before
        // weapon restore so Combat Chinook dummy-weapon wipe cannot clobber
        // the saved WeaponSet. Persist overlay then writes mid-drop state.
        if crate::game_logic::host_combat_chinook::is_authored_combat_chinook(
            &object.thing().template,
        ) {
            object.install_combat_chinook_transport(game_logic.get_current_frame() as u32);
        } else if crate::game_logic::host_combat_chinook::is_chinook_hull_template(
            &snapshot.template_name,
        ) {
            object.install_chinook_transport();
        }

        // Core gameplay state
        self.restore_object_status(&snapshot.status, &mut object);
        let projected = crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names(
            &["STEALTHED", "DETECTED", "BOOBY_TRAPPED"],
        );
        object.core.object_status_bits = snapshot.lifecycle.object_status_bits & !projected;
        if let Some(flag) = script_status_disabled {
            object.status.script_status_disabled = flag;
        }
        object.health = snapshot.health.clone();
        // Canonical Body maximum comes from the saved runtime record, not the
        // reconstructed ThingTemplate definition. No health callbacks replay.
        object.max_health = snapshot.health.maximum;
        object.movement = snapshot.movement.clone();
        // C++ ExperienceTracker::xfer transfers XP/rank verbatim, and its
        // loadPostProcess is empty. This required object record is authoritative,
        // including zero XP; summary events/bonuses must not replay promotions.
        object.experience = snapshot.experience.clone();

        // Concrete WeaponSet layout: [0]=primary, [1]=secondary,
        // [2]=tertiary.  Zero-value pads preserve a later slot's identity.
        let (primary, secondary, tertiary) = Self::restore_object_weapons(&snapshot.weapons);
        object.weapon = primary;
        object.secondary_weapon = secondary;
        object.tertiary_weapon = tertiary;
        // v8 carries the source-keyed temporary behavior ownership tail. A
        // missing legacy tail must not manufacture runtime state from a
        // template name; it remains an explicitly inactive bundle.
        if let Some(runtime) = &snapshot.temporary_weapon_runtime {
            let template = &object.thing().template;
            if !runtime.matches_metadata(
                &template.fire_weapon_when_damaged_behaviors,
                &template.fire_weapon_when_dead_behaviors,
            ) {
                return Err(SaveLoadError::Corrupted(format!(
                    "Temporary Weapon runtime source mismatch for object {}",
                    snapshot.id
                )));
            }
            object.temporary_weapon_runtime = runtime.clone();
        } else {
            object.temporary_weapon_runtime =
                generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle::default();
        }
        object.fire_weapon_when_damaged = snapshot
            .damage_reaction_fallback
            .as_ref()
            .and_then(|fallback| fallback.state.clone());
        object.pending_fire_when_damaged_weapon = snapshot
            .damage_reaction_fallback
            .as_ref()
            .and_then(|fallback| fallback.pending_weapon.clone());

        // v7 carries the C++ client-only SuspendFXFrame in a parallel object
        // tail.  Older streams intentionally leave the zero sentinel, while
        // a short/misaligned tail never manufactures a frame for a slot that
        // was not restored as a concrete Weapon.
        object.weapon_bonus_target_faerie_fire = snapshot.weapon_bonus_target_faerie_fire;
        object.weapon_bonus_garrisoned = snapshot.weapon_bonus_garrisoned;
        for slot in 0..3u8 {
            if let Some(weapon) = object.weapon_slot_mut(slot) {
                weapon.frame_clock_status = snapshot.weapon_frame_statuses[slot as usize];
            }
        }
        for slot in 0..3u8 {
            if let Some(&suspend_fx_frame) = snapshot.weapon_suspend_fx_frames.get(slot as usize) {
                object.restore_weapon_suspend_fx_frame_for_slot(slot, suspend_fx_frame);
            }
            if let Some(weapon) = object.weapon_slot_mut(slot) {
                let (deadline, active, reload_started) = snapshot.weapon_frame_clocks[slot as usize];
                weapon.next_fire_frame = deadline;
                weapon.frame_clock_active = active;
                weapon.reload_started_frame = reload_started;
            }
        }
        // v4 stores only the mutable C++ Weapon cursor. Authored cadence and
        // draw topology are rebuilt by Object; a saved multi-barrel cursor is
        // staged losslessly until that topology is validated, rather than
        // being normalized against the temporary one-barrel default.
        for (slot, state) in snapshot.weapon_barrel_states.iter().enumerate() {
            if object.weapon_slot(slot as u8).is_some() {
                object.restore_weapon_barrel_runtime_for_slot(
                    slot as u8,
                    state.current_barrel,
                    state.shots_left_on_barrel,
                );
            }
        }
        // Restore only the normalized accepted-discharge marker. A zero
        // sequence or malformed slot fails closed inside Object, so stale AI
        // fire-intent data can never become a post-load visual replay cue.
        object.restore_weapon_discharge_marker(
            snapshot.last_weapon_discharge_sequence,
            snapshot.last_weapon_discharge_slot,
            snapshot.last_weapon_discharge_barrel,
            snapshot.last_weapon_discharge_frame,
        );
        // Old saves can contain an active slot whose backing weapon did not
        // exist in that snapshot.  Do not let it fall through to primary.
        if object.weapon_slot(object.active_weapon_slot).is_none() {
            object.active_weapon_slot = object.first_available_weapon_slot().unwrap_or(0);
        }
        // Persisted lock state is only valid when it names a real restored
        // WeaponSet slot.  Unknown/old slot ordinals fail closed.
        if snapshot.status.weapon_lock_type != WeaponLockType::NotLocked
            && object
                .weapon_slot(snapshot.status.weapon_lock_slot)
                .is_some()
        {
            object.weapon_lock_type = snapshot.status.weapon_lock_type;
            object.weapon_lock_slot = snapshot.status.weapon_lock_slot;
            object.active_weapon_slot = snapshot.status.weapon_lock_slot;
        } else {
            object.weapon_lock_type = WeaponLockType::NotLocked;
            object.weapon_lock_slot = object.active_weapon_slot;
        }
        object.occupants = snapshot.contained_objects.clone();
        object.hacker_disable_channel = snapshot.hacker_disable_channel;
        object.producer_id = snapshot.producer_id.filter(|id| id.0 != 0);

        if let Some(runtime) = &snapshot.collector_runtime {
            object.owner_player_id = runtime.owner_player_id;
            object.preferred_dock_id = runtime.preferred_dock_id;
            // Do not route snapshot restoration through `set_target`: the
            // live order setter intentionally moves a target-less object to
            // Idle, while the independently serialized AIState may be
            // SpecialAbility, Gathering, or ReturningResources.
            object.target = runtime.target;
            if runtime.target.is_none() {
                object.target_location = None;
            }
            object.supply_center_spawn_behavior_fired = runtime.supply_center_spawn_behavior_fired;
            object.supply_truck_state = runtime.supply_truck_state;
            object.supply_truck_force_pending = runtime.supply_truck_force_pending;
            object.supply_truck_next_dock_action_frame =
                runtime.supply_truck_next_dock_action_frame;
            // C++ SupplyWarehouseDockUpdate::loadPostProcess
            // updateDrawableSupplyStatus(startingBoxes, boxesStored).
            object.set_stored_supplies(runtime.generic_stored_supplies);
            if object.thing().template.supply_truck_metadata.is_some() {
                object.set_carried_supply_boxes(runtime.stored_supply_boxes);
            }
            if object.thing().template.dock_kind == crate::game_logic::DockKind::SupplyWarehouse {
                object.set_warehouse_boxes(runtime.warehouse_boxes);
            }
        }

        // C++ TempWeaponBonusHelper::xfer (`TempWeaponBonusHelper.cpp:112-113`)
        // writes m_currentBonus + m_frameToRemove. Absent/default tails stay
        // inactive (fail-closed).
        object.weapon_bonus_frenzy = snapshot.weapon_bonus_frenzy;
        object.weapon_bonus_frenzy_level = snapshot.weapon_bonus_frenzy_level;
        object.weapon_bonus_frenzy_until_frame = snapshot.weapon_bonus_frenzy_until_frame;

        self.restore_object_type_data(&snapshot.object_type, &mut object)?;
        self.restore_object_modules(
            &snapshot.modules,
            snapshot.status.ai_state,
            &mut object,
            game_logic,
        )?;
        Self::rebuild_garrisoned_units_from_occupants(&mut object);

        // The generic pending-ability map is runtime-only.  Preserve the
        // source-side state now, but defer rebuilding that map until every
        // object has been inserted below.  Object snapshots are restored in
        // ID order, so validating a target here would incorrectly erase a
        // valid channel whose target happens to be restored later.
        if let Some(channel) = object.hacker_disable_channel {
            if object.thing().template.hacker_disable_building.is_some() && object.is_alive() {
                object.set_ai_state(
                    AIState::SpecialAbility,
                    game_logic.get_frame(),
                    &mut crate::game_logic::ObjectAudio::queue(&mut game_logic.queued_audio_events),
                );
                object.restore_order_target(
                    Some(channel.target_id),
                    &mut crate::game_logic::ObjectAudio::queue(&mut game_logic.queued_audio_events),
                );
            } else {
                // A malformed/current save must not revive a guessed hacker
                // channel.  Clear it before the object becomes live.
                object.hacker_disable_channel = None;
                object.set_status_using_ability(false);
                object.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut game_logic.queued_audio_events,
                ));
            }
        }

        // Admission allocates a fresh identity and deliberately retires clone
        // runtime. Restore only the continuation parsed from this save after
        // that boundary, without reentering states or computing paths.
        let id = object.id;
        let saved_panic = object.unit_ai_runtime.take_panic();
        game_logic
            .try_admit_restored_host_object(object)
            .map_err(|error| {
                SaveLoadError::Corrupted(format!("saved Object admission: {error}"))
            })?;
        if let Some(panic) = saved_panic {
            game_logic
                .host_object_mut(id)
                .ok_or_else(|| SaveLoadError::Corrupted(format!("saved Panic object {id} is absent")))?
                .unit_ai_runtime
                .set_panic(Some(panic));
        }
        if let Some((footprint, position)) = initial_path_position {
            game_logic
                .pathfinding_system
                .grid
                .update_path_position_cell(&footprint, (-1, -1), position);
        }
        super::dozer_task_module::apply_after_admission(snapshot, game_logic)?;

        Ok(())
    }

    /// Decode snapshot weapons vec into concrete primary / secondary / tertiary slots.
    ///
    /// Fail-closed residual layout:
    /// - empty → neither
    /// - [primary] → primary only (legacy saves)
    /// - [primary, secondary] → legacy two-slot save
    /// - [pad, secondary, tertiary] → missing primary with later slots intact
    pub(crate) fn restore_object_weapons(
        weapons: &[Weapon],
    ) -> (Option<Weapon>, Option<Weapon>, Option<Weapon>) {
        let slot = |index: usize| {
            weapons
                .get(index)
                .filter(|weapon| !Self::is_empty_weapon_slot_pad(weapon))
                .cloned()
        };
        (slot(0), slot(1), slot(2))
    }

    fn is_empty_weapon_slot_pad(weapon: &Weapon) -> bool {
        weapon.damage <= 0.0
            && weapon.range <= 0.0
            && weapon.min_range <= 0.0
            && weapon.reload_time <= 0.0
            && weapon.last_fire_time <= 0.0
            && weapon.ammo.is_none()
            && weapon.clip_size == 0
            && weapon.clip_reload_time <= 0.0
            && !weapon.can_target_air
            && !weapon.can_target_ground
            && weapon.projectile_speed <= 0.0
            && weapon.pre_attack_delay <= 0.0
            && weapon.splash_radius <= 0.0
    }

    pub(super) fn restore_object_status(&self, status: &ObjectStatusSnapshot, object: &mut Object) {
        object.status.destroyed = status.destroyed;
        object.status.under_construction = status.under_construction;
        object.status.moving = status.moving;
        object.status.attacking = status.attacking;
        object.status.airborne_target = status.airborne_target;
        object.set_status_stealthed(status.stealthed);
        object.set_status_detected(status.detected);
        object.status.selected = status.selected;
        object.status.disabled_underpowered = status.disabled_underpowered;
        object.status.disabled_unmanned = status.disabled_unmanned;
        object.status.disabled_hacked = status.disabled_hacked;
        object.status.disabled_hacked_until_frame = status.disabled_hacked_until_frame;
        object.status.disabled_emp = status.disabled_emp;
        object.status.disabled_emp_until_frame = status.disabled_emp_until_frame;
        object.status.weapons_jammed = status.weapons_jammed;
        object.status.disabled_subdued = status.disabled_subdued;
        object.status.is_carbomb = status.is_carbomb;
        object.status.hijacked = status.hijacked;
        object.status.unselectable = status.unselectable;
        object.status.deployed = status.deployed;
        object.status.disabled_script_disabled = status.disabled_script_disabled;
        // Pre-ODIS-v2 and standalone object snapshots had one combined bit.
        // A world continuation restores the distinct script bit afterward.
        object.status.script_status_disabled = status.disabled_script_disabled;
        object.status.disabled_script_underpowered = status.disabled_script_underpowered;
        object.status.script_status_underpowered = status.disabled_script_underpowered;
        object.core.script_unsellable = status.script_unsellable;
        object.core.script_unstealthed = status.script_unstealthed;
        // Wave 79 Drawable residual: restore StealthLook ordinal.
        object.camo_stealth_look = status.camo_stealth_look;
        // C++ StealthUpdate::xfer (`StealthUpdate.cpp:1127-1130`) persists
        // m_stealthAllowedFrame + m_detectionExpiresFrame. Without the expiry
        // frame, host update_stealth_and_detection requires >0 and DETECTED
        // never clears after load.
        object.detection_expires_frame = status.detection_expires_frame;
        object.stealth_allowed_frame = status.stealth_allowed_frame;
        object.status.disabled_paralyzed = status.disabled_paralyzed;
        object.status.disabled_paralyzed_until_frame = status.disabled_paralyzed_until_frame;
        object.status.spy_vision_disabled_until_frame = status.spy_vision_disabled_until_frame;
        object.status.spy_vision_reset_timers = status.spy_vision_reset_timers;
        object.status.spy_vision_hack_two_wake_frame = status.spy_vision_hack_two_wake_frame;
        object.status.parachuting = status.parachuting;
        object.status.parachute_open = status.parachute_open;
        object.status.parachute_start_height = status.parachute_start_height;
        object.status.parachute_pitch = status.parachute_pitch;
        object.status.parachute_roll = status.parachute_roll;
        object.status.parachute_pitch_rate = status.parachute_pitch_rate;
        object.status.parachute_roll_rate = status.parachute_roll_rate;
        object.status.parachute_landing_override = status.parachute_landing_override;
        object.status.parachute_landing_override_set = status.parachute_landing_override_set;
        object.status.faerie_fire = status.faerie_fire;
        object.faerie_fire_until_frame = status.faerie_fire_until_frame;
        object.set_held_mask_without_callbacks(status.disabled_held);

        object.special_power_ready = status.special_power_ready;
        object.special_power_cooldown = status.special_power_cooldown;
        object.special_power_cooldown_remaining = status.special_power_cooldown_remaining;
        // Per-power map not in older snaps — seed from aggregate residual when cooling down.
        object.special_power_cooldowns.clear();
        if object.special_power_cooldown_remaining > 0.0 {
            // Unknown power key residual: keep aggregate only until next consume.
        }
        object.active_weapon_slot = status.active_weapon_slot;

        // Not represented in `ObjectStatus` in `Code/Main/src/game_logic/mod.rs`.
        let _ = status.on_fire;
        let _ = status.poisoned;
        let _ = status.radar_jammed;
    }

    pub(super) fn restore_object_modules(
        &self,
        modules: &BTreeMap<String, ModuleSnapshot>,
        saved_state: AIState,
        object: &mut Object,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<()> {
        let mut restored_panic = None;
        for module_snapshot in modules.values() {
            match module_snapshot {
                ModuleSnapshot::OpenContainEntered(player_id) => {
                    if game_logic.get_player(*player_id).is_none()
                        || object.get_template().contain_module.kind
                            == crate::game_logic::ContainModuleKind::None
                    {
                        return Err(SaveLoadError::Corrupted(
                            "OpenContain entrant has no receiving player or container".into(),
                        ));
                    }
                    object.player_who_entered = Some(*player_id);
                }
                ModuleSnapshot::OpenContainDoor(countdown) => {
                    if object.get_template().contain_module.kind
                        == crate::game_logic::ContainModuleKind::None
                    {
                        return Err(SaveLoadError::Corrupted(
                            "OpenContain door timer has no receiving container".into(),
                        ));
                    }
                    object.containment_door = generals_sim::containment_door::OpenContainDoor::from_countdown(*countdown);
                }
                ModuleSnapshot::CaveContain {
                    needs_build_complete,
                    cave_index,
                } => {
                    if !object.get_template().contain_module.kind.is_cave_contain() {
                        return Err(SaveLoadError::Corrupted(
                            "CaveContain state has no receiving cave".into(),
                        ));
                    }
                    object.cave_needs_build_complete = *needs_build_complete;
                    object.cave_index = *cave_index;
                }
                ModuleSnapshot::BaseAi(_) | ModuleSnapshot::FollowPath(_) => {}
                ModuleSnapshot::ObjectTransform(_) => {}
                ModuleSnapshot::DozerTasks(_) | ModuleSnapshot::ActiveDozerTask(_) => {}
                ModuleSnapshot::ActiveWeaponStatus(status) => object.weapon_fire_status = *status,
                ModuleSnapshot::Panic(panic) => {
                    if restored_panic.is_some() {
                        return Err(SaveLoadError::Corrupted(
                            "Object has duplicate AI_PANIC continuations".to_owned(),
                        ));
                    }
                    // C++ AIFollowWaypointPathState::computeGoal initializes
                    // m_goalLayer to LAYER_GROUND and changes it only to
                    // LAYER_WALL when the waypoint is on a wall. Reject
                    // malformed enum bytes instead of accepting an
                    // arbitrary u8 into the restored continuation.
                    if !matches!(panic.panic.goal_layer, 1 | 15) {
                        return Err(SaveLoadError::Corrupted(format!(
                            "Invalid AI_PANIC goal layer {}",
                            panic.panic.goal_layer
                        )));
                    }
                    let expected_wait_frames =
                        generals_sim::object::ai::repulsor_scan_interval(object.id.0);
                    if panic.panic.wait_frames != expected_wait_frames
                        || panic.panic.timer < 0
                        || panic.panic.timer > expected_wait_frames
                    {
                        return Err(SaveLoadError::Corrupted(
                            "Invalid AI_PANIC repulsor timer continuation".to_owned(),
                        ));
                    }
                    if !panic.wander_width_factor.is_finite() {
                        return Err(SaveLoadError::Corrupted(
                            "Invalid AI_PANIC wander width".to_owned(),
                        ));
                    }
                    if !panic.panic.group_offset.is_finite()
                        || !panic.panic.angle.is_finite()
                        || !panic.path_extra_distance.is_finite()
                        || panic.requested_destination.is_some_and(|point| !point.is_finite())
                        || panic.path_goal_position.is_some_and(|point| !point.is_finite())
                    {
                        return Err(SaveLoadError::Corrupted(
                            "Invalid AI_PANIC movement continuation".to_owned(),
                        ));
                    }
                    let terrain_owner_handle =
                        std::sync::Arc::clone(game_logic.world_services.terrain());
                    let terrain = terrain_owner_handle.read().map_err(|_| {
                        SaveLoadError::Corrupted(
                            "AI_PANIC waypoint catalog is unavailable".to_owned(),
                        )
                    })?;
                    if terrain
                        .waypoints()
                        .by_id(panic.panic.current_waypoint_id)
                        .is_none()
                        || panic
                            .panic
                            .prior_waypoint_id
                            .is_some_and(|id| terrain.waypoints().by_id(id).is_none())
                    {
                        return Err(SaveLoadError::Corrupted(
                            "AI_PANIC continuation references a missing waypoint".to_owned(),
                        ));
                    }
                    restored_panic = Some(panic);
                }
                ModuleSnapshot::QueueExit(state) => {
                    if !object.get_template().production_exit_metadata.is_some_and(|m| m.is_queue()) {
                        return Err(SaveLoadError::Corrupted("QueueExit continuation has no receiving module".into()));
                    }
                    object.production_exit_state = *state;
                }
                ModuleSnapshot::Production(snapshot) => {
                    if object.building_data.is_none() {
                        let building_type = BuildingType::from_template_name(&object.template_name);
                        object.building_data = Some(BuildingData::new(building_type));
                    }

                    // A saved controlling player can be defeated but retained.
                    // Reference validity is independent of live eligibility to
                    // produce. Legacy ownerless records require one unambiguous
                    // retained player; never select the first active teammate.
                    let production_owner = match object.owner_player_id {
                        Some(id) => game_logic
                            .get_player(id)
                            .filter(|player| player.team == object.team)
                            .map(|player| player.id),
                        None => {
                            let mut candidates = game_logic
                                .get_players()
                                .values()
                                .filter(|player| player.team == object.team);
                            let first = candidates.next();
                            first
                                .filter(|_| candidates.next().is_none())
                                .map(|player| player.id)
                        }
                    };
                    if let Some(building_data) = object.building_data.as_mut() {
                        building_data.rally_point = snapshot.rally_point;
                        building_data.production_queue.clear();

                        for (index, entry) in snapshot.production_queue.iter().enumerate() {
                            let template = game_logic.templates.get(&entry.template_name);
                            // C++ ProductionUpdate::update recomputes the integer
                            // threshold from UpgradeTemplate::calcTimeToBuild
                            // (m_buildTime * LOGICFRAMES_PER_SECOND). Upgrade.ini
                            // lives in UpgradeCenter, not the ThingTemplate catalog,
                            // so a catalog miss must not fall back to 30s.
                            let total_time = if entry.is_upgrade {
                                // Upgrade.cpp:133–145 applies neither General
                                // nor handicap modifiers in the release path.
                                // Preserve authored zero/fractional seconds;
                                // runtime unknown-name fallbacks cannot supply
                                // a saved UpgradeTemplate's missing identity.
                                game_logic
                                    .upgrade_template(&entry.template_name)
                                    .ok_or_else(|| {
                                        SaveLoadError::Corrupted(format!(
                                            "Queued upgrade '{}' is absent from loaded definitions",
                                            entry.template_name
                                        ))
                                    })?
                                    .get_build_time()
                            } else {
                                let template = template.ok_or_else(|| {
                                    SaveLoadError::Corrupted(format!(
                                        "Queued production template '{}' is absent from loaded definitions",
                                        entry.template_name
                                    ))
                                })?;
                                let player_id = production_owner.ok_or_else(|| {
                                    SaveLoadError::Corrupted(format!(
                                        "Queued production on object {} has no valid controlling player",
                                        object.id
                                    ))
                                })?;
                                // ProductionUpdate.cpp:687–700 recomputes
                                // calcTimeToBuild(player) from its saved frame
                                // counter. Preserve handicap -> General ->
                                // integer rounding before per-tick power.
                                game_logic.modified_build_time_seconds(
                                    player_id,
                                    &entry.template_name,
                                    template.build_time,
                                )
                            };
                            // Upgrade.cpp:154–156 has only a money cost.
                            // A same-name ThingTemplate must not invent a power
                            // refund when this research entry is cancelled.
                            let template_power = if entry.is_upgrade {
                                0
                            } else {
                                template.map(|t| t.build_cost.power).unwrap_or(0)
                            };

                            let mut progress = entry.progress.max(0.0);
                            if index == 0 && progress <= 0.0 && snapshot.production_progress > 0.0 {
                                progress =
                                    snapshot.production_progress.clamp(0.0, 1.0) * total_time;
                            }
                            progress = progress.min(total_time);

                            building_data.production_queue.push(ProductionItem {
                                runtime_entry_identity: 0,
                                template_name: entry.template_name.clone(),
                                progress,
                                total_time,
                                construction_frames: entry.construction_frames,
                                cost: Resources {
                                    supplies: entry.cost,
                                    power: template_power,
                                },
                                quantity_total: entry.quantity_total.max(1),
                                quantity_produced: entry
                                    .quantity_produced
                                    .min(entry.quantity_total.max(1)),
                                kind: if entry.is_upgrade {
                                    crate::game_logic::buildings::ProductionKind::Upgrade
                                } else {
                                    crate::game_logic::buildings::ProductionKind::Unit
                                },
                            });
                        }
                    }
                }
                ModuleSnapshot::Upgrade(snapshot) => {
                    object.applied_upgrades = snapshot
                        .active_upgrades
                        .iter()
                        .filter(|name| !name.trim().is_empty())
                        .cloned()
                        .collect();
                }
                ModuleSnapshot::Contain(snapshot) => {
                    // Leftover TransportContain xfer already matches C++
                    // (`OpenContain.cpp:1574+`). Live host restore rebuilds a
                    // bare Object; reinstall identity without wiping restored
                    // weapons / stealth delay (those overlay in restore_object).
                    if snapshot.contain_type == "ListeningOutpost"
                        && !object.is_listening_outpost_style_container()
                    {
                        object.is_listening_outpost_transport = true;
                        object.passengers_allowed_to_fire = true;
                        object.armed_riders_upgrade_weapon_set = true;
                        object.detector.enabled = true;
                        object.detector.range = crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_DETECTION_RANGE;
                        object.template_mut().add_kind_of(KindOf::Attackable);
                    }
                    if snapshot.max_capacity > 0 {
                        object.max_transport = snapshot.max_capacity;
                    }
                }
                _ => {}
            }
        }

        match (&saved_state, restored_panic) {
            (AIState::Panic, Some(panic)) => {
                panic.clone().restore_into(object);
            }
            (AIState::Panic, None) => {
                return Err(SaveLoadError::Corrupted(
                    "AI_PANIC object is missing its module continuation".to_owned(),
                ));
            }
            (_, Some(_)) => {
                return Err(SaveLoadError::Corrupted(
                    "AI_PANIC module continuation disagrees with object status".to_owned(),
                ));
            }
            (_, None) => {}
        }

        Ok(())
    }

    pub(super) fn restore_object_type_data(
        &self,
        object_type: &ObjectTypeSnapshot,
        object: &mut Object,
    ) -> SaveLoadResult<()> {
        match object_type {
            ObjectTypeSnapshot::Unit(unit_snapshot) => {
                object.object_type = if object.is_kind_of(KindOf::Infantry) {
                    ObjectType::Infantry
                } else if object.is_kind_of(KindOf::Aircraft) {
                    ObjectType::Aircraft
                } else {
                    ObjectType::Vehicle
                };
                let formation_id = unit_snapshot.formation_id.unwrap_or(0);
                let offset = unit_snapshot
                    .formation_position
                    .map(|pos| glam::Vec2::new(pos.x, pos.y))
                    .unwrap_or(glam::Vec2::ZERO);
                object.set_formation(formation_id, offset);
                // `ObjectSnapshot::movement` is present in both accepted
                // world schemas and owns the path, index, and target exactly;
                // `UnitSnapshot::waypoints` is a derived legacy mirror.
            }
            ObjectTypeSnapshot::Building(building_snapshot) => {
                object.object_type = ObjectType::Building;
                object.construction_percent = building_snapshot.construction_progress;
                let template = object.get_template();
                let detached = template.receiving_client_template.is_none();
                let has_power_bonus = template.energy_bonus.unwrap_or(0) != 0;
                // Original consumption comes from the receiving template.
                // Older Rust saves may mirror a guessed building requirement.
                if detached {
                    object.power_consumed = building_snapshot.power_required;
                }
                // An upgrade can change gross production during a match.
                if detached || has_power_bonus {
                    object.power_provided = building_snapshot.power_provided;
                }
            }
            ObjectTypeSnapshot::Projectile(projectile_snapshot) => {
                object.object_type = ObjectType::Projectile;
                object.target = projectile_snapshot.target_object;
                object.target_location = Some(projectile_snapshot.target_position);
            }
            ObjectTypeSnapshot::Resource(resource_snapshot) => {
                object.object_type = if object.is_kind_of(KindOf::Resource)
                    || object.is_kind_of(KindOf::Harvestable)
                {
                    ObjectType::Supply
                } else {
                    ObjectType::Neutral
                };
                object.set_stored_supplies(resource_snapshot.amount);
            }
        }

        Ok(())
    }

    #[allow(dead_code)] // Save system: will be wired to full save/load integration
    pub(super) fn restore_object_references(
        &self,
        snapshot: &ObjectSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Rebuild the runtime-only pending command only after all object
        // snapshots exist.  A source-backed HDB channel may survive save/load
        // while approaching, unpacking, preparing, or packing; an absent or
        // dead target instead fails closed and cannot leave `IS_USING_ABILITY`
        // stuck on the restored source.
        let receiving_frame = game_logic.get_frame();
        if let Some(channel) = snapshot.hacker_disable_channel {
            let source_live = game_logic.host_object(snapshot.id).is_some_and(|source| {
                source.hacker_disable_channel == Some(channel)
                    && source.thing().template.hacker_disable_building.is_some()
                    && source.is_alive()
            });
            let target_live = game_logic
                .host_object(channel.target_id)
                .is_some_and(|target| target.is_alive());
            if source_live && target_live {
                game_logic.queue_pending_special_ability(
                    snapshot.id,
                    PendingSpecialAbility::HackerDisableBuilding {
                        target_id: channel.target_id,
                    },
                );
            } else if let Some((source, audio)) =
                game_logic.host_object_and_audio_events_mut(snapshot.id)
            {
                source.hacker_disable_channel = None;
                source.set_status_using_ability(false);
                source.clear_target(&mut crate::game_logic::ObjectAudio::queue(audio));
                if source.ai_state() == AIState::SpecialAbility {
                    source.set_ai_state(
                        AIState::Idle,
                        receiving_frame,
                        &mut crate::game_logic::ObjectAudio::queue(audio),
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn restore_all_players(
        &self,
        players: &[PlayerSnapshot],
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Local view selection belongs to the receiving session. The existing
        // wire is_human flag describes controller type, including remote humans.
        let local_player_id = game_logic
            .local_player_id()
            .filter(|id| players.iter().any(|saved| saved.id == *id))
            .or_else(|| {
                players
                    .iter()
                    .filter(|player| player.is_human)
                    .map(|player| player.id)
                    .min()
            });
        // PlayerList::xfer mutates the already-admitted Player roster. Retain
        // initFromDict facts absent from PlayerSnapshot; never run default-team
        // admission using a saved display label during restoration.
        let mut admitted = std::mem::take(game_logic.get_players_mut());
        game_logic.clear_all_players();
        for snap in players {
            let initialized = admitted.remove(&snap.id);
            let statistics = PlayerStatistics::from_snapshot_totals(
                snap.id,
                snap.statistics.units_built,
                snap.statistics.units_lost,
                snap.statistics.buildings_built,
                snap.statistics.buildings_lost,
                snap.statistics.resources_gathered,
            );

            let mut unlocked_sciences: std::collections::HashSet<String> =
                snap.tech_tree.unlocked_upgrades.iter().cloned().collect();
            unlocked_sciences.extend(snap.upgrades.iter().cloned());

            let mut queued_upgrades: HashSet<String> = snap
                .research_queue
                .iter()
                .filter(|name| !name.trim().is_empty())
                .cloned()
                .collect();
            queued_upgrades.extend(
                snap.tech_tree
                    .research_progress
                    .keys()
                    .filter(|name| !name.trim().is_empty())
                    .cloned(),
            );

            // C++ Player.cpp:2513-2539 addScience never sets m_cashBountyPercent.
            // Palace CashBountyPower modules re-apply after objects restore.
            let cash_bounty_percent = 0.0_f32;

            game_logic.get_players_mut().insert(
                snap.id,
                Player {
                    id: snap.id,
                    default_team_id: initialized.as_ref().and_then(|p| p.default_team_id),
                    team: snap.team,
                    name: snap.name.clone(),
                    general_name: String::new(),
                    resources: snap.resources,

                    power_available: snap.resources.power,
                    power_produced: 0,
                    power_consumed: 0,
                    power_production_adjustment: 0,
                    power_consumption_adjustment: 0,
                    income_accumulator: 0.0,
                    selected_objects: Vec::new(),
                    hotkey_squads: std::array::from_fn(|_| Vec::new()),
                    unlocked_sciences,
                    queued_upgrades,
                    is_human: snap.is_human,
                    is_alive: snap.is_active,
                    is_observer: initialized.as_ref().is_some_and(|p| p.is_observer),
                    did_preorder: initialized.as_ref().is_some_and(|p| p.did_preorder),
                    statistics,
                    academy_stats: game_engine::common::rts::academy_stats::AcademyStats::new(),
                    power_sabotaged_till_frame: 0,
                    color_rgb: initialized
                        .as_ref()
                        .map_or((200, 200, 200), |p| p.color_rgb),
                    color_night_rgb: initialized
                        .as_ref()
                        .map_or((200, 200, 200), |p| p.color_night_rgb),

                    start_position: initialized.as_ref().map_or(-1, |p| p.start_position),
                    alliance_team: initialized.as_ref().map_or(-1, |p| p.alliance_team),
                    cash_bounty_percent,
                    // Recomputed from owned CommandCenter / RadarVan on next
                    // update_player_radar residual pass (fail-closed restore).
                    radar_count: 0,
                    radar_disabled: false,
                    disable_proof_radar_count: 0,
                    logical_retaliation_mode_enabled: false,
                    // Pre-v10 fallback. C++ Player::xfer (Player.cpp:4268-4275)
                    // persists these; v10 `player_ranks` overwrites them after
                    // this constructor when the world tail is present.
                    rank_level: 1,
                    skill_points: 0,
                    science_purchase_points: 0,
                    skill_points_modifier: 1.0,
                    can_build_units: true,
                    can_build_base: true,
                    units_should_hunt: false,
                    list_in_score_screen: true,

                    kind_of_production_cost_changes: Vec::new(),
                    shared_special_power_cooldowns: std::collections::HashMap::new(),
                    authored_special_power_timers: std::collections::HashMap::new(),
                    // C++ Player::xfer m_upgradesCompleted. Stamp writes the name
                    // list onto snap.upgrades; apply also re-adds after host registry.
                    completed_upgrades: snap
                        .upgrades
                        .iter()
                        .filter(|name| !name.trim().is_empty())
                        .cloned()
                        .collect(),
                    resource_gathering: Default::default(),
                    map_side: initialized.map(|p| p.map_side).unwrap_or_default(),
                    team_relations: std::collections::BTreeMap::new(),
                    sciences_disabled: std::collections::HashSet::new(),
                    sciences_hidden: std::collections::HashSet::new(),
                    attacked_by: [false; crate::game_logic::Player::MAX_ATTACKED_BY_PLAYERS],
                    attacked_frame: 0,
                },
            );
        }
        game_logic.select_local_player(local_player_id);
        Ok(())
    }

    pub(super) fn restore_all_teams(
        &self,
        teams: &[TeamSnapshot],
        _game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Leftover Team::xfer latches (created/active/see_enemy/destroy_threshold
        // / generic-script flags). Must not call set_active(created=true).
        let _ = teams;
        Ok(())
    }

    pub(super) fn validate_terrain_snapshot(
        terrain_snapshot: &TerrainSnapshot,
    ) -> SaveLoadResult<Option<(i32, i32)>> {
        // The host's complete raw snapshot is distinct from Xfer's
        // prefix-copy format; validate it before touching the receiver.
        let raw_shape = if terrain_snapshot.logic_width == 0
            && terrain_snapshot.logic_height == 0
            && terrain_snapshot.logic_heights.is_empty()
        {
            None
        } else {
            let width = i32::try_from(terrain_snapshot.logic_width)
                .map_err(|_| SaveLoadError::Corrupted("terrain width exceeds source Int".into()))?;
            let height = i32::try_from(terrain_snapshot.logic_height).map_err(|_| {
                SaveLoadError::Corrupted("terrain height exceeds source Int".into())
            })?;
            if width <= 0
                || height <= 0
                || (width as usize).checked_mul(height as usize)
                    != Some(terrain_snapshot.logic_heights.len())
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid complete terrain byte grid".into(),
                ));
            }
            Some((width, height))
        };
        for (length, name) in [
            (terrain_snapshot.height_map.len(), "height"),
            (terrain_snapshot.passability_map.len(), "passability"),
        ] {
            if length > 0
                && (terrain_snapshot.width == 0
                    || terrain_snapshot.height == 0
                    || (terrain_snapshot.width as usize)
                        .checked_mul(terrain_snapshot.height as usize)
                        != Some(length))
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid terrain {name} grid"
                )));
            }
        }
        Ok(raw_shape)
    }

    pub(super) fn restore_terrain(
        &self,
        terrain_snapshot: &TerrainSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let raw_shape = Self::validate_terrain_snapshot(terrain_snapshot)?;
        if let Some((width, height)) = raw_shape {
            let mut terrain = game_logic
                .world_services
                .terrain()
                .write()
                .unwrap_or_else(|error| error.into_inner());
            // A detached load candidate has no installed native terrain visual.
            // Its bytes are published only through completed presentation data.
            terrain
                .try_restore_logic_height_map_with_effects(
                    width,
                    height,
                    &terrain_snapshot.logic_heights,
                    &mut || {},
                )
                .map_err(SaveLoadError::Corrupted)?;
        }
        game_logic.rebuild_receiving_partition_terrain();

        if terrain_snapshot.width == 0 || terrain_snapshot.height == 0 {
            return Ok(());
        }

        let expected_len =
            match (terrain_snapshot.width as usize).checked_mul(terrain_snapshot.height as usize) {
                Some(len) if len > 0 => len,
                _ => {
                    log::warn!(
                        "Skipping terrain restore due to invalid grid dimensions ({}x{})",
                        terrain_snapshot.width,
                        terrain_snapshot.height
                    );
                    return Ok(());
                }
            };

        if !terrain_snapshot.height_map.is_empty() {
            if terrain_snapshot.height_map.len() != expected_len {
                log::warn!(
                    "Skipping terrain height restore due to invalid snapshot payload ({}x{}, {} samples, expected {})",
                    terrain_snapshot.width,
                    terrain_snapshot.height,
                    terrain_snapshot.height_map.len(),
                    expected_len
                );
            } else if !game_logic.restore_terrain_heights_from_grid(
                terrain_snapshot.width,
                terrain_snapshot.height,
                &terrain_snapshot.height_map,
            ) {
                log::warn!(
                    "Skipping terrain height restore due to backend rejection ({}x{}, {} samples)",
                    terrain_snapshot.width,
                    terrain_snapshot.height,
                    terrain_snapshot.height_map.len()
                );
            }
        }

        if !terrain_snapshot.passability_map.is_empty() {
            if terrain_snapshot.passability_map.len() != expected_len {
                log::warn!(
                    "Skipping terrain passability restore due to invalid snapshot payload ({}x{}, {} cells, expected {})",
                    terrain_snapshot.width,
                    terrain_snapshot.height,
                    terrain_snapshot.passability_map.len(),
                    expected_len
                );
                return Ok(());
            }

            if !game_logic.restore_pathfinding_passability(
                terrain_snapshot.width,
                terrain_snapshot.height,
                &terrain_snapshot.passability_map,
            ) {
                log::warn!(
                    "Skipping terrain passability restore due to grid mismatch (snapshot {}x{}, map grid differs)",
                    terrain_snapshot.width,
                    terrain_snapshot.height
                );
            }
        }

        Ok(())
    }

    pub(super) fn restore_weather(
        &self,
        weather_snapshot: &WeatherSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        game_logic.set_weather_state(
            weather_snapshot.current_weather.clone(),
            weather_snapshot.weather_intensity,
            weather_snapshot.weather_duration,
            weather_snapshot.next_weather_change,
        );
        game_logic.set_weather_visible(weather_snapshot.visible);

        Ok(())
    }

    pub(super) fn restore_resource_manager(
        &self,
        resource_mgr_snapshot: &ResourceManagerSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let mut resource_ids: Vec<ObjectId> = game_logic
            .host_objects()
            .registered()
            .filter_map(|(id, object)| Self::is_resource_source_object(object).then_some(*id))
            .collect();
        resource_ids.sort();

        let mut used = std::collections::HashSet::new();
        for depot in &resource_mgr_snapshot.supply_deposits {
            let mut best: Option<(ObjectId, f32)> = None;
            for resource_id in &resource_ids {
                if used.contains(resource_id) {
                    continue;
                }
                let Some(object) = game_logic.host_object(*resource_id) else {
                    continue;
                };
                let dist_sq = object.get_position().distance_squared(depot.position);
                match best {
                    Some((_, best_dist)) if dist_sq >= best_dist => {}
                    _ => best = Some((*resource_id, dist_sq)),
                }
            }

            let Some((resource_id, _)) = best else {
                log::warn!(
                    "No resource object available while restoring supply depot at {:?}",
                    depot.position
                );
                continue;
            };

            used.insert(resource_id);

            {
                if !game_logic.set_registered_object_position_with_effects(
                    resource_id, depot.position, 0, &mut Default::default(),
                ) {
                    continue;
                }
                let Some(resource_obj) = game_logic.host_object_mut(resource_id) else {
                    continue;
                };
                resource_obj.set_stored_supplies(depot.amount);
                if resource_obj.object_type != ObjectType::Supply
                    && (resource_obj.is_kind_of(KindOf::Resource)
                        || resource_obj.is_kind_of(KindOf::Harvestable))
                {
                    resource_obj.object_type = ObjectType::Supply;
                }
            }

            for harvester_id in &depot.harvesters {
                if let Some(harvester) = game_logic.host_object_mut(*harvester_id) {
                    harvester.target = Some(resource_id);
                    if matches!(harvester.ai_state(), AIState::Idle | AIState::Moving) {
                        harvester.restore_ai_state(AIState::Gathering);
                    }
                }
            }
        }

        Ok(())
    }

    pub(super) fn restore_combat_tracker(
        &self,
        combat_tracker_snapshot: &CombatTrackerSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        for combat in &combat_tracker_snapshot.active_combats {
            if game_logic.host_object(combat.attacker).is_none()
                || game_logic.host_object(combat.target).is_none()
            {
                continue;
            }

            if let Some(attacker) = game_logic.host_object_mut(combat.attacker) {
                attacker.target = Some(combat.target);
                attacker.status.attacking = true;
                if matches!(attacker.ai_state(), AIState::Idle | AIState::Moving) {
                    attacker.restore_ai_state(AIState::Attacking);
                }
            }
        }

        let sim_time = game_logic.get_current_frame() as f32 / 30.0;
        for death in &combat_tracker_snapshot.recent_deaths {
            if death.death_time > sim_time {
                continue;
            }
            if let Some(object) = game_logic.host_object_mut(death.object_id) {
                object.status.destroyed = true;
                object.health.current = 0.0;
                object.restore_ai_state(AIState::Idle);
                object.target = None;
            }
        }

        Ok(())
    }

    pub(super) fn restore_special_power_strikes(
        &self,
        snapshot: &SpecialPowerStrikeRegistrySnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        game_logic
            .special_power_strikes_mut()
            .restore_from_snapshot_with_residuals(
                snapshot.next_id,
                snapshot.strikes.clone(),
                snapshot.next_radiation_id,
                snapshot.radiation_fields.clone(),
                snapshot.radiation_fields_spawned_total,
                snapshot.radiation_objects_spawned,
                snapshot.radiation_damage_applications_total,
                snapshot.next_toxin_id,
                snapshot.toxin_fields.clone(),
                snapshot.toxin_fields_spawned_total,
                snapshot.toxin_objects_spawned,
                snapshot.toxin_damage_applications_total,
                snapshot.next_orbit_id,
                snapshot.orbit_fields.clone(),
                snapshot.orbit_fields_spawned_total,
                snapshot.orbit_damage_applications_total,
                snapshot.next_beam_id,
                snapshot.beam_fields.clone(),
                snapshot.beam_fields_spawned_total,
                snapshot.beam_objects_spawned,
                snapshot.beam_damage_applications_total,
                snapshot.next_remnant_id,
                snapshot.remnant_fields.clone(),
                snapshot.remnant_fields_spawned_total,
                snapshot.remnant_objects_spawned,
                snapshot.remnant_damage_applications_total,
            );
        // Carpet and Anthrax transport/payload continuations survive
        // snapshots; their persisted live flags must keep suppressing the
        // registry blast. The remaining non-A10 flight ownership still falls
        // back here.
        game_logic
            .special_power_strikes_mut()
            .fail_live_delivery_ownership_back_to_registry();
        Ok(())
    }

    pub(super) fn restore_combat_particles(
        &self,
        snapshot: &CombatParticleRegistrySnapshot,
        attachments: &HashMap<u32, crate::game_logic::combat_particles::CombatParticleAttachment>,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let mut systems = snapshot.systems.clone();
        for system in &mut systems {
            system.attachment = attachments.get(&system.id).cloned();
        }
        game_logic
            .combat_particles_mut()
            .restore_from_snapshot(snapshot.next_id, systems)
            .map_err(SaveLoadError::Corrupted)?;
        Ok(())
    }

    pub(super) fn restore_host_upgrades(
        &self,
        snapshot: &HostUpgradeRegistrySnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        game_logic
            .host_upgrades_mut()
            .restore_from_snapshot(snapshot.next_id, snapshot.entries.clone());
        super::player_upgrade_persist::apply_from_live_registry(game_logic);
        Ok(())
    }

    /// Restore the serialized host skirmish-AI rows after players/objects are
    /// available. Accepted v23/v24 rows are authoritative even when empty;
    /// replacement also removes stale controllers from a populated receiver.
    pub(super) fn restore_ai_players(
        &self,
        ai_players_snapshot: &[AIPlayerSnapshot],
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        game_logic.restore_host_ai_players_from_save(ai_players_snapshot);
        Ok(())
    }

    // Historical full-AI restore sketch retained below for the unported
    // strategic/tactical planner objects.  The live host manager now restores
    // its bounded registered-player state above.
    // fn restore_ai_players(
    //     &self,
    //     ai_players_snapshot: &[AIPlayerSnapshot],
    //     game_logic: &mut GameLogic,
    // ) -> SaveLoadResult<()> {
    //     for ai_snapshot in ai_players_snapshot {
    //         let ai_player = game_logic.get_ai_player_mut(ai_snapshot.player_id)?;
    //
    //         ai_player.set_difficulty(&ai_snapshot.difficulty);
    //         ai_player.set_personality(&ai_snapshot.personality);
    //         ai_player.set_current_strategy(&ai_snapshot.current_strategy);
    //
    //         // Restore AI state components
    //         self.restore_ai_strategic_state(&ai_snapshot.strategic_state, ai_player)?;
    //         self.restore_ai_tactical_state(&ai_snapshot.tactical_state, ai_player)?;
    //         self.restore_ai_economic_state(&ai_snapshot.economic_state, ai_player)?;
    //     }
    //
    //     Ok(())
    // }

    // AI player strategic state restoration is disabled until AI state is wired into save/load.
    // fn restore_ai_strategic_state(
    //     &self,
    //     strategic_snapshot: &AIStrategicStateSnapshot,
    //     ai_player: &mut AIPlayer,
    // ) -> SaveLoadResult<()> {
    //     let strategic = ai_player.get_strategic_state_mut();
    //
    //     strategic.set_current_phase(&strategic_snapshot.current_phase);
    //
    //     for objective in &strategic_snapshot.objectives {
    //         strategic.add_objective(objective.clone());
    //     }
    //
    //     strategic.set_threat_assessment(strategic_snapshot.threat_assessment.clone());
    //
    //     Ok(())
    // }

    // AI player tactical state restoration is disabled until AI state is wired into save/load.
    // fn restore_ai_tactical_state(
    //     &self,
    //     tactical_snapshot: &AITacticalStateSnapshot,
    //     ai_player: &mut AIPlayer,
    // ) -> SaveLoadResult<()> {
    //     let tactical = ai_player.get_tactical_state_mut();
    //
    //     for group_snapshot in &tactical_snapshot.unit_groups {
    //         tactical.create_unit_group(
    //             group_snapshot.group_id,
    //             group_snapshot.units.clone(),
    //             &group_snapshot.role,
    //         );
    //     }
    //
    //     for attack_snapshot in &tactical_snapshot.active_attacks {
    //         tactical.register_attack(
    //             attack_snapshot.attack_id,
    //             attack_snapshot.target_position,
    //             attack_snapshot.assigned_groups.clone(),
    //         );
    //     }
    //
    //     Ok(())
    // }

    // AI player economic state restoration is disabled until AI state is wired into save/load.
    // fn restore_ai_economic_state(
    //     &self,
    //     economic_snapshot: &AIEconomicStateSnapshot,
    //     ai_player: &mut AIPlayer,
    // ) -> SaveLoadResult<()> {
    //     let economic = ai_player.get_economic_state_mut();
    //
    //     for priority in &economic_snapshot.build_priorities {
    //         economic.set_build_priority(priority.clone());
    //     }
    //
    //     economic.set_economic_focus(&economic_snapshot.economic_focus);
    //     economic.set_resource_allocation(economic_snapshot.resource_allocation.clone());
    //
    //     Ok(())
    // }

    /// C++ `OpenContain::xfer` (`OpenContain.cpp:1590`) persist the contain
    /// list. Host HUD / capacity use `BuildingData.garrisoned_units`, which
    /// is a live mirror of `Object.occupants` and must be rebuilt on load.
    pub(super) fn rebuild_garrisoned_units_from_occupants(object: &mut Object) {
        if object.building_data.is_none() {
            if object.object_type != ObjectType::Building {
                return;
            }
            let building_type = BuildingType::from_template_name(&object.template_name);
            object.building_data = Some(BuildingData::new(building_type));
        }
        if let Some(building) = object.building_data.as_mut() {
            building.garrisoned_units = object.occupants.clone();
        }
    }

    /// C++ `Object::xfer` (`Object.cpp:4068`) `m_name` and
    /// `AIUpdateInterface::xfer` (`AIUpdate.cpp:5015-5019`) guard anchors.
    pub(super) fn restore_object_instance_guards(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let mut seen = HashSet::new();
        for entry in &snapshot.object_instance_guards {
            if !seen.insert(entry.object_id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "Duplicate ObjectInstanceGuard snapshot for object {}",
                    entry.object_id
                )));
            }
            let Some(object) = game_logic.host_objects_mut().get_mut(&entry.object_id) else {
                log::warn!(
                    "ObjectInstanceGuard snapshot references missing object {}",
                    entry.object_id
                );
                continue;
            };
            object.name = entry.instance_name.clone();
            // Direct field writes: `set_guard_position` / `set_guard_target`
            // would overwrite independently restored AIState.
            object.restore_raw_guard_position(entry.guard_position);
            object.restore_raw_guard_target(entry.guard_target);
            object.guard_radius = entry.guard_radius;
            object.guard_mode = entry.guard_mode;
        }
        Ok(())
    }

    pub(super) fn sync_all_garrisoned_units_from_occupants(&self, game_logic: &mut GameLogic) {
        let ids: Vec<ObjectId> = game_logic
            .host_objects()
            .registered_keys()
            .copied()
            .collect();
        for id in ids {
            if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
                Self::rebuild_garrisoned_units_from_occupants(object);
            }
        }
    }
}

#[cfg(test)]
mod admission_lifetime_tests {
    use super::*;

    fn world() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("RestoreAdmissionOwner");
        template.set_health(100.);
        world
            .templates
            .insert(template.name.clone(), template.clone());
        let id = ObjectId(717);
        world.add_object(Object::new(template, id, Team::USA));
        (world, id)
    }

    #[test]
    fn whole_restore_rejects_pending_receiver_before_clearing_any_old_lifetime() {
        let (source, id) = world();
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let (mut receiver, _) = world();
        let (peer, _) = world();
        receiver.frame = 919;
        receiver.destroy_object(id);
        let before_queue =
            bincode_legacy::serialize(&receiver.pending_object_removal_snapshot()).unwrap();
        let before_generation = receiver.host_object(id).unwrap().visual_object_generation;
        let before_order = receiver.objects.ordered_ids().to_vec();
        let before_audio = receiver.queued_audio_events.len();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .unwrap_err();
        assert!(error.to_string().contains("retirement must finish"));
        assert_eq!(receiver.frame, 919);
        assert_eq!(receiver.objects.ordered_ids(), before_order);
        assert_eq!(
            receiver.host_object(id).unwrap().visual_object_generation,
            before_generation
        );
        assert!(receiver.host_object(id).unwrap().status.destroyed);
        assert_eq!(receiver.queued_audio_events.len(), before_audio);
        assert_eq!(
            bincode_legacy::serialize(&receiver.pending_object_removal_snapshot()).unwrap(),
            before_queue
        );
        assert!(!peer.host_object(id).unwrap().status.destroyed);
        receiver.process_destroy_list();
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .unwrap();
        assert!(receiver.host_object(id).is_some());
    }

    #[test]
    fn typed_object_module_admission_rejects_invalid_ai_ownership_before_replacement() {
        let (source, id) = world();
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let valid_bytes = snapshot.to_bytes().unwrap();
        let (mut receiver, _) = world();
        receiver.frame = 421;
        let before_generation = receiver.host_object(id).unwrap().visual_object_generation;
        let before_order = receiver.objects.ordered_ids().to_vec();
        let before_audio = receiver.queued_audio_events.len();

        for (foreign_tag, expected_error) in [
            (None, "lacks ReceivingBaseAI owner"),
            (Some("ForeignAI"), "duplicate or foreign ReceivingBaseAI key"),
        ] {
            let mut malformed = WorldSnapshot::from_bytes(&valid_bytes).unwrap();
            let modules = &mut malformed.objects.get_mut(&id).unwrap().modules;
            if let Some(tag) = foreign_tag {
                let duplicate = modules["ReceivingBaseAI"].clone();
                modules.insert(tag.into(), duplicate);
            } else {
                assert!(modules.remove("ReceivingBaseAI").is_some());
            }
            let bytes = bincode_legacy::serialize(&malformed).unwrap();
            let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
            let error = builder
                .restore_from_snapshot(&decoded, &mut receiver)
                .unwrap_err();
            assert!(error.to_string().contains(expected_error), "{error}");
            assert_eq!(receiver.frame, 421);
            assert_eq!(receiver.objects.ordered_ids(), before_order);
            assert_eq!(
                receiver.host_object(id).unwrap().visual_object_generation,
                before_generation
            );
            assert_eq!(receiver.queued_audio_events.len(), before_audio);
        }

        let decoded = WorldSnapshot::from_bytes(&valid_bytes).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut receiver)
            .unwrap();
        assert_eq!(receiver.frame, source.frame);
        assert_eq!(receiver.objects.ordered_ids(), source.objects.ordered_ids());
    }

    #[test]
    fn malformed_roster_identity_and_direct_row_collision_reject_before_admission_effects() {
        let (source, id) = world();
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let (mut receiver, _) = world();
        receiver.frame = 421;
        let before_generation = receiver.host_object(id).unwrap().visual_object_generation;
        let before_audio = receiver.queued_audio_events.len();
        let mut before_templates: Vec<_> = receiver.templates.keys().cloned().collect();
        before_templates.sort();
        let mut row = snapshot.objects[&id].clone();
        row.template_name = "MissingTemplateShouldNotBeAdmitted".into();
        let error = builder.restore_object(&row, &mut receiver).unwrap_err();
        assert!(error.to_string().contains("occupied"));
        snapshot.objects.get_mut(&id).unwrap().id = ObjectId(999);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .unwrap_err();
        assert!(error.to_string().contains("roster key"));
        assert_eq!(receiver.frame, 421);
        assert_eq!(
            receiver.host_object(id).unwrap().visual_object_generation,
            before_generation
        );
        assert_eq!(receiver.queued_audio_events.len(), before_audio);
        let mut after_templates: Vec<_> = receiver.templates.keys().cloned().collect();
        after_templates.sort();
        assert_eq!(before_templates, after_templates);
        assert!(receiver.pending_object_removal_snapshot().is_empty());
    }
}
