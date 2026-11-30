//! WorldSnapshot Snapshot trait (crc / xfer / load_post_process).

use super::xfer_helpers::{
    default_ai_economic_state, default_ai_strategic_state, default_ai_tactical_state,
    default_object_snapshot, default_player_snapshot, xfer_serde_blob, xfer_vec_default,
};
use super::*;
use crate::game_logic::*;
use crate::save_load::{SaveLoadError, SaveLoadResult, Xfer, XferData, XferMode};
use gamelogic::system::shroud_manager::ShroudSnapshot;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

// Implement Snapshot trait for WorldSnapshot
impl Snapshot for WorldSnapshot {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        // Light CRC - just check critical values
        self.version.xfer(xfer)?;
        self.frame_number.xfer(xfer)?;
        self.random_seed.xfer(xfer)?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("WorldSnapshot")?;

        xfer.xfer_marker_label("Version")?;
        // A direct Xfer stream is positional and marker labels write no bytes.
        // Reject an invalid writer before emitting a partial record; on load,
        // validate immediately after the raw u32 and before timestamp/object
        // payload bytes can be consumed under the wrong layout.
        if xfer.get_mode() != XferMode::Load {
            validate_direct_world_snapshot_version(self.version)?;
            validate_world_path_links(self)?;
            self.pending_combat.validate_launch_transforms().map_err(SaveLoadError::Corrupted)?;
            // The legacy completion editor is byte-positional. Materialize the
            // typed records once at this legacy direct-Xfer boundary, run the
            // same validation/migration, then immediately repartition the
            // bytes so schema 65 stores typed records/footers plus remaining
            // footer bytes.
            let mut lifecycle_bytes = self.lifecycle_records.to_legacy_bytes()?;
            lifecycle_bytes.extend_from_slice(&self.lifecycle_tail);
            super::object_module_xfer_persist::upgrade_completion_capsule_for_save(
                &mut lifecycle_bytes,
                self.version,
                &self.objects,
                &self.special_power_strikes,
            )?;
            let (records, prefix_len) =
                super::lifecycle_records::LifecycleRecordSnapshots::from_legacy_bytes_at_frame(
                    &lifecycle_bytes,
                    self.frame_number as u32,
                )?;
            lifecycle_bytes.drain(..prefix_len);
            self.lifecycle_records = records;
            self.lifecycle_tail = lifecycle_bytes;
            // A detached legacy GOTS capsule is lifted once at this boundary;
            // schema-65 writers emit the typed continuation instead.
            super::lifecycle_footers::LifecycleFooterSnapshots::migrate_garrison_team_identity_from_legacy_tail(
                &mut self.lifecycle_tail,
                &mut self.lifecycle_footers,
            )?;
            if self.version >= WORLD_SNAPSHOT_GARRISON_TEAM_VERSION
                && self.lifecycle_footers.garrison_team_identity.is_none()
            {
                return Err(SaveLoadError::Corrupted(
                    "version-36+ save is missing its framed original Garrison Team identity continuation"
                        .into(),
                ));
            }
            // Upgrade and GOTS state precedes APRO, particle, and CPAD footers.
            self.version = WORLD_SNAPSHOT_DIRECT_XFER_VERSION;
        }
        self.version.xfer(xfer)?;
        if xfer.get_mode() == XferMode::Load {
            validate_direct_world_snapshot_version(self.version)?;
            // The separate named GhostObject block is never part of this
            // direct GameLogic stream; retain no companion from a prior load.
            self.w3d_ghost_archive = None;
            self.particle_system_archive = None;
        }

        xfer.xfer_marker_label("Timestamp")?;
        let duration = self
            .timestamp
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let mut secs = duration.as_secs();
        let mut nanos = duration.subsec_nanos();
        xfer.xfer_u64(&mut secs)?;
        xfer.xfer_u32(&mut nanos)?;
        self.timestamp = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::new(secs, nanos);

        xfer.xfer_marker_label("FrameNumber")?;
        self.frame_number.xfer(xfer)?;

        xfer.xfer_marker_label("RandomSeed")?;
        self.random_seed.xfer(xfer)?;

        xfer.xfer_marker_label("Objects")?;
        let mut len = self.objects.len() as u32;
        xfer.xfer_u32(&mut len)?;
        if xfer.get_mode() == XferMode::Load {
            self.objects.clear();
            for _ in 0..len {
                let mut id = ObjectId(0);
                id.xfer(xfer)?;
                let mut obj = default_object_snapshot();
                obj.xfer(xfer)?;
                self.objects.insert(id, obj);
            }
        } else {
            for (id, obj) in &mut self.objects {
                let mut id_copy = *id;
                id_copy.xfer(xfer)?;
                obj.xfer(xfer)?;
            }
        }

        xfer.xfer_marker_label("Players")?;
        xfer_vec_default(xfer, &mut self.players, default_player_snapshot())?;

        xfer.xfer_marker_label("Teams")?;
        xfer_vec_default(
            xfer,
            &mut self.teams,
            TeamSnapshot {
                team: Team::Neutral,
                players: Vec::new(),
                allied_teams: Vec::new(),
                is_defeated: false,
                shared_vision: false,
                shared_control: false,
            },
        )?;

        xfer.xfer_marker_label("Terrain")?;
        self.terrain.xfer(xfer)?;

        xfer.xfer_marker_label("Weather")?;
        self.weather.xfer(xfer)?;

        xfer.xfer_marker_label("ResourceManager")?;
        self.resource_manager.xfer(xfer)?;

        xfer.xfer_marker_label("CombatTracker")?;
        self.combat_tracker.xfer(xfer)?;

        xfer.xfer_marker_label("ExperienceTracker")?;
        self.experience_tracker.xfer(xfer)?;

        xfer.xfer_marker_label("PathfindingCache")?;
        self.pathfinding_cache.xfer(xfer)?;

        xfer.xfer_marker_label("AIPlayers")?;
        xfer_vec_default(
            xfer,
            &mut self.ai_players,
            AIPlayerSnapshot {
                player_id: 0,
                difficulty: String::new(),
                personality: String::new(),
                current_strategy: String::new(),
                is_active: true,
                base_center: None,
                base_center_set: false,
                base_radius: 0.0,
                activity_count: 0,
                strategic_state: default_ai_strategic_state(),
                tactical_state: default_ai_tactical_state(),
                economic_state: default_ai_economic_state(),
            },
        )?;

        xfer.xfer_marker_label("GlobalAIState")?;
        self.global_ai_state.xfer(xfer)?;

        // Residual: host superweapon strike queue + combat particle registry.
        // Appended after GlobalAIState so earlier Xfer layouts stay stable until
        // a save that writes these markers. Empty defaults on missing streams
        // are handled by callers using Default; binary Xfer always pairs them.
        xfer.xfer_marker_label("SpecialPowerStrikes")?;
        self.special_power_strikes.xfer(xfer)?;

        xfer.xfer_marker_label("CombatParticles")?;
        self.combat_particles.xfer(xfer)?;

        xfer.xfer_marker_label("HostUpgrades")?;
        self.host_upgrades.xfer(xfer)?;

        xfer.xfer_marker_label("NextWeaponDischargeSequence")?;
        xfer.xfer_u64(&mut self.next_weapon_discharge_sequence)?;
        if xfer.get_mode() == XferMode::Load {
            // Sequence zero is reserved only for an Object's unseen
            // discharge marker; the world counter always denotes the next
            // usable sequence.
            self.next_weapon_discharge_sequence = self
                .next_weapon_discharge_sequence
                .max(default_next_weapon_discharge_sequence());
        }
        xfer.xfer_marker_label("ClientDrawables")?;
        self.client_drawables.xfer(xfer)?;

        xfer.xfer_marker_label("PlayerTemplateBindings")?;
        xfer_vec_default(
            xfer,
            &mut self.player_template_bindings,
            PlayerTemplateBindingSnapshot {
                player_id: 0,
                template_name: String::new(),
                template_index: 0,
            },
        )?;

        xfer.xfer_marker_label("Shroud")?;
        self.shroud.xfer(xfer)?;

        xfer.xfer_marker_label("Lifecycle")?;
        xfer_serde_blob(xfer, &mut self.lifecycle)?;
        xfer.xfer_marker_label("CameraContinuation")?;
        xfer_serde_blob(xfer, &mut self.camera_continuation)?;
        xfer.xfer_marker_label("LifecycleTail")?;
        super::xfer_helpers::xfer_vec_u8(xfer, &mut self.lifecycle_tail)?;

        xfer.xfer_marker_label("PlayerRanks")?;
        xfer_vec_default(
            xfer,
            &mut self.player_ranks,
            PlayerRankSnapshot {
                player_id: 0,
                rank_level: 1,
                skill_points: 0,
                science_purchase_points: 0,
            },
        )?;

        xfer.xfer_marker_label("ObjectInstanceGuards")?;
        xfer_vec_default(
            xfer,
            &mut self.object_instance_guards,
            ObjectInstanceGuardSnapshot {
                object_id: ObjectId(0),
                instance_name: String::new(),
                guard_position: None,
                guard_target: None,
                guard_radius: 0.0,
                guard_mode: GuardMode::Normal,
            },
        )?;

        xfer.xfer_marker_label("OverchargeActive")?;
        xfer_vec_default(
            xfer,
            &mut self.overcharge_active,
            ObjectOverchargeSnapshot {
                object_id: ObjectId(0),
                overcharge_enabled: false,
            },
        )?;

        xfer.xfer_marker_label("CiaIntelligence")?;
        self.cia_intelligence.xfer(xfer)?;
        xfer.xfer_marker_label("VisionSpied")?;
        xfer_vec_default(
            xfer,
            &mut self.vision_spied,
            ObjectVisionSpiedSnapshot {
                object_id: ObjectId(0),
                vision_spied_mask: 0,
                vision_spied_by: Vec::new(),
            },
        )?;
        xfer.xfer_marker_label("BuilderTasks")?;
        xfer_vec_default(
            xfer,
            &mut self.builder_tasks,
            ObjectBuilderTaskSnapshot {
                object_id: ObjectId(0),
                builder_id: None,
            },
        )?;
        xfer.xfer_marker_label("SellList")?;
        xfer_vec_default(
            xfer,
            &mut self.sell_list,
            SellListEntrySnapshot {
                object_id: ObjectId(0),
                sell_frame: 0,
            },
        )?;

        xfer.xfer_marker_label("ObjectPersist")?;
        xfer_vec_default(
            xfer,
            &mut self.object_persist,
            ObjectPersistTailSnapshot {
                object_id: ObjectId(0),
                sole_healing_benefactor: None,
                sole_healing_benefactor_expiration_frame: 0,
                contained_by_frame: None,
                original_team: None,
                original_garrison_player_id: None,
                formation_id: 0,
                formation_offset: [0.0, 0.0],
                stealth_opacity: 1.0,
                terrain_decal_type: 8,
                terrain_decal_size: 0.0,
            },
        )?;
        xfer.xfer_marker_label("ClientDrawableVisuals")?;
        xfer_vec_default(
            xfer,
            &mut self.client_drawable_visuals,
            ClientDrawableVisualSnapshot {
                object_id: 0,
                draw_module_index: 0,
                hidden: false,
                hidden_by_stealth: false,
                stealth_opacity: 1.0,
                effective_opacity: 1.0,
                loco_pitch: 0.0,
                loco_roll: 0.0,
                expiration_date: 0,
                terrain_decal: 8,
                sub_object_visibility: Default::default(),
            },
        )?;

        xfer.xfer_marker_label("PlayerEnergy")?;
        xfer_vec_default(
            xfer,
            &mut self.player_energy,
            PlayerEnergySnapshot {
                player_id: 0,
                power_sabotaged_till_frame: 0,
            },
        )?;

        xfer.xfer_marker_label("ObjectTriggers")?;
        xfer_vec_default(
            xfer,
            &mut self.object_triggers,
            ObjectTriggerPersistSnapshot {
                object_id: ObjectId(0),
                i_x: 0,
                i_y: 0,
                entered_or_exited_frame: 0,
                slots: Vec::new(),
            },
        )?;

        xfer.xfer_marker_label("ScoringEnabled")?;
        xfer.xfer_bool(&mut self.is_scoring_enabled)?;
        xfer.xfer_marker_label("LimitSuperweapons")?;
        xfer.xfer_bool(&mut self.limit_superweapons)?;
        xfer.xfer_marker_label("CaveSystem")?;
        xfer_serde_blob(xfer, &mut self.cave_system)?;
        xfer.xfer_marker_label("TunnelNetwork")?;
        xfer_serde_blob(xfer, &mut self.tunnel_network)?;
        xfer.xfer_marker_label("AirfieldParking")?;
        xfer_serde_blob(xfer, &mut self.airfield_parking)?;

        xfer.xfer_marker_label("PersistV18")?;
        xfer_serde_blob(xfer, &mut self.persist_v18)?;
        xfer.xfer_marker_label("ObjectExperienceTrackers")?;
        xfer_serde_blob(xfer, &mut self.object_experience_trackers)?;

        xfer.xfer_marker_label("ObjectCommandSets")?;
        xfer_vec_default(
            xfer,
            &mut self.object_command_sets,
            ObjectCommandSetSnapshot::default(),
        )?;

        xfer.xfer_marker_label("ObjectDisguises")?;
        xfer_vec_default(
            xfer,
            &mut self.object_disguises,
            ObjectDisguiseSnapshot::default(),
        )?;

        // v22 tail: the driving instance's RNG state capsule plus the exact
        // next-object-ID counter. Positional record: six raw u32 words
        // then the counter, matching the bincode field order.
        xfer.xfer_marker_label("LogicRngSeedWords")?;
        for word in &mut self.logic_rng_seed_words {
            xfer.xfer_u32(word)?;
        }
        xfer.xfer_marker_label("NextObjectID")?;
        xfer.xfer_u32(&mut self.next_object_id)?;

        xfer.xfer_marker_label("PendingCombat")?;
        super::world_codec::xfer_pending_combat(xfer, &mut self.pending_combat)?;
        xfer.xfer_marker_label("AudioPolicy")?;
        xfer.xfer_u8(&mut self.audio_policy.version)?;
        xfer_serde_blob(xfer, &mut self.audio_policy.policy)?;
        self.audio_policy.validate()?;

        xfer.xfer_marker_label("DynamicDebrisGenerations")?;
        xfer.xfer_u32(&mut self.dynamic_debris_generations)?;

        xfer.xfer_marker_label("LifecycleRecords")?;
        xfer_serde_blob(xfer, &mut self.lifecycle_records)?;
        xfer.xfer_marker_label("LifecycleFooters")?;
        xfer_serde_blob(xfer, &mut self.lifecycle_footers)?;

        if self.version >= 36 {
            xfer.xfer_marker_label("GarrisonOriginalTeamInstances")?;
            xfer_vec_default(
                xfer,
                &mut self.garrison_original_team_instances,
                ObjectGarrisonOriginalTeamSnapshot {
                    object_id: ObjectId(0),
                    team_instance_id: 0,
                    team_instance_name: String::new(),
                },
            )?;
        } else if xfer.get_mode() == XferMode::Load {
            self.garrison_original_team_instances.clear();
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> SaveLoadResult<()> {
        // Rebuild any transient state after loading
        // Reconnect object references, rebuild caches, etc.
        Ok(())
    }
}
