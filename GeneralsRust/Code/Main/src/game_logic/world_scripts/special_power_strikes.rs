//! Host scripts `impl GameLogic` — `special_power_strikes`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! queue/update special power strikes / field effects
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// Queue a host residual superweapon strike from DoSpecialPower.
    /// Returns strike id when the power maps to a supported residual kind.
    /// Residual A10 science tier stored on a queued/completed strike.
    /// Residual CarpetBomb faction tier stored on a queued/completed strike.
    pub fn special_power_strike_carpet_tier(
        &self,
        strike_id: u32,
    ) -> Option<crate::game_logic::special_power_strikes::CarpetBombFactionTier> {
        self.special_power_strikes
            .get(strike_id)
            .map(|s| s.carpet_tier)
    }

    pub fn special_power_strike_a10_tier(
        &self,
        strike_id: u32,
    ) -> Option<crate::game_logic::special_power_strikes::A10StrikeScienceTier> {
        self.special_power_strikes
            .get(strike_id)
            .map(|s| s.a10_tier)
    }

    pub fn queue_special_power_strike(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.queue_special_power_strike_with_effects(
            power,
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_special_power_strike_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::special_power_strikes::{
            A10StrikeScienceTier, ArtilleryBarrageScienceTier, HostStrikePhase,
            HostSuperweaponKind, ScudStormAnthraxTier, SpectreGunshipScienceTier,
        };
        let kind = HostSuperweaponKind::from_command_power(power)?;
        // C++ ObjectCreationList.cpp:163-195 — an authored pad delivers the
        // strike through its own receiving Attack nuggets.
        let authored_scud = kind == HostSuperweaponKind::ScudStorm
            && self
                .objects
                .get(&source_object)
                .is_some_and(|object| {
                    object.get_template().receiving_object_definition.is_some()
                });
        let source_team = self
            .objects
            .get(&source_object)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        // C++ ParticleUplinkCannonUpdate uses the firing object's module data.
        // The queued strike and its beam retain those rules after source retirement.
        let uplink_settings = if kind == HostSuperweaponKind::ParticleCannon {
            self.objects
                .get(&source_object)
                .and_then(|object| object.get_template().particle_uplink_settings())
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let frame = self.frame;
        // C++ OCLSpecialPower::findOCL: getObject()->getControllingPlayer()->hasScience.
        // Never union same-faction allies or USA-vs-USA opponents.
        let sciences: Vec<String> = self
            .objects
            .get(&source_object)
            .and_then(|obj| self.player_owner_for_host_object(obj))
            .and_then(|pid| self.get_player(pid))
            .map(|p| p.unlocked_sciences.iter().cloned().collect())
            .unwrap_or_default();
        // ArtilleryBarrage FormationSize residual from unlocked SCIENCE_ArtilleryBarrage1/2/3.
        let artillery_tier = if kind == HostSuperweaponKind::ArtilleryBarrage {
            ArtilleryBarrageScienceTier::highest_from_sciences(sciences.iter().map(|s| s.as_str()))
        } else {
            ArtilleryBarrageScienceTier::Level1
        };
        // SpectreGunship OrbitTime residual from unlocked SCIENCE_SpectreGunship1/2/3.
        let spectre_tier = if kind == HostSuperweaponKind::SpectreGunship {
            SpectreGunshipScienceTier::highest_from_sciences(sciences.iter().map(|s| s.as_str()))
        } else {
            SpectreGunshipScienceTier::Level2
        };
        // ScudStorm anthrax-upgrade residual from unlocked Anthrax Beta/Gamma.
        let scud_anthrax_tier = if kind == HostSuperweaponKind::ScudStorm {
            ScudStormAnthraxTier::highest_from_upgrades(sciences.iter().map(|s| s.as_str()))
        } else {
            ScudStormAnthraxTier::Base
        };
        // A10 FormationSize residual from unlocked SCIENCE_A10ThunderboltMissileStrike1/2/3.
        let a10_tier = if kind == HostSuperweaponKind::A10Strike {
            A10StrikeScienceTier::highest_from_sciences(sciences.iter().map(|s| s.as_str()))
        } else {
            A10StrikeScienceTier::Level1
        };
        // Authored SCUD dispatches an AI order now; its weapon owns all
        // later effects. Completed = dispatch recorded, no registry impact.
        let id = self.special_power_strikes.queue_with_all_tiers_and_random(
            kind,
            source_object,
            source_team,
            target_position,
            frame,
            artillery_tier,
            spectre_tier,
            scud_anthrax_tier,
            a10_tier,
            if authored_scud {
                HostStrikePhase::Completed
            } else {
                HostStrikePhase::Queued
            },
            kind == HostSuperweaponKind::ArtilleryBarrage,
            &self.logic_random,
        );
        if kind == HostSuperweaponKind::ParticleCannon
            && let Some(strike) = self.special_power_strikes.get_mut(id)
        {
            strike.uplink_settings = uplink_settings;
        }
        // C++ ParticleUplinkCannonUpdate.cpp:260-268: !COMMAND_FIRED_BY_SCRIPT
        // arms m_manualTargetMode so the live beam holds the click.
        if kind == HostSuperweaponKind::ParticleCannon {
            let fired_by_script = self
                .special_power_strikes
                .take_script_fired_special_power(source_object);
            let waypoint_id = self
                .special_power_strikes
                .take_scripted_waypoint_special_power(source_object);
            if let Some(wid) = waypoint_id {
                let waypoint_override = {
                    let owner = self.world_services.terrain();
                    let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
                    crate::game_logic::special_power_strikes::particle_waypoint_initial_override(
                        terrain.waypoints(),
                        &self.logic_random,
                        wid,
                    )
                };
                if let Some(strike) = self.special_power_strikes.get_mut(id) {
                    strike.scripted_waypoint_mode = true;
                    let (next_id, next_pos) = waypoint_override.unwrap_or((wid, target_position));
                    strike.next_dest_waypoint_id = next_id;
                    strike.waypoint_override = next_pos;
                }
            } else if !fired_by_script {
                if let Some(strike) = self.special_power_strikes.get_mut(id) {
                    strike.manual_beam_hold = true;
                }
            }
        }
        // C++ SpectreGunshipUpdate.cpp:532 PLAYER_HUMAN disables wide auto-acquire.
        // Host residual: local player is human; unmapped owner fail-closed (no wide).
        if kind == HostSuperweaponKind::SpectreGunship {
            let controller_is_ai = self
                .objects
                .get(&source_object)
                .and_then(|obj| self.player_owner_for_host_object(obj))
                .map(|pid| !self.is_local_player(pid))
                .unwrap_or(false);
            if controller_is_ai {
                self.special_power_strikes
                    .note_spectre_ai_controller(source_object);
            }
        }

        // C++ OCL DeliveryDecal via RadiusDecalUpdate on SCUD Storm host.
        if kind == HostSuperweaponKind::ScudStorm && !authored_scud {
            let _ = self.create_delivery_radius_decal_with_effects(
                source_object,
                target_position,
                0.0,
                effects,
            );
        }
        // C++ SpectreGunshipDeploymentUpdate::initiateIntent residual: the
        // first passing deployment module spawns its GunshipTemplateName and
        // OrbitTime (AirF_AmericaJetSpectreGunship1/2/3 per science tier;
        // vanilla Solo 15000 ms).
        if kind == HostSuperweaponKind::SpectreGunship {
            let _ = self.initiate_spectre_gunship_deployment_with_tier_with_effects(
                source_object,
                target_position,
                spectre_tier,
                effects,
            );
        }
        // C++ OCLSpecialPower::doSpecialPowerAtLocation → ObjectCreationList::create.
        // Dedicated flight spawners already create the DeliverPayload transport
        // (A10 / Daisy / MOAB / Anthrax). Calling execute_ocl here doubled the jets.
        if !matches!(
            kind,
            HostSuperweaponKind::A10Strike
                | HostSuperweaponKind::DaisyCutter
                | HostSuperweaponKind::AnthraxBomb
        ) {
            if let Some(tmpl) =
                crate::game_logic::host_ocl_special_power::special_power_template_for_host_kind(
                    kind.label(),
                )
            {
                let _ = self.execute_ocl_special_power_with_effects(
                    tmpl,
                    source_object,
                    target_position,
                    effects,
                );
            }
        }
        // C++ CarpetBomb DeliverPayload residual (B52/AirF/China + staggered drops).
        let carpet_flight_tier = if kind == HostSuperweaponKind::CarpetBomb {
            use crate::command_system::SpecialPowerType;
            use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
            Some(
                if matches!(
                    *power,
                    SpecialPowerType::EarlyChinaCarpetBomb | SpecialPowerType::NukeChinaCarpetBomb
                ) {
                    CarpetBombFactionTier::China
                } else if matches!(*power, SpecialPowerType::AirForceCarpetBomb) {
                    CarpetBombFactionTier::AirForce
                } else {
                    CarpetBombFactionTier::highest_from_team_and_sciences(
                        source_team,
                        sciences.iter().map(|s| s.as_str()),
                    )
                },
            )
        } else {
            None
        };
        if let Some(tier) = carpet_flight_tier {
            // C++ one CarpetBombWeapon per drop. Flight leftover owns the blast.
            if self
                .spawn_carpet_bomb_flight_with_effects(
                    source_object,
                    target_position,
                    tier,
                    effects,
                )
                .is_some()
            {
                if let Some(s) = self.special_power_strikes.get_mut(id) {
                    s.live_carpet_delivery = true;
                }
            }
        }
        // C++ DeliverPayload carriers own artillery release.
        if kind == HostSuperweaponKind::ArtilleryBarrage {
            let _ = self.spawn_artillery_barrage_flight_with_effects(
                source_object,
                target_position,
                artillery_tier,
                Some(id),
                effects,
            );
        }
        // C++ A10Thunderbolt DeliverPayload residual (jet + staggered missiles).
        if kind == HostSuperweaponKind::A10Strike {
            if self
                .spawn_a10_strike_flight_for_strike_with_effects(
                    source_object,
                    target_position,
                    a10_tier,
                    id,
                    effects,
                )
                .is_some()
            {
                if let Some(s) = self.special_power_strikes.get_mut(id) {
                    s.live_a10_delivery = true;
                }
            }
        }
        // C++ DaisyCutter / MOAB DeliverPayload residual (B52 or JetB3 + bomb).
        // C++ OCLSpecialPower::findOCL: first owned UpgradeOCL science wins.
        // SCIENCE_MOAB (Upgrade_AmericaMOAB) → SUPERWEAPON_MOAB on the same
        // SPECIAL_DAISY_CUTTER button. FuelAirBomb is that same template, not a
        // separate MOAB command.
        if kind == HostSuperweaponKind::DaisyCutter {
            use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
            let tmpl =
                crate::game_logic::host_ocl_special_power::special_power_template_for_host_kind(
                    kind.label(),
                )
                .unwrap_or("SuperweaponDaisyCutter");
            let plan = self.plan_ocl_special_power(tmpl, source_object, target_position);
            let tier = plan
                .as_ref()
                .map(|p| DaisyFlightPayloadTier::from_ocl_name(&p.ocl_name))
                .unwrap_or(DaisyFlightPayloadTier::DaisyCutter);
            let _ = self.spawn_daisy_cutter_flight_with_effects(
                source_object,
                target_position,
                tier,
                effects,
            );
        }
        // C++ AnthraxBomb DeliverPayload residual (GLAJetCargoPlane + bomb).
        // C++ one FireWeaponWhenDead — flight leftover owns the blast + toxin.
        if kind == HostSuperweaponKind::AnthraxBomb {
            // An authored (bound) source owns its OCL outcome even when the
            // module resolves no flight — marking live also suppresses the
            // invented click blast for that authored no-op.
            let authored = self
                .objects
                .get(&source_object)
                .is_some_and(|o| o.thing().template.receiving_object_definition.is_some());
            let launched = self
                .spawn_anthrax_bomb_flight_with_effects(source_object, target_position, effects)
                .is_some();
            if (authored || launched)
                && let Some(s) = self.special_power_strikes.get_mut(id)
            {
                s.live_anthrax_delivery = true;
            }
        }
        // C++ OCL FireWeaponNugget / AttackNugget residual (Neutron / Cruise / ScudStorm).
        // Authored ScudStorm pads consume their own receiving Attack nuggets.
        if authored_scud {
            self.execute_receiving_scud_attack(source_object, target_position, effects);
        } else if let Some(nugget) =
            crate::game_logic::host_ocl_fire_weapon_attack::ocl_nugget_for_host_kind(kind.label())
        {
            use crate::game_logic::host_ocl_fire_weapon_attack::OclNuggetKind;
            match nugget {
                OclNuggetKind::FireWeapon(ocl) => {
                    let primary = self
                        .objects
                        .get(&source_object)
                        .map(|o| o.get_position())
                        .unwrap_or(target_position);
                    let spawned = self.execute_ocl_fire_weapon_with_effects(
                        ocl,
                        source_object,
                        primary,
                        target_position,
                        effects,
                    );
                    // C++ one NeutronMissileSlowDeath on the flying missile.
                    // Registry delayed blast is only a fallback when spawn fails.
                    if kind == HostSuperweaponKind::NuclearMissile {
                        if let Some(mid) = spawned {
                            let live = self
                                .objects
                                .neutron_missile_flight(mid)
                                .is_some_and(|d| !d.is_cruise);
                            if live {
                                if let Some(s) = self.special_power_strikes.get_mut(id) {
                                    s.live_neutron_delivery = true;
                                }
                            }
                        }
                    }
                }
                OclNuggetKind::Attack(ocl) => {
                    // C++ AttackNugget::create — 9 flying missiles own the warhead.
                    if self.execute_ocl_attack_with_effects(
                        ocl,
                        source_object,
                        target_position,
                        effects,
                    ) && kind == HostSuperweaponKind::ScudStorm
                    {
                        if let Some(s) = self.special_power_strikes.get_mut(id) {
                            s.live_scud_delivery = true;
                        }
                    }
                }
            }
        }
        // CarpetBomb faction residual (America / AirForce / China payload matrix).
        if kind == HostSuperweaponKind::CarpetBomb {
            use crate::command_system::SpecialPowerType;
            use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
            let carpet = if matches!(
                *power,
                SpecialPowerType::EarlyChinaCarpetBomb | SpecialPowerType::NukeChinaCarpetBomb
            ) {
                CarpetBombFactionTier::China
            } else if matches!(*power, SpecialPowerType::AirForceCarpetBomb) {
                CarpetBombFactionTier::AirForce
            } else {
                CarpetBombFactionTier::highest_from_team_and_sciences(
                    source_team,
                    sciences.iter().map(|s| s.as_str()),
                )
            };
            let _ =
                self.special_power_strikes
                    .apply_carpet_tier(id, carpet, frame, target_position);
        }

        // C++ SpecialPowerModule.cpp:528-575 SuperweaponLaunched EVA: only
        // ParticleCannon/NuclearMissile/ScudStorm variants announce, NOT
        // BaikonurRocket / BlackMarketNuke / DetonateDirtyNuke.
        if Self::classify_superweapon_eva_power(power).is_some() {
            let source_owner_player_id = self
                .objects
                .get(&source_object)
                .and_then(|obj| obj.owner_player_id);
            self.try_eva_superweapon_launched_owned(source_owner_player_id, source_team, kind);
        }

        // C++ SpecialPowerModule.cpp:513 aboutToDoSpecialPower.
        self.notify_script_engine_special_power_event_with_recipient(
            source_object,
            power,
            true,
            false,
            effects.script_events,
        );
        // C++ SpecialPowerModule.cpp:454/462 createViewObject (range 250 / 30-40s).
        self.create_special_power_view_object_with_effects(
            source_object,
            target_position,
            kind,
            effects,
        );

        // C++ SpecialPowerModule.cpp:622-628 getInitiateAtTargetSound at click.
        // Distinct from source InitiateSound (CommandXlat / hq-yip5e).
        let at_location = kind.retail_initiate_at_location_sound();
        if !at_location.is_empty() {
            self.queue_audio_event(
                AudioEventRequest::new(at_location)
                    .with_position(target_position)
                    .with_priority(180),
            );
        }
        // Activation audio residual (observable request path).
        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        // Launch-site combat particle residual (not full OCL aircraft).
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            self.objects
                .get(&source_object)
                .map(|o| o.get_position())
                .unwrap_or(target_position),
            frame,
            Some(source_object),
            None,
        );
        // C++ initiateIntentToDoSpecialPower → recordSpecialPowerUsed
        // (ACT_SUPERPOWER). Live fire never ran leftover special_power_module.
        self.record_academy_special_power_used(source_object, power);
        self.drain_puc_loop_audio();
        Some(id)
    }

    /// C++ AttackNugget::create (ObjectCreationList.cpp:163-195): temp-lock the
    /// authored slot, order aiAttackPosition(CMD_FROM_AI), then stamp the
    /// authored RadiusDecalUpdate delivery decal.
    pub(in crate::game_logic) fn execute_receiving_attack_nugget(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        attack: &generals_sim::object_creation_list::AttackNugget,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_radius_decal_update::HostRadiusDecalTemplate;

        let Some((declares_decal, owner_player_id)) = self.objects.get(&source_id).map(|source| {
            // C++ findUpdateModule(RadiusDecalUpdate) on the same primary object.
            let declares_decal = source
                .get_template()
                .receiving_object_definition
                .as_ref()
                .is_some_and(|definition| {
                    definition.behavior_modules.iter().any(|module| {
                        module.class_name.eq_ignore_ascii_case("RadiusDecalUpdate")
                    })
                });
            (declares_decal, source.owner_player_id)
        }) else {
            return;
        };
        if let Some(slot) =
            generals_sim::weapon::WeaponSlotType::from_u32(attack.weapon_slot as u32)
        {
            self.order_ocl_attack_position(source_id, slot, target, attack.number_of_shots);
        }
        // The decal is stamped unconditionally — a failed order still
        // creates it (ObjectCreationList.cpp:188-193), and the template
        // create is allowed to produce an empty decal.
        let decal = &attack.delivery_decal_template;
        if !declares_decal {
            return;
        }
        let players = self.radius_decal_player_view(owner_player_id);
        let frame = self.frame;
        // Even an empty decal replaces the previous marker.
        let Some(source) = self.objects.get_mut(&source_id) else {
            return;
        };
        let rd = source
            .radius_decal_update
            .get_or_insert_with(Default::default);
        rd.create_radius_decal_with_player_view_and_effects(
            HostRadiusDecalTemplate {
                name: decal.texture_name.as_str().to_owned(),
                texture: decal.texture_name.as_str().to_owned(),
                opacity_min: decal.min_opacity,
                opacity_max: decal.max_opacity,
                throb_frames: decal.opacity_throb_time,
                only_visible_to_owner: decal.only_visible_to_owning_player,
                color: decal.color,
            },
            attack.delivery_decal_radius,
            target,
            frame,
            owner_player_id.map(|id| id as i32),
            players,
            effects,
        );
        rd.set_kill_when_no_longer_attacking(true);
    }

    /// C++ AttackNugget::create (ObjectCreationList.cpp:163-195) per receiving
    /// nugget in declaration order: temp-lock the authored slot, order
    /// aiAttackPosition(CMD_FROM_AI), then stamp the authored RadiusDecalUpdate
    /// delivery decal. Missing/unsupported lists fail closed.
    fn execute_receiving_scud_attack(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use generals_sim::object_creation_list::ObjectCreationNugget;

        let Some(source) = self.objects.get(&source_id) else {
            return;
        };
        let Some(list) = self.receiving_special_power_ocl(source, "SuperweaponScudStorm")
        else {
            return;
        };
        for nugget in list.nuggets() {
            let ObjectCreationNugget::Attack(attack) = nugget else {
                continue;
            };
            self.execute_receiving_attack_nugget(source_id, target, attack, effects);
        }
    }

    /// C++ SpecialPowerModule::initiateIntentToDoSpecialPower →
    /// AcademyStats::recordSpecialPowerUsed. Gate is ACT_SUPERPOWER only.
    pub fn record_academy_special_power_used(
        &mut self,
        source_object: ObjectId,
        power: &crate::command_system::SpecialPowerType,
    ) {
        if !special_power_is_act_superpower(self, source_object, power) {
            return;
        }
        let owner_id = self
            .objects
            .get(&source_object)
            .and_then(|obj| self.player_owner_for_host_object(obj));
        let owner_team = self.objects.get(&source_object).map(|o| o.team);
        if let Some(pid) = owner_id {
            if let Some(player) = self.get_player_mut(pid) {
                player.record_special_power_used();
                return;
            }
        }
        if let Some(team) = owner_team {
            if let Some(player) = self.get_player_mut_by_team(team) {
                player.record_special_power_used();
            }
        }
    }

    /// C++ ParticleUplinkCannonUpdate::setClientStatus — play authored loops
    /// on CHARGING / PREPARING / FIRING (hq-l0dl2).
    fn drain_puc_loop_audio(&mut self) {
        let events = self.special_power_strikes.take_puc_loop_audio_this_frame();
        for (object_id, position, cue) in events {
            // C++ setLogicalStatus binds the loops to the PUC object, not the beam target.
            let pos = self
                .objects
                .get(&object_id)
                .map(|o| o.get_position())
                .unwrap_or(position);
            self.queue_audio_event(
                AudioEventRequest::new(cue)
                    .with_object(object_id)
                    .with_position(pos)
                    .with_priority(150),
            );
        }
    }

    /// C++ `SpecialPowerModule::createViewObject` — spawn reveal at strike target.
    ///
    /// Retail Superweapon INI ViewObjectRange 250 / ViewObjectDuration 30-40s.
    /// Fail-closed: not full ThingFactory DeletionUpdate object stack.
    pub fn create_special_power_view_object(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        kind: crate::game_logic::special_power_strikes::HostSuperweaponKind,
    ) -> bool {
        self.create_special_power_view_object_with_effects(
            source_object,
            target_position,
            kind,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_special_power_view_object_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        kind: crate::game_logic::special_power_strikes::HostSuperweaponKind,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.create_special_power_view_object_at_with_effects(
            source_object,
            target_position,
            kind.view_object_range(),
            kind.view_object_duration_frames(),
            effects,
        )
    }

    /// C++ `SpecialPowerModule::createViewObject` with explicit range/duration.
    /// Cluster Mines inherits this via `OCLSpecialPower::doSpecialPowerAtLocation`.
    pub fn create_special_power_view_object_at(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        range: f32,
        duration: u32,
    ) -> bool {
        self.create_special_power_view_object_at_with_effects(
            source_object,
            target_position,
            range,
            duration,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_special_power_view_object_at_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        range: f32,
        duration: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::special_power_strikes::HostViewObjectReveal;
        use crate::game_logic::{KindOf, ThingTemplate};
        use glam::Vec3 as Coord3D;

        const VIEW_OBJECT_TEMPLATE: &str = "SpecialPowerViewObject";
        if range <= 0.0 || duration == 0 {
            return false;
        }

        let (player_id, team) = match self.objects.get(&source_object) {
            Some(obj) => (
                self.player_owner_for_host_object(obj).unwrap_or(0),
                obj.team,
            ),
            None => return false,
        };

        if !self.templates.contains_key(VIEW_OBJECT_TEMPLATE) {
            let mut t = ThingTemplate::new(VIEW_OBJECT_TEMPLATE);
            t.add_kind_of(KindOf::Unattackable)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates.insert(VIEW_OBJECT_TEMPLATE.to_string(), t);
        }

        let object_id = self.create_object_with_script_effects(
            VIEW_OBJECT_TEMPLATE,
            team,
            target_position,
            None,
            effects,
        );
        if let Some(oid) = object_id {
            if let Some(o) = self.objects.get_mut(&oid) {
                o.vision_range = range;
                o.note_producer(source_object);
                o.owner_player_id = Some(player_id);
                o.set_shroud_clearing_range_with_partition_owner(
                    range,
                    &mut self.partition_manager,
                );
            }
        }

        let player_mask = 1u32 << player_id.min(31);
        let center = Coord3D::new(target_position.x, target_position.z, target_position.y);
        let frame = self.frame;
        let fow_reveal_ok = {
            let shroud = std::sync::Arc::clone(self.world_services.shroud());
            let mut shroud_mgr = match shroud.lock() {
                Ok(mgr) => mgr,
                Err(_) => {
                    self.special_power_strikes
                        .record_view_object(HostViewObjectReveal {
                            source_object,
                            player_id,
                            position: target_position,
                            range,
                            spawn_frame: frame,
                            expires_frame: frame.saturating_add(duration),
                            object_id,
                            fow_reveal_ok: false,
                        });
                    return object_id.is_some();
                }
            };
            shroud_mgr.do_shroud_reveal(&center, range, player_mask);
            shroud_mgr.queue_undo_shroud_reveal(&center, range, player_mask, duration, frame);
            let mut visible = shroud_mgr.is_position_visible(player_id.min(31), &center);
            if !visible {
                for bit in 0..32u32 {
                    if (player_mask & (1u32 << bit)) != 0
                        && shroud_mgr.is_position_visible(bit, &center)
                    {
                        visible = true;
                        break;
                    }
                }
            }
            visible
        };

        self.special_power_strikes
            .record_view_object(HostViewObjectReveal {
                source_object,
                player_id,
                position: target_position,
                range,
                spawn_frame: frame,
                expires_frame: frame.saturating_add(duration),
                object_id,
                fow_reveal_ok,
            });
        fow_reveal_ok || object_id.is_some()
    }

    /// Advance pending host superweapon strikes to impact and apply area damage.
    /// NuclearMissile residual also ticks radiation fields after impact.
    /// AnthraxBomb residual also ticks toxin fields after impact.
    /// SpectreGunship residual also ticks orbit fields after orbit insertion.
    /// CarpetBomb residual applies multi-point line damage after approach delay.
    /// ArtilleryBarrage residual applies multi-shell scatter damage after delay.
    /// CruiseMissile residual applies MOAB area damage after loft delay.
    pub fn update_special_power_strikes(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_special_power_strikes_with_effects(&mut Default::default())
    }

    pub(crate) fn update_special_power_strikes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_special_power_strikes_with_mask(effects, true, true)
    }

    pub(crate) fn update_special_power_strikes_with_mask(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        mut has_wave_guide: bool,
        has_superweapon_fx: bool,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_TOXIN_AUDIO, HostSuperweaponKind, NUKE_RADIATION_AUDIO, SPECTRE_ORBIT_AUDIO,
        };

        self.special_power_strikes.clear_frame_events();
        #[cfg(feature = "game_client")]
        let mut fx_operation_environment = None;

        loop {
            // Each delivery can destroy, create, or move objects through its
            // callbacks. Plan the next one against the resulting world.
            let Some(plan) = self.special_power_strikes.plan_next_due_impact(self.frame, || {
                self.objects
                    .registered()
                    .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                    .collect::<Vec<_>>()
            }) else {
                break;
            };
            #[cfg(feature = "game_client")]
            let environment = fx_operation_environment
                .get_or_insert_with(|| self.observe_object_fx_environment());
            assert!(
                self.special_power_strikes.commit_plan_deliveries(&plan),
                "a freshly planned strike delivery must remain uncommitted"
            );
            let mut total_damage = 0.0_f32;
            let mut objects_hit = 0_u32;
            let mut objects_destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ Weapon.cpp dealDamage / NeutronMissileSlowDeath: authored
                    // DamageType through Armor.ini. Not DAMAGE_UNRESISTABLE.
                    let destroyed = {
                        let owned_victim_id = target.id;
                        let (damage_type, death_type) =
                            plan.kind.blast_damage_types(self.weapon_definitions.as_ref());
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            damage_type,
                            death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    objects_hit += 1;
                    if destroyed {
                        objects_destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            // Damage is already applied and the deliveries reserved. Finish this
            // wave even if one death callback fails, then propagate the error:
            // retrying the wave would duplicate damage or lose its residuals.
            let mut destruction_error = None;
            for (id, killer_team) in destroy_ids {
                if let Err(error) =
                    self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)
                {
                    if destruction_error.is_none() {
                        destruction_error = Some(error);
                    }
                }
            }

            // C++ one SlowDeath on the flying missile — no registry instant blast.
            // C++ A10 is OCL jets + per-missile FX — no DeathExplosion at the click.
            // C++ one FireWeaponWhenDead on AnthraxBomb — flight leftover owns FX.
            let skip_registry_nuke_blast = plan.kind.spawns_radiation()
                && self
                    .special_power_strikes
                    .get(plan.strike_id)
                    .is_some_and(|s| s.live_neutron_delivery);
            let skip_a10_consolidated_blast = plan.kind == HostSuperweaponKind::A10Strike;
            let skip_anthrax_live_blast = plan.kind == HostSuperweaponKind::AnthraxBomb
                && self
                    .special_power_strikes
                    .get(plan.strike_id)
                    .is_some_and(|s| s.live_anthrax_delivery);
            if !skip_registry_nuke_blast && !skip_a10_consolidated_blast && !skip_anthrax_live_blast
            {
                // Impact feedback residual: explosion particle + audio at epicenter.
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.frame,
                    Some(plan.source_object),
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.impact_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(200),
                );
            }

            {
                let (fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5, fx_arg_6) = (
                    plan.strike_id,
                    total_damage,
                    objects_hit,
                    objects_destroyed,
                    plan.wave_shell_count,
                    plan.is_final_wave,
                    &plan.epicenters,
                );
                #[cfg(feature = "game_client")]
                {
                    let player = self.local_player_id();
                    let receiver = &mut self.special_power_strikes;
                    Self::with_object_fx_services(
                        &mut self.session_view,
                        &mut self.queued_audio_events,
                        player,
                        self.world_services.shroud(),
                        effects,
                        environment,
                        self.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.logic_random,
                        |view| {
                            receiver.record_impact_wave_with_view(
                                fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5,
                                fx_arg_6, view,
                            )
                        },
                    )
                }
                #[cfg(not(feature = "game_client"))]
                {
                    self.special_power_strikes.record_impact_wave(
                        fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5, fx_arg_6,
                    )
                }
            };

            // NuclearMissile residual: radiation field ambient cue on spawn.
            if plan.is_final_wave
                && plan.kind.spawns_radiation()
                && !self
                    .special_power_strikes
                    .radiation_spawned_this_frame()
                    .is_empty()
            {
                self.queue_audio_event(
                    AudioEventRequest::new(NUKE_RADIATION_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // AnthraxBomb final / ScudStorm per-missile residual toxin ambient.
            if plan.kind.spawns_toxin_field()
                && !self
                    .special_power_strikes
                    .toxin_spawned_this_frame()
                    .is_empty()
                && (plan.is_final_wave || plan.kind.spawns_scud_poison_field())
            {
                let cue = if plan.kind.spawns_scud_poison_field() {
                    crate::game_logic::special_power_strikes::SCUD_STORM_POISON_AUDIO
                } else {
                    ANTHRAX_TOXIN_AUDIO
                };
                self.queue_audio_event(
                    AudioEventRequest::new(cue)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // SpectreGunship residual: orbit ambient cue on insertion.
            if plan.is_final_wave
                && plan.kind.spawns_orbit_field()
                && !self
                    .special_power_strikes
                    .orbit_spawned_this_frame()
                    .is_empty()
            {
                self.queue_audio_event(
                    AudioEventRequest::new(SPECTRE_ORBIT_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // ParticleCannon residual: continuous beam annihilation cue on start.
            if plan.is_final_wave
                && plan.kind.spawns_beam_field()
                && !self
                    .special_power_strikes
                    .beam_spawned_this_frame()
                    .is_empty()
            {
                use crate::game_logic::special_power_strikes::PARTICLE_BEAM_AUDIO;
                self.queue_audio_event(
                    AudioEventRequest::new(PARTICLE_BEAM_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }
            self.drain_puc_loop_audio();

            log::info!(
                "Host superweapon {} strike {} completed at {:?} (dmg={:.1}, hit={}, killed={})",
                plan.kind.label(),
                plan.strike_id,
                plan.target_position,
                total_damage,
                objects_hit,
                objects_destroyed
            );

            if plan.is_final_wave {
                // C++ SpecialPowerCompletionDie::onDie analog: strike finished.
                if let Some(power) = plan.kind.command_power_for_notify() {
                    self.notify_script_engine_special_power_event_with_recipient(
                        plan.source_object,
                        &power,
                        false,
                        true,
                        effects.script_events,
                    );
                }
            }
            if let Some(error) = destruction_error {
                return Err(error);
            }
        }

        // NuclearMissile residual radiation field ticks (after impact blasts).
        // Wave 825: under coupled shadow, zone/field damage sole-ticks after GW writeback.
        {
            self.update_nuclear_radiation_fields_with_effects(effects)?;
        }
        // Wave 825: under coupled shadow, zone/field damage sole-ticks after GW writeback.
        let before_strikes_next_id = self.object_ids.next();
        {
            self.update_neutron_slow_death_fields_with_effects(effects)?;
        }
        if self.object_ids.next() != before_strikes_next_id {
            has_wave_guide = true;
        }
        let mut has_spectre_shell = has_superweapon_fx;
        let mut has_particle_orbital = has_superweapon_fx;
        let mut has_particle_connector = has_superweapon_fx;
        let mut has_particle_remnant = has_superweapon_fx;
        if has_wave_guide {
            self.update_wave_guides_with_effects(effects)?;
        }
        // AnthraxBomb residual toxin field ticks (after impact blasts).
        // Wave 825: under coupled shadow, zone/field damage sole-ticks after GW writeback.
        {
            self.update_anthrax_toxin_fields_with_effects(effects)?;
        }
        // SpectreGunship residual orbit damage ticks (after insertion).
        // Wave 825: under coupled shadow, zone/field damage sole-ticks after GW writeback.
        {
            self.update_spectre_orbit_fields_with_effects(effects)?;
        }
        let before_spectre_id = self.object_ids.next();
        self.spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(effects);
        if self.object_ids.next() != before_spectre_id {
            has_spectre_shell = true;
        }
        // Wave 806: under coupled shadow, lifetime owned by GW expire + logs.
        if has_spectre_shell {
            self.update_spectre_howitzer_shell_objects_with_effects(effects)?;
        }
        // ParticleCannon residual continuous beam pulses (after charge residual).
        self.update_particle_beam_fields_with_effects(effects)?;
        if !self.special_power_strikes.beam_spawned_this_frame().is_empty() {
            self.spawn_particle_orbital_laser_objects_for_new_beams_with_effects(effects);
            self.spawn_particle_connector_laser_objects_for_new_beams_with_effects(effects);
            has_particle_orbital = true;
            has_particle_connector = true;
        }
        // Wave 808: under coupled shadow, lifetime owned by GW expire + logs.
        if has_particle_orbital {
            self.update_particle_orbital_laser_objects_with_effects(effects)?;
        }
        // Wave 808: under coupled shadow, lifetime owned by GW expire + logs.
        if has_particle_connector {
            self.update_particle_connector_laser_objects_with_effects(effects)?;
        }
        // Particle Uplink DamagePulseRemnant trail residual ticks.
        if !self.special_power_strikes.remnant_spawned_this_frame().is_empty() {
            self.spawn_particle_trail_remnant_objects_for_new_fields_with_effects(effects);
            has_particle_remnant = true;
        }
        // Wave 808: under coupled shadow, lifetime owned by GW expire + logs.
        if has_particle_remnant {
            self.update_particle_trail_remnant_objects_with_effects(effects)?;
        }
        self.update_particle_remnant_fields_with_effects(effects)?;
        Ok(())
    }

    /// Tick residual radiation fields spawned by NuclearMissile impacts.
    /// Fail-closed vs full HazardousMaterialArmor / cleanup-hazard objects.

    /// C++ NeutronMissileSlowDeathBehavior multi-blast residual.
    pub(in super::super) fn update_neutron_slow_death_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_neutron_slow_death_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_neutron_slow_death_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_neutron_missile_slow_death::{
            MC_BIT_BURNED, neutron_blast_can_topple, plan_neutron_frame,
        };

        let n = self.special_power_strikes.neutron_slow_death_field_count();
        if n == 0 {
            return Ok(());
        }

        // Snapshot object xyz + ids for 3D falloff planning.
        let objects: Vec<(ObjectId, f32, f32, f32, bool)> = self
            .objects
            .registered()
            .map(|(id, o)| {
                let p = o.get_position();
                (*id, p.x, p.y, p.z, o.is_alive())
            })
            .collect();

        // Access fields via temporary steal pattern.
        let fields = self
            .special_power_strikes
            .neutron_slow_death_fields_mut_for_tick();
        let metas = self
            .special_power_strikes
            .neutron_slow_death_meta()
            .to_vec();

        let frame = self.frame;
        let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
        let mut keep_fields = Vec::new();
        let mut keep_metas = Vec::new();

        let xyz: Vec<_> = objects.iter().map(|(_, x, y, z, _)| (*x, *y, *z)).collect();
        // The same falloff that inflicts damage defines the flash core.
        let peak = crate::game_logic::host_neutron_missile_slow_death::retail_neutron_blasts()
            .iter().map(|b| b.max_damage).fold(0.0_f32, f32::max);
        for (mut state, meta) in fields.into_iter().zip(metas.into_iter()) {
            let epicenter = (meta.position.x, meta.position.y, meta.position.z);
            let (hits, place_scorch, done) = plan_neutron_frame(&mut state, frame, epicenter, &xyz);

            // C++ SlowDeath MIDPOINT OCL_NukeRadiationField residual.
            if state.take_radiation_ocl_request(frame) {
                self.special_power_strikes.spawn_radiation_field(
                    meta.source_object,
                    meta.source_team,
                    meta.position,
                    frame,
                    meta.parent_strike_id,
                );
                // The field's ambient cue starts with the field (the strike-
                // registry cue only fires on the fallback blob path).
                use crate::game_logic::special_power_strikes::NUKE_RADIATION_AUDIO;
                self.queue_audio_event(
                    AudioEventRequest::new(NUKE_RADIATION_AUDIO)
                        .with_object(meta.source_object)
                        .with_position(meta.position)
                        .with_priority(150),
                );
            }

            if place_scorch {
                // Presentation residual: combat particle at epicenter.
                let _ = self.combat_particles.spawn(
                    crate::game_logic::combat_particles::CombatParticleKind::DeathExplosion,
                    meta.position,
                    frame,
                    Some(meta.source_object),
                    None,
                );
            }

            #[cfg(feature = "game_client")]
            let fx_player = self.local_player_id();
            for hit in hits {
                let Some((id, _, _, _, alive)) = objects.get(hit.target_index).copied() else {
                    continue;
                };
                if id == meta.source_object {
                    continue;
                }
                #[cfg(feature = "game_client")]
                let fx_operation_environment = (hit.topple_speed > 0.0
                    && self.objects.get(&id).is_some_and(|o| o.topple_data.is_some()))
                    .then(|| self.observe_object_fx_environment_for(id));
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                if hit.set_burned {
                    obj.model_condition_bits |= 1u128 << MC_BIT_BURNED;
                }
                if hit.topple_speed > 0.0 {
                    // C++ Object::topple: any ToppleUpdate that isAbleToBeToppled.
                    let has = obj.topple_data.is_some();
                    let able = obj
                        .topple_data
                        .as_ref()
                        .map(|t| t.is_able_to_be_toppled())
                        .unwrap_or(false);
                    if neutron_blast_can_topple(has, able) {
                        #[cfg(feature = "game_client")]
                        Self::with_object_fx_services(
                            &mut self.session_view,
                            &mut self.queued_audio_events,
                            fx_player,
                            self.world_services.shroud(),
                            effects,
                            fx_operation_environment.as_ref().expect("topple owner"),
                            self.world_services.terrain(),
                            &self.pathfinding_system.grid,
                            &self.logic_random,
                            |view| {
                                obj.apply_topple_with_fx(
                                    hit.topple_dx,
                                    hit.topple_dz,
                                    hit.topple_speed,
                                    crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_BOUNCE
                                        | crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_FX,
                                    &mut |name, object, at_object| {
                                        Self::dispatch_object_phase_fx_with_view(
                                            name,
                                            object,
                                            at_object,
                                            fx_player,
                                            self.world_services.shroud(),
                                            view,
                                        )
                                    },
                                )
                            },
                        );
                        #[cfg(not(feature = "game_client"))]
                        let _ = obj.apply_topple(
                            hit.topple_dx,
                            hit.topple_dz,
                            hit.topple_speed,
                            crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_BOUNCE
                                | crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_FX,
                        );
                    }
                }
                if hit.damage > 0.0 && alive {
                    // C++ NeutronMissileSlowDeathUpdate.cpp:284-286 DAMAGE_EXPLOSION / DEATH_EXPLODED.
                    let flash = self.motion_rules.enhanced()
                        && hit.damage >= peak * 0.8
                        && obj.is_alive()
                        && obj.is_kind_of(KindOf::Infantry)
                        && obj.contained_by.is_none();
                    let at = obj.get_position();
                    let grounded = (at.y - obj.ground_height).abs() <= 0.5
                        && obj.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
                    let destroyed = {
                        let owned_victim_id = obj.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Explosive;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(meta.source_object),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
                            None,
                            effects,
                        )?
                    };

                    if destroyed {
                        if flash && let Some(body) = self.objects.get_mut(&id) {
                            // Render the thermal imprint only on the ground that
                            // received the flash. Death and kill credit still run.
                            body.start_drawable_fade_out(18, self.frame);
                            if grounded && let Some(terrain) = effects.terrain.as_deref_mut() {
                                terrain.add_scorch(at.to_array(), 3.5, (id.0 % 4) as i32);
                            }
                        }
                        destroy_ids.push((id, meta.source_team));
                    }
                }
            }

            if !done {
                keep_fields.push(state);
                keep_metas.push(meta);
            }
        }

        self.special_power_strikes
            .restore_neutron_slow_death_fields(keep_fields, keep_metas);

        for (id, team) in destroy_ids {
            self.mark_object_for_destruction_with_effects(id, Some(team), effects)?;
        }
        Ok(())
    }

    /// C++ WaveGuideUpdate residual — flood wave motion + damage after DamDie.
    pub(in super::super) fn update_wave_guides(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_wave_guides_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_wave_guides_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let tree_move_frame = self.frame;
        use generals_sim::bridge_behavior::is_bridge_span_template;
        use crate::game_logic::host_topple::{
            HostToppleData, TOPPLE_OPTIONS_NO_BOUNCE, TOPPLE_OPTIONS_NO_FX,
        };
        use crate::game_logic::host_usa_pilot::HostDeathType;
        use crate::game_logic::host_wave_guide::{
            MC_BIT_FLOODED, WAVE_DAMAGE_RADIUS, WAVE_TOPPLE_FORCE, is_wave_guide_template,
            wave_damage_at_distance,
        };

        let frame = self.frame;
        let is_wave_guide = |object: &Object| {
            object.is_kind_of(crate::game_logic::KindOf::WaveGuide)
                || object.get_template()
                    .legacy_traits_for_name(&object.template_name)
                    .map_or_else(|| is_wave_guide_template(&object.template_name), |traits| traits.wave_guide)
        };
        let mut guides = Vec::new();
        let mut waiting = Vec::new();
        let mut uninitialized = Vec::new();
        for (&id, object) in self.objects.registered() {
            if !is_wave_guide(object) {
                continue;
            }
            let Some(guide) = &object.wave_guide_data else {
                uninitialized.push((id, object.get_orientation()));
                continue;
            };
            if object.status.disabled_default {
                continue;
            }
            if guide.is_moving(frame) {
                guides.push((id, object.get_position(), object.get_orientation()));
            } else {
                waiting.push(id);
            }
        }

        // C++ WaveGuideUpdate.cpp:93-101, 739-743 disables newly driven
        // guides before movement or audio. Only those guides need a write.
        for (id, facing) in uninitialized {
            let object = &mut self.objects[&id];
            let guide = crate::game_logic::host_wave_guide::HostWaveGuideData {
                facing,
                ..Default::default()
            };
            object.wave_guide_data = Some(guide);
            object.status.disabled_default = true;
        }

        if guides.is_empty() {
            // Preserve the waiting-clock update only when no guide is moving.
            for id in waiting {
                if let Some(guide) = self.objects.get_mut(&id)
                    .and_then(|object| object.wave_guide_data.as_mut())
                {
                    guide.ensure_active(frame.max(1));
                }
            }
            return Ok(());
        }

        // C++ startMoving + splash roll, delivered by this world's audio queue.
        let mut audio_jobs: Vec<(ObjectId, String, bool, glam::Vec3)> = Vec::new();
        for (gid, gpos, _) in &guides {
            let Some(obj) = self.objects.get_mut(gid) else {
                continue;
            };
            let (looping, splash) = obj.tick_wave_guide_audio(&self.logic_random, frame);
            if let Some(name) = looping {
                audio_jobs.push((*gid, name, true, *gpos));
            }
            if let Some(name) = splash {
                audio_jobs.push((*gid, name, false, *gpos));
            }
        }
        for (id, name, looping, pos) in audio_jobs {
            let mut req = AudioEventRequest::new(&name)
                .with_object(id)
                .with_position(pos);
            if looping {
                req = req.looping();
            }
            self.queue_audio_event(req);
        }

        let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

        for (gid, gpos, gori) in guides {
            // C++ startMoving: bind WaveGuide1, snap, face the first link.
            let mut apply_ori: Option<f32> = None;
            let mut apply_pos: Option<glam::Vec3> = None;
            // Resolve the complete authored chain at the original startMoving point.
            // The receiving loan ends before object motion, water, damage or callbacks.
            let binding = self
                .objects
                .get(&gid)
                .and_then(|obj| obj.wave_guide_data.as_ref())
                .filter(|wg| !wg.initialized)
                .map(|_| {
                    let owner = self.world_services.terrain();
                    let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
                    terrain.waypoints().bind_wave_guide1()
                });
            if let Some(obj) = self.objects.get_mut(&gid) {
                let cur = obj.get_position();
                if let Some(wg) = obj.wave_guide_data.as_mut() {
                    if !wg.initialized {
                        match binding {
                            Some(generals_sim::terrain::WaveGuide1Bind::Follow {
                                first,
                                last,
                                angle,
                            }) => {
                                wg.final_destination = Some((last.x, last.y));
                                wg.facing = angle;
                                apply_ori = Some(angle);
                                apply_pos = Some(glam::Vec3::new(first.x, first.z, first.y));
                            }
                            Some(generals_sim::terrain::WaveGuide1Bind::InvalidPath) => {
                                wg.mark_done();
                            }
                            Some(generals_sim::terrain::WaveGuide1Bind::MissingWaypoint) | None => {
                                // C++ WaveGuideUpdate.cpp:795-822 compares the wave
                                // against the LAST WaveGuide1 waypoint. With no
                                // authored path there is no destination to reach —
                                // binding the spawn corner (0,0) here let a fresh
                                // flood wave hit "reached destination" on its first
                                // moving tick and die before motion/damage/water.
                                // Leave final_destination unset; the wave keeps
                                // moving along its authored facing.
                                wg.facing = gori;
                            }
                        }
                    } else {
                        wg.facing = gori;
                    }
                    if let Some((dx, dz)) = wg.motion_delta(frame) {
                        let mut p = apply_pos.unwrap_or(cur);
                        p.x += dx;
                        p.z += dz;
                        apply_pos = Some(p);
                    }
                }
            }
            if let Some(obj) = self.objects.get_mut(&gid) {
                if let Some(angle) = apply_ori {
                    obj.set_orientation_with_partition_owner(angle, &mut self.partition_manager);
                }
                let _ = obj;
                if let Some(p) = apply_pos {
                    if !self.set_owned_object_position_with_effects(gid, p, tree_move_frame, effects) {
                        continue;
                    }
                }
                let Some(obj) = self.objects.get_mut(&gid) else { continue };
                let p = obj.get_position();
                let team = obj.team;
                if let Some(wg) = obj.wave_guide_data.as_mut() {
                    if wg.reached_destination(p.x, p.z) {
                        wg.mark_done();
                        destroy_ids.push((gid, team));
                        continue;
                    }
                    if wg.done {
                        destroy_ids.push((gid, team));
                        continue;
                    }
                }
            }
            let gpos = self
                .objects
                .get(&gid)
                .map(|o| o.get_position())
                .unwrap_or(gpos);

            let preferred = self
                .objects
                .get(&gid)
                .and_then(|o| o.wave_guide_data.as_ref())
                .map(|w| w.preferred_height)
                .unwrap_or(crate::game_logic::host_wave_guide::WAVE_PREFERRED_HEIGHT);

            // C++ WaveGuideUpdate.cpp:411-415 `doWaterMotion` → addWaterVelocity.
            if let Some(tv) = effects.terrain.as_mut() {
                let facing = self
                    .objects
                    .get(&gid)
                    .map(|o| o.get_orientation())
                    .unwrap_or(gori);
                let vel = crate::game_logic::host_wave_guide::WAVE_WATER_VELOCITY;
                for (wx, wy) in crate::game_logic::host_wave_guide::wave_shape_world_points(
                    gpos.x, gpos.z, facing,
                ) {
                    tv.add_water_velocity(wx, wy, vel, preferred);
                }
            }

            let victims: Vec<ObjectId> = self
                .objects
                .registered()
                .filter_map(|(id, o)| {
                    if *id == gid {
                        return None;
                    }
                    if is_wave_guide(o) {
                        return None;
                    }
                    if o.is_kind_of(crate::game_logic::KindOf::BridgeTower)
                        || o.template_name.to_ascii_lowercase().contains("bridgetower")
                    {
                        return None;
                    }
                    if o.status.wet {
                        return None;
                    }
                    if !o.is_alive() {
                        return None;
                    }
                    if o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        || o.is_kind_of(crate::game_logic::KindOf::Projectile)
                    {
                        return None;
                    }
                    let p = o.get_position();
                    let is_bridge = o.is_kind_of(crate::game_logic::KindOf::Bridge)
                        || is_bridge_span_template(&o.template_name);
                    if p.y > preferred && !is_bridge {
                        return None;
                    }
                    let dx = p.x - gpos.x;
                    let dz = p.z - gpos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist <= WAVE_DAMAGE_RADIUS {
                        Some(*id)
                    } else {
                        None
                    }
                })
                .collect();

            for vid in victims {
                let Some(obj) = self.objects.get_mut(&vid) else {
                    continue;
                };
                if obj.status.wet {
                    continue;
                }
                obj.status.wet = true;
                let p = obj.get_position();
                let dx = p.x - gpos.x;
                let dz = p.z - gpos.z;
                let dist = (dx * dx + dz * dz).sqrt();
                let dmg = wave_damage_at_distance(dist);
                obj.model_condition_bits |= 1u128 << MC_BIT_FLOODED;
                let name = obj.template_name.to_ascii_lowercase();
                if obj.topple_data.is_none()
                    && (name.contains("tree")
                        || name.contains("shrub")
                        || crate::game_logic::host_topple::is_topple_capable_template(
                            &obj.template_name,
                        ))
                {
                    let mut td = HostToppleData::default();
                    let len = dist.max(0.001);
                    if td.apply_toppling_force(
                        dx / len,
                        dz / len,
                        WAVE_TOPPLE_FORCE,
                        TOPPLE_OPTIONS_NO_BOUNCE | TOPPLE_OPTIONS_NO_FX,
                    ) {
                        obj.topple_data = Some(td);
                    }
                }
                let is_bridge = obj.is_kind_of(crate::game_logic::KindOf::Bridge)
                    || is_bridge_span_template(&obj.template_name);
                if dmg > 0.0 {
                    if let Some(wg) = self
                        .objects
                        .get_mut(&gid)
                        .and_then(|o| o.wave_guide_data.as_mut())
                    {
                        wg.damage_applications = wg.damage_applications.saturating_add(1);
                    }
                    let team = self
                        .objects
                        .get(&gid)
                        .map(|o| o.team)
                        .unwrap_or(Team::Neutral);
                    if let Some(obj) = self.objects.get_mut(&vid) {
                        let destroyed = {
                            let owned_victim_id = obj.id;
                            let owned_damage_type = crate::game_logic::combat::DamageType::Water;
                            self.apply_residual_damage_owned_with_effects(
                                owned_victim_id,
                                dmg,
                                Some(gid),
                                owned_damage_type,
                                HostDeathType::Flooded,
                                None,
                                effects,
                            )?
                        };
                        if destroyed {
                            destroy_ids.push((vid, team));
                        }
                    }
                    // C++ WaveGuideUpdate.cpp:639-649: apply FLOODED after damage
                    // so the post-damage model state retains FLOODED (and shadows off).
                    if let Some(obj) = self.objects.get_mut(&vid) {
                        obj.model_condition_bits |= 1u128 << MC_BIT_FLOODED;
                    }
                    if is_bridge {
                        self.ensure_named_bridge_template("WaterWaveBridge", 1.0);
                        let _ = self.create_object_with_script_effects(
                            "WaterWaveBridge",
                            Team::Neutral,
                            p,
                            None,
                            effects,
                        );
                        self.delete_owned_bridge_at_with_effects(p, effects);
                    }
                }
            }
        }

        for (id, team) in destroy_ids {
            self.mark_object_for_destruction_with_effects(id, Some(team), effects)?;
        }
        Ok(())
    }

    pub(in super::super) fn update_nuclear_radiation_fields(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuclear_radiation_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_nuclear_radiation_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Retail OCL creation binds the residual field object before its
        // FireWeaponUpdate scan can execute in the same frame. Bind it before
        // victim planning so even the first tick is sourced by the field object.
        self.spawn_nuke_radiation_field_objects_for_new_fields_with_effects(effects);
        let frame = self.frame;
        if !self.special_power_strikes.radiation_fields().is_empty() {
            let object_geometry: Vec<_> = self
                .objects
                .registered()
                .map(|(id, obj)| {
                    let geometry = obj.geometry_info();
                    (
                        *id,
                        obj.get_position(),
                        obj.team,
                        obj.is_alive(),
                        geometry.center_height(),
                        geometry.bounding_sphere_radius(),
                    )
                })
                .collect();
            let plans = self
                .special_power_strikes
                .plan_due_radiation_ticks_with_geometry(self.frame, &object_geometry);

            for plan in plans {
                let mut total_damage = 0.0_f32;
                let mut applications = 0_u32;
                let mut destroyed = 0_u32;
                for hit in &plan.hits {
                    let Some(killed) = self.apply_owned_radiation_field_tick(
                        hit.target_id,
                        hit.damage,
                        plan.source_object,
                        plan.source_team,
                        effects,
                    )? else {
                        continue;
                    };
                    total_damage += hit.damage;
                    applications += 1;
                    destroyed += u32::from(killed);
                }

                self.special_power_strikes.record_radiation_tick_complete(
                    plan.field_id,
                    total_damage,
                    applications,
                    destroyed,
                    frame,
                );
            }
        }

        // NukeRadiationFieldWeapon Object residual lifetime.
        // Wave 820: under coupled shadow, field-object lifetime owned by GW expire.
        {
            self.update_nuke_radiation_field_objects_with_effects(effects)?;
        }
        self.special_power_strikes.prune_expired_radiation(frame);
        Ok(())
    }

    /// Tick residual toxin fields spawned by AnthraxBomb impacts.
    /// Fail-closed vs full HazardousMaterialArmor / cleanup-hazard / gamma objects.
    pub(in super::super) fn update_anthrax_toxin_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_anthrax_toxin_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_anthrax_toxin_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Retail OCL creation binds the residual field object before its
        // FireWeaponUpdate scan can execute in the same frame. Bind it before
        // victim planning so even the first tick is sourced by the field object.
        self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(effects);
        let frame = self.frame;
        if !self.special_power_strikes.toxin_fields().is_empty() {
            let object_geometry: Vec<_> = self
                .objects
                .registered()
                .map(|(id, obj)| {
                    let geometry = obj.geometry_info();
                    (
                        *id,
                        obj.get_position(),
                        obj.team,
                        obj.is_alive(),
                        obj.is_significantly_above_terrain(),
                        geometry.center_height(),
                        geometry.bounding_sphere_radius(),
                    )
                })
                .collect();
            let plans = self
                .special_power_strikes
                .plan_due_toxin_ticks_with_geometry(self.frame, &object_geometry);

            for plan in plans {
                let mut total_damage = 0.0_f32;
                let mut applications = 0_u32;
                let mut destroyed = 0_u32;
                let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

                for hit in &plan.hits {
                    if let Some(target) = self.objects.get_mut(&hit.target_id) {
                        if !target.is_alive() {
                            continue;
                        }
                        let killed = {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::host_poisoned_behavior::poison_weapon_damage_type();
                            self.apply_residual_damage_owned_with_effects(
                                owned_victim_id,
                                hit.damage,
                                Some(plan.source_object),
                                owned_damage_type,
                                plan.death_type,
                                None,
                                effects,
                            )?
                        };
                        total_damage += hit.damage;
                        applications += 1;
                        if killed {
                            destroyed += 1;
                            destroy_ids.push((hit.target_id, plan.source_team));
                        }
                    }
                }

                for (id, killer_team) in destroy_ids {
                    self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
                }

                self.special_power_strikes.record_toxin_tick_complete(
                    plan.field_id,
                    total_damage,
                    applications,
                    destroyed,
                    frame,
                );
            }
        }

        // Wave 820: under coupled shadow, field-object lifetime owned by GW expire.
        {
            self.update_anthrax_toxin_field_objects_with_effects(effects)?;
        }
        self.special_power_strikes.prune_expired_toxin(frame);
        Ok(())
    }

    fn apply_pending_special_power_overrides(&mut self) {
        if self.special_power_strikes.beam_fields().is_empty()
            && self.special_power_strikes.orbit_fields().is_empty()
        {
            return;
        }
        let frame = self.frame;
        for (&id, object) in self.objects.registered() {
            let Some(destination) = object.special_power_override_destination else {
                continue;
            };
            if !object.is_alive() || object.is_disabled() {
                continue;
            }
            let producer = object.producer_id;
            self.special_power_strikes
                .apply_source_override_destination(id, destination, frame);
            // C++ SpectreGunshipUpdate owns the dest; live orbit fields are
            // sourced from the command-center caster that spawned the gunship.
            if let Some(producer) = producer {
                if producer != id {
                    self.special_power_strikes
                        .apply_source_override_destination(producer, destination, frame);
                }
            }
        }
    }

    /// C++ `SpectreGunshipUpdate::update` `isEffectivelyDead` / missing-object `cleanUp`.
    /// Live orbit fields are sourced from the command-center caster; resolve the
    /// bound / produced gunship and treat missing or `!is_alive` as shot down.
    fn spectre_orbit_source_gunship_is_dead(&self, source: ObjectId) -> bool {
        if let Some(obj) = self.objects.get(&source) {
            if obj.spectre_gunship_update.is_some() {
                return !obj.is_alive();
            }
            if let Some(gid) = obj
                .spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                return self.objects.get(&gid).is_none_or(|g| !g.is_alive());
            }
        }
        let mut saw_gunship = false;
        for obj in self.objects.registered_values() {
            if obj.producer_id == Some(source) && obj.spectre_gunship_update.is_some() {
                saw_gunship = true;
                if obj.is_alive() {
                    return false;
                }
            }
        }
        saw_gunship
    }

    /// Live gunship world position for leftover `is_fair_distance_from_ship`.
    fn spectre_orbit_gunship_position(&self, source: ObjectId) -> Option<Vec3> {
        if let Some(obj) = self.objects.get(&source) {
            if obj.spectre_gunship_update.is_some() {
                return Some(obj.get_position());
            }
            if let Some(gid) = obj
                .spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                return self
                    .objects
                    .get(&gid)
                    .filter(|g| g.is_alive())
                    .map(|g| g.get_position());
            }
        }
        self.objects.registered_values().find_map(|obj| {
            (obj.producer_id == Some(source)
                && obj.spectre_gunship_update.is_some()
                && obj.is_alive())
            .then(|| obj.get_position())
        })
    }

    /// The bound / produced gunship OBJECT for a strike source (CC caster or
    /// the ship itself) — mirrors [`Self::spectre_orbit_gunship_position`].
    /// C++ plays HowitzerFire / FireFX on the firing ship's object id.
    fn spectre_orbit_bound_gunship_id(&self, source: ObjectId) -> Option<ObjectId> {
        if let Some(obj) = self.objects.get(&source) {
            if obj.spectre_gunship_update.is_some() {
                return Some(source);
            }
            if let Some(gid) = obj
                .spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                if self.objects.get(&gid).is_some_and(|g| g.is_alive()) {
                    return Some(gid);
                }
                return None;
            }
        }
        self.objects
            .registered_values()
            .find(|obj| {
                obj.producer_id == Some(source)
                    && obj.spectre_gunship_update.is_some()
                    && obj.is_alive()
            })
            .map(|obj| obj.id)
    }

    /// C++ `PartitionFilterLiveMapEnemies` / leftover `relationship_to`:
    /// real-team ENEMIES only. Disguise is not applied here — C++ uses
    /// `getRelationship` on the real object, then
    /// `PartitionFilterStealthedAndUndetected` exempts `isDisguisedAsEnemy`.
    /// Missing owner ids fall back to faction residual (other playable team).
    fn spectre_orbit_relationship_enemies_ids(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        let (src_owner, src_inst) = self
            .objects
            .get(&source_id)
            .map(|o| (o.owner_player_id, o.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        let (tgt_owner, tgt_inst) = self
            .objects
            .get(&target_id)
            .map(|o| (o.owner_player_id, o.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        self.spectre_orbit_owners_are_enemies(
            src_owner,
            &src_inst,
            source_team,
            tgt_owner,
            &tgt_inst,
            target_team,
        )
    }

    fn spectre_orbit_owners_are_enemies(
        &self,
        src_owner: Option<u32>,
        src_inst: &str,
        source_team: Team,
        tgt_owner: Option<u32>,
        tgt_inst: &str,
        target_team: Team,
    ) -> bool {
        if src_owner.is_some() && tgt_owner.is_some() {
            return Self::object_relationship_from_owners(
                &self.team_factory,
                &self.players,
                src_owner,
                src_inst,
                tgt_owner,
                tgt_inst,
            ) == game_engine::common::game_common::Relationship::Enemies;
        }
        target_team != source_team && target_team != Team::Neutral && source_team != Team::Neutral
    }

    /// Source copied player identity, independent of faction and HashMap iteration.
    fn spectre_orbit_disguised_player_id(&self, target_id: ObjectId) -> Option<u32> {
        self.objects.get(&target_id)?.disguise_as_player_id
    }

    /// Leftover `SpectreGunshipUpdate::is_disguised_as_enemy`.
    /// KINDOF_DISGUISER + OBJECT_STATUS_DISGUISED + gunship relationship to
    /// the disguise (apparent) player's default team is ENEMIES.
    fn spectre_orbit_is_disguised_as_enemy(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
    ) -> bool {
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        if !target.is_kind_of(KindOf::Disguiser) || !target.status.disguised {
            return false;
        }
        let Some(disguise_team) = target.disguise_as_team else {
            return false;
        };
        let (src_owner, src_inst) = self
            .objects
            .get(&source_id)
            .map(|o| (o.owner_player_id, o.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        crate::game_logic::special_power_strikes::spectre_orbit_is_disguised_as_enemy(
            true,
            true,
            self.spectre_orbit_owners_are_enemies(
                src_owner,
                &src_inst,
                source_team,
                self.spectre_orbit_disguised_player_id(target_id),
                "",
                disguise_team,
            ),
        )
    }

    /// C++ `PartitionFilterFreeOfFog`: `getShroudedStatus == OBJECTSHROUD_CLEAR`.
    /// No FOW / no grid / no PartitionData → CLEAR (Object.cpp:1786-1788).
    fn spectre_orbit_fog_clear(&self, viewer_player_id: Option<u32>, target_id: ObjectId) -> bool {
        if !self.skirmish_rules.fog_of_war {
            return true;
        }
        let Some(pid) = viewer_player_id else {
            return true;
        };
        let shroud_manager = std::sync::Arc::clone(self.world_services.shroud());
        let Ok(mgr) = shroud_manager.lock() else {
            return true;
        };
        if !mgr.has_shroud_grid() {
            return true;
        }
        match mgr.get_host_object_shroud_status(pid, target_id.0) {
            Some(generals_sim::object::ObjectShroudStatus::Clear) => true,
            Some(_) => false,
            None => true,
        }
    }

    /// Live residual of C++ Spectre acquire filters (stealth / fog / neutral / air).
    ///
    /// Stealth gate is leftover `find_target_in_radius`: STEALTHED && !DETECTED
    /// unless `is_disguised_as_enemy`. `is_effectively_stealthed` is wrong —
    /// DISGUISED clears that flag so any disguised Bomb Truck would pass and
    /// then real-team ENEMIES would shoot a friendly-presenting truck.
    fn spectre_orbit_target_allowed_by_id(
        &self,
        source_id: ObjectId,
        source_team: Team,
        source_player_id: Option<u32>,
        target_id: ObjectId,
    ) -> bool {
        let Some((alive, stealthed, detected, is_air, team)) =
            self.objects.get(&target_id).map(|t| {
                (
                    t.is_alive(),
                    t.status.stealthed,
                    t.status.detected,
                    t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target,
                    t.team,
                )
            })
        else {
            return false;
        };
        let stealthed_undetected =
            crate::game_logic::special_power_strikes::spectre_orbit_stealthed_undetected_blocks(
                stealthed,
                detected,
                self.spectre_orbit_is_disguised_as_enemy(source_id, source_team, target_id),
            );
        crate::game_logic::special_power_strikes::spectre_orbit_target_passes_partition_filters(
            alive,
            self.spectre_orbit_relationship_enemies_ids(source_id, source_team, target_id, team),
            stealthed_undetected,
            is_air,
            self.spectre_orbit_fog_clear(source_player_id, target_id),
        )
    }

    #[cfg(test)]
    pub(in super::super) fn test_spectre_orbit_target_allowed_by_id(
        &self,
        source_id: ObjectId,
        source_team: Team,
        source_player_id: Option<u32>,
        target_id: ObjectId,
    ) -> bool {
        self.spectre_orbit_target_allowed_by_id(source_id, source_team, source_player_id, target_id)
    }

    #[cfg(test)]
    pub(in super::super) fn test_spectre_orbit_relationship_enemies_ids(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        self.spectre_orbit_relationship_enemies_ids(source_id, source_team, target_id, target_team)
    }

    fn spectre_orbit_source_viewer(
        &self,
        source_object: ObjectId,
        source_team: Team,
    ) -> Option<u32> {
        self.objects
            .get(&source_object)
            .and_then(|o| o.owner_player_id)
            .or_else(|| self.player_id_for_team(source_team))
    }

    /// Snapshot for `plan_due_orbit_ticks`: drop stealth / fog / neutral / air.
    fn spectre_orbit_filtered_positions(&self) -> Vec<(ObjectId, Vec3, Team, bool)> {
        let sources: Vec<(ObjectId, Team, Option<u32>)> = self
            .special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| {
                (
                    f.source_object,
                    f.source_team,
                    self.spectre_orbit_source_viewer(f.source_object, f.source_team),
                )
            })
            .collect();
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| {
                let (pos, team, alive) = {
                    let obj = self.objects.get(&id)?;
                    (obj.get_position(), obj.team, obj.is_alive())
                };
                let allowed = if sources.is_empty() {
                    alive
                } else {
                    sources.iter().any(|(sid, steam, pid)| {
                        self.spectre_orbit_target_allowed_by_id(*sid, *steam, *pid, id)
                    })
                };
                allowed.then_some((id, pos, team, alive))
            })
            .collect()
    }

    /// Unfiltered alive non-air snapshot for the howitzer blast victim set.
    ///
    /// C++: the shell's EXPLOSION follows RadiusDamageAffects
    /// ALLIES ENEMIES NEUTRALS — the acquire filters (stealth / fog / team)
    /// gate TARGETING only, they do not shield blast victims. Aircraft are
    /// exempt (SpectreHowitzerGun AntiAirborneVehicle/Infantry = No).
    fn spectre_orbit_blast_positions(&self) -> Vec<(ObjectId, Vec3, Team, bool)> {
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| {
                let obj = self.objects.get(&id)?;
                let is_air = obj.is_kind_of(KindOf::Aircraft) || obj.status.airborne_target;
                let alive = obj.is_alive();
                (!is_air && alive).then_some((id, obj.get_position(), obj.team, alive))
            })
            .collect()
    }

    /// Tick residual Spectre orbit fields spawned at orbit insertion.
    /// Fail-closed vs full SpectreGunshipUpdate gattling-strafe / howitzer projectile.
    pub(in super::super) fn update_spectre_orbit_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_spectre_orbit_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_spectre_orbit_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            HostSpectreOrbitDamageStream, SPECTRE_VOICE_RAPID_FIRE_SLOT,
            spectre_voice_rapid_fire_crossings,
        };
        self.apply_pending_special_power_overrides();
        if self.special_power_strikes.orbit_fields().is_empty() {
            return Ok(());
        }
        // C++ cease fire on isEffectivelyDead / cleanUp when the gunship is gone.
        // Do this before planning ticks so a dead gunship never lands another volley.
        let frame = self.frame;
        let dead_sources: Vec<ObjectId> = self
            .special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| f.source_object)
            .filter(|&src| self.spectre_orbit_source_gunship_is_dead(src))
            .collect();
        if !dead_sources.is_empty() {
            crate::game_logic::host_spectre_gunship_update::expire_orbit_fields_on_gunship_dead(
                self.special_power_strikes.orbit_fields_mut(),
                frame,
                |src| dead_sources.contains(&src),
            );
        }
        // Bind live ship position when a gunship exists. Keep the orbit-ring
        // stand-in when the residual host path has no ship object yet — C++
        // acquire always has getObject(); None here would fail-close gattling
        // on every caster-only orbit field.
        let gunship_pos: Vec<(u32, Option<Vec3>)> = self
            .special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| (f.id, self.spectre_orbit_gunship_position(f.source_object)))
            .collect();
        for (id, pos) in gunship_pos {
            if let Some(pos) = pos {
                if let Some(field) = self
                    .special_power_strikes
                    .orbit_fields_mut()
                    .iter_mut()
                    .find(|f| f.id == id)
                {
                    field.gunship_position = Some(pos);
                }
            }
        }
        self.special_power_strikes
            .advance_orbit_shoot_at(self.frame);

        let object_positions = self.spectre_orbit_filtered_positions();
        let blast_positions = self.spectre_orbit_blast_positions();

        let plans = self.special_power_strikes.plan_due_orbit_ticks(
            self.frame,
            &object_positions,
            &blast_positions,
        );
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                // Gattling acquire keeps the full C++ filter chain at apply
                // time; the howitzer blast damages everything it planned —
                // friendlies / neutrals / stealthed / fogged included
                // (RadiusDamageAffects ALLIES ENEMIES NEUTRALS).
                if hit.stream == HostSpectreOrbitDamageStream::Gattling {
                    let source_player =
                        self.spectre_orbit_source_viewer(plan.source_object, plan.source_team);
                    if !self.spectre_orbit_target_allowed_by_id(
                        plan.source_object,
                        plan.source_team,
                        source_player,
                        hit.target_id,
                    ) {
                        continue;
                    }
                }
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ SpectreHowitzerGun detonation: DamageType EXPLOSION,
                    // DeathType EXPLODED (armor multipliers + death FX routing).
                    // Gattling keeps its immediate residual path.
                    let killed = match hit.stream {
                        HostSpectreOrbitDamageStream::Howitzer => {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::combat::DamageType::Explosive;
                            self.apply_residual_damage_owned_with_effects(
                                owned_victim_id,
                                hit.damage,
                                Some(plan.source_object),
                                owned_damage_type,
                                crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
                                None,
                                effects,
                            )
                        }
                        HostSpectreOrbitDamageStream::Gattling => {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::combat::DamageType::Unresistable;
                            self.apply_residual_damage_owned_with_effects(owned_victim_id, hit.damage, Some(plan.source_object), owned_damage_type, crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(owned_damage_type), None, effects)
                        }
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            // C++ AI wide-acquire steer (:530-556): m_positionToShootAt snaps
            // to the acquired position so the gattling wind and howitzer follow
            // both track it. Applied before this tick's advance_orbit_strafe.
            if let Some(acquired) = plan.wide_acquire_position {
                if let Some(field) = self
                    .special_power_strikes
                    .orbit_fields_mut()
                    .iter_mut()
                    .find(|f| f.id == plan.field_id)
                {
                    field.position_to_shoot_at = acquired;
                }
            }

            let prev_rapid_cues = self
                .special_power_strikes
                .orbit_fields()
                .iter()
                .find(|f| f.id == plan.field_id)
                .map(|f| f.rapid_fire_voice_cues)
                .unwrap_or(0);
            self.special_power_strikes.record_orbit_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
            // C++ FiringTracker.cpp:251-255 speedUp MEAN→FAST: one
            // getPerUnitSound("VoiceRapidFire") per FAST entry, on the firing
            // unit (object + position) — same dispatch the gattling lanes do.
            let rapid_crossings = self
                .special_power_strikes
                .orbit_fields()
                .iter()
                .find(|f| f.id == plan.field_id)
                .map(|f| {
                    spectre_voice_rapid_fire_crossings(prev_rapid_cues, f.rapid_fire_voice_cues)
                })
                .unwrap_or(0);
            for _ in 0..rapid_crossings {
                self.queue_resolved_per_unit_sound(
                    plan.source_object,
                    SPECTRE_VOICE_RAPID_FIRE_SLOT,
                    true,
                    true,
                    None,
                    140,
                );
            }
        }
        self.special_power_strikes.advance_orbit_strafe(frame);
        #[cfg(feature = "game_client")]
        self.spawn_spectre_gattling_strafe_smoke(effects);

        self.special_power_strikes.prune_expired_orbit(frame);
        Ok(())
    }

    /// C++ `SpectreGunshipUpdate.cpp:598-643` — leftover `createParticleSystem`
    /// at gattling target ±5 / ground height while firing and PARTIAL_CLEAR.
    #[cfg(feature = "game_client")]
    fn spawn_spectre_gattling_strafe_smoke(
        &mut self,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) {
        use crate::game_logic::combat_particles::CombatParticleKind;
        use crate::game_logic::host_spectre_gunship_update::{
            spectre_gattling_strafe_smoke_impact, spectre_gunship_visible_for_strafe_fx,
            spectre_orbit_gattling_is_firing,
        };
        use crate::game_logic::special_power_strikes::SPECTRE_GATTLING_STRAFE_FX;

        let frame = self.frame;
        let shots: Vec<(ObjectId, Vec3)> = self
            .special_power_strikes
            .orbit_fields()
            .iter()
            .filter(|field| !field.is_expired(frame) && spectre_orbit_gattling_is_firing(field))
            .map(|field| (field.source_object, field.gattling_aim()))
            .collect();

        for (source, aim) in shots {
            let shroud = self.local_player_id().and_then(|pid| {
                std::sync::Arc::clone(self.world_services.shroud())
                    .lock()
                    .ok()
                    .and_then(|mgr| mgr.get_host_object_shroud_status(pid, source.0))
            });
            if !spectre_gunship_visible_for_strafe_fx(shroud) {
                continue;
            }
            let terrain = self.world_services.terrain();
            let random = &mut self.session_view.client_random;
            let impact = spectre_gattling_strafe_smoke_impact(
                aim,
                |x, z| {
                    let terrain = terrain.read().unwrap_or_else(|error| error.into_inner());
                    Some(terrain.get_ground_height(x, z, None))
                },
                |lo, hi| random.next_real(lo, hi),
            );
            let _ = self.combat_particles.spawn_named(
                CombatParticleKind::WeaponImpact,
                SPECTRE_GATTLING_STRAFE_FX,
                impact,
                frame,
                Some(source),
                None,
                particle_owner,
            );
        }
    }

    #[cfg(not(feature = "game_client"))]
    fn with_clientless_uplink_effects(
        &mut self,
        run: impl FnOnce(
            &mut generals_sim::special_power_strikes::HostSpecialPowerStrikeRegistry,
            &mut dyn generals_sim::special_power_strikes::ParticleUplinkEffects,
        ),
    ) {
        use crate::game_logic::host_fx_list_dispatch::{DetachedFxSource, queue_detached_fx};
        use generals_sim::special_power_strikes::DispatchOnlyUplinkEffects;

        let viewer = self.local_player_id();
        let shroud = self.world_services.shroud();
        let catalog = &self.world_services.common().ini.fx_list;
        let audio = &mut self.queued_audio_events;
        let mut dispatch = |name: &str, position, _, _, _, _| {
            queue_detached_fx(
                name,
                DetachedFxSource::Position(position),
                viewer,
                shroud,
                catalog,
                audio,
            )
        };
        run(
            &mut self.special_power_strikes,
            &mut DispatchOnlyUplinkEffects(&mut dispatch),
        );
    }

    /// C++ ParticleUplinkCannonUpdate.cpp:398-401 — the not-attacking charge
    /// staging anchors ready-to-fire at the owning structure's special-power
    /// ready frame (`m_specialPowerModule->isReady() ? now : getReadyFrame()`),
    /// not the strike impact frame. The host owns object special-power timers
    /// (countdown seconds, 30 logic frames/sec); stamps every queued
    /// ParticleCannon strike before the intensity schedule advances.
    /// Retired/missing owners keep their last stamp (Sim resolver `None`).
    fn stamp_particle_ready_frames(&mut self) {
        let frame = self.frame;
        let objects = &self.objects;
        self.special_power_strikes
            .stamp_particle_ready_frames(|source| {
                let object = objects.get(&source)?;
                for power in [
                    crate::command_system::SpecialPowerType::SuperweaponParticleCannon,
                    crate::command_system::SpecialPowerType::ParticleCannon,
                ] {
                    if object
                        .thing()
                        .template
                        .special_power_module_for_command(&power)
                        .is_some()
                    {
                        // Ready when remaining hits 0 → anchor `now` (C++ isReady);
                        // paused/disabled countdowns freeze, so the frame slides
                        // exactly like C++ pauseCountdown sliding availableOnFrame.
                        let remaining = object.special_power_countdown_seconds(&power);
                        let frames_left = (remaining.max(0.0) * 30.0).ceil() as u32;
                        return Some(frame.saturating_add(frames_left));
                    }
                }
                None
            });
    }

    /// Tick residual Particle Uplink continuous beam fields after charge residual.
    /// Manual drive + WidthGrow grow/hold/decay + outer-node honesty residual closed.
    /// Intensity schedule (CHARGING/PREPARING/ALMOST_READY/POSTFIRE/PACKING) +
    /// BeamLaunchFX residual closed.
    /// Fail-closed vs full bone-extract lasers / GPU OuterBeamWidth matrix.
    /// Swath + DamagePulseRemnant residual closed.
    pub(in super::super) fn update_particle_beam_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_particle_beam_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_particle_beam_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        // Recharge ready-countdown anchor (C++ 398-401) precedes both advance paths.
        self.stamp_particle_ready_frames();
        if self.special_power_strikes.beam_fields().is_empty() {
            self.apply_pending_special_power_overrides();
            // Queued Particle Cannon charge audio and SCUD pre-attack still run.
            self.special_power_strikes.advance_particle_intensity_schedule_with_dispatch(
                frame,
                &mut |_, _, _, _, _, _| false,
            );
            self.drain_puc_loop_audio();
            return Ok(());
        }

        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        self.apply_pending_special_power_overrides();
        let objects = &self.objects;
        self.special_power_strikes.abort_beam_fields_on_owner_disable(frame, |id| {
            objects
                .get_registered(&id)
                .is_some_and(Object::puc_live_beam_abort_disabled)
        });
        // Pre-fire intensity schedule + BeamLaunchFX + POSTFIRE/PACKING residual
        // (also advances ScudStorm PreAttack residual frame counter).
        {
            let (fx_arg_0,) = (frame,);
            #[cfg(feature = "game_client")]
            {
                let player = self.local_player_id();
                let receiver = &mut self.special_power_strikes;
                Self::with_object_fx_services(
                    &mut self.session_view,
                    &mut self.queued_audio_events,
                    player,
                    self.world_services.shroud(),
                    effects,
                    &fx_operation_environment,
                    self.world_services.terrain(),
                    &self.pathfinding_system.grid,
                    &self.logic_random,
                    |view| receiver.advance_particle_intensity_schedule_with_effects(fx_arg_0, view),
                )
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.with_clientless_uplink_effects(|registry, effects| {
                    registry.advance_particle_intensity_schedule_with_effects(fx_arg_0, effects);
                });
            }
        };
        self.drain_puc_loop_audio();
        let object_positions: Vec<(ObjectId, Vec3, Team, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
            .collect();
        // C++ SwathOfDeath rotates onto building→target, not world +X.
        {
            let (fx_arg_0,) = (&object_positions,);
            #[cfg(feature = "game_client")]
            {
                let player = self.local_player_id();
                let receiver = &mut self.special_power_strikes;
                Self::with_object_fx_services(
                    &mut self.session_view,
                    &mut self.queued_audio_events,
                    player,
                    self.world_services.shroud(),
                    effects,
                    &fx_operation_environment,
                    self.world_services.terrain(),
                    &self.pathfinding_system.grid,
                    &self.logic_random,
                    |view| receiver.bind_beam_source_axes_with_effects(fx_arg_0, view),
                )
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.with_clientless_uplink_effects(|registry, effects| {
                    registry.bind_beam_source_axes_with_effects(fx_arg_0, effects);
                });
            }
        };

        // Original common positioning point: the receiving cannon axis is now
        // admitted; ground once before any laser/scorch/reveal/damage callbacks.
        {
            let terrain = self
                .world_services
                .terrain()
                .read()
                .unwrap_or_else(|error| error.into_inner());
            self.special_power_strikes
                .advance_beam_targets(frame, terrain.map_state(), &self.logic_random);
        }

        // WidthGrow grow/hold/decay honesty sample (even when no damage pulse due).
        // Retail LASERSTATUS_DECAYING after TotalFiringTime shrinks m_currentWidthScalar.
        self.special_power_strikes.update_beam_widths(frame);

        // TotalScorchMarks / GroundHitFX / RevealRange (retail STATUS_FIRING).
        // C++: addScorch + FXList::doFXPos(m_groundHitFX) then do/undoShroudReveal
        // at current target with RevealRange (instant vision pulse, not duration).
        let scorch_events = self
            .special_power_strikes
            .apply_due_beam_scorch_reveals(frame);
        for event in &scorch_events {
            #[cfg(feature = "game_client")]
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                fx_operation_environment.player,
                self.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    crate::game_logic::special_power_strikes::apply_particle_beam_scorch_and_ground_hit_fx_with_view(
                        event,
                        view,
                    );
                },
            );
            #[cfg(not(feature = "game_client"))]
            {
                if let Some(terrain) = effects.terrain.as_mut() {
                    let position = event.position;
                    // The C++ Scorch_1 through Scorch_4 ordinals.
                    let scorch = self.session_view.client_random.next_int(0, 3);
                    terrain.add_scorch(
                        [position.x, position.z, position.y],
                        event.scorch_radius,
                        scorch,
                    );
                }
                if let Some(fx) = event.ground_hit_fx.as_deref() {
                    self.dispatch_fx_list_at_host_position(fx, event.position);
                }
            }
        }
        if !scorch_events.is_empty() {
            use crate::game_logic::special_power_strikes::PARTICLE_REVEAL_RANGE;
            use glam::Vec3 as Coord3D;
            if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
                for event in &scorch_events {
                    let mut player_mask = 0u32;
                    for (&pid, player) in &self.players {
                        if player.team == event.source_team {
                            player_mask |= 1u32 << pid.min(31);
                        }
                    }
                    if player_mask == 0 {
                        // No registered players for team: skip FOW write (honesty
                        // counters already recorded on the beam field).
                        continue;
                    }
                    // Host gameplay plane (x,z) → shroud (x,y).
                    let center = Coord3D::new(event.position.x, event.position.z, event.position.y);
                    let range = if event.reveal_range > 0.0 {
                        event.reveal_range
                    } else {
                        PARTICLE_REVEAL_RANGE
                    };
                    // Retail: do + undo same frame (pulse reveal, not duration FOW).
                    shroud_mgr.do_shroud_reveal(&center, range, player_mask);
                    shroud_mgr.queue_undo_shroud_reveal(&center, range, player_mask, 0, frame);
                }
            }
        }

        // Original range admission occurs after scorch/FX/reveal callbacks.
        let plans = self.special_power_strikes.plan_due_beam_ticks_with_objects(frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ ParticleUplinkCannonUpdate.cpp:633-634 module DamageType/DeathType.
                    let killed = {
                        let owned_victim_id = target.id;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            plan.damage_type,
                            plan.death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            self.special_power_strikes.record_beam_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.special_power_strikes.prune_expired_beam(frame);
        Ok(())
    }

    /// C++ SpectreHowitzerShell ThingFactory Object residual (orbit howitzer ticks).
    pub fn spawn_spectre_howitzer_shell_objects_for_new_spawns(&mut self) {
        self.spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::combat_particles::CombatParticleKind;
        use crate::game_logic::special_power_strikes::{
            SPECTRE_HOWITZER_FIRE_FX, SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES,
            SPECTRE_HOWITZER_SHELL_MAX_HEALTH, SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES,
            SPECTRE_HOWITZER_SHELL_OBJECT, SPECTRE_HOWITZER_SHELL_SCALE,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending = self
            .special_power_strikes
            .take_howitzer_shell_spawns_this_frame();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(SPECTRE_HOWITZER_SHELL_OBJECT) {
            let mut t = ThingTemplate::new(SPECTRE_HOWITZER_SHELL_OBJECT);
            t.add_kind_of(KindOf::Projectile)
                .set_health(SPECTRE_HOWITZER_SHELL_MAX_HEALTH)
                .set_cost(0, 0);
            // Retail WeaponObjects.ini Scale = 0.6 on the shell drawable.
            t.asset_scale = SPECTRE_HOWITZER_SHELL_SCALE;
            self.templates
                .insert(SPECTRE_HOWITZER_SHELL_OBJECT.to_string(), t);
        }
        // C++ DumbProjectileBehavior DEFAULT_MAX_LIFESPAN (10 s → 300f): the
        // shell detonates at end of life even without a HeightDie impact
        // (DumbProjectileBehavior.cpp:39-44, 561-565). HeightDie InitialDelay
        // (30f) only arms the pad-safe ground kill.
        let expires = self
            .frame
            .saturating_add(SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES);
        let frame = self.frame;
        for (source, team, pos) in pending {
            let gunship_id = self
                .spectre_orbit_bound_gunship_id(source)
                .unwrap_or(source);
            let gunship_pos = self
                .objects
                .get(&gunship_id)
                .map(|o| o.get_position())
                .unwrap_or(pos);
            // C++ SpectreGunshipUpdate.cpp:585-586 — per-unit
            // getPerUnitSound("HowitzerFire") + setObjectID on the gunship,
            // per shot. No fallback when the slot is unauthored.
            self.queue_resolved_per_unit_sound(gunship_id, "HowitzerFire", true, true, None, 150);
            // C++ Weapon.cpp:897-941 — FireFX WeaponFX_GenericTankGunNoTracer
            // plays at the gunship on every shot.
            let _ = self.combat_particles.spawn_named(
                CombatParticleKind::WeaponMuzzleFlash,
                SPECTRE_HOWITZER_FIRE_FX,
                gunship_pos,
                frame,
                Some(gunship_id),
                None,
                effects,
            );
            if let Some(oid) = self.create_object_with_script_effects(
                SPECTRE_HOWITZER_SHELL_OBJECT,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.spectre_howitzer_shell = true;
                    o.note_producer(source);
                    o.spectre_howitzer_shell_expires_frame = Some(expires);
                    o.health.maximum = SPECTRE_HOWITZER_SHELL_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        SPECTRE_HOWITZER_SHELL_MAX_HEALTH,
                        &mut self.health_events,
                    );
                    // Fall residual toward ground.
                    o.movement.velocity = Vec3::new(0.0, -14.0, 0.0);
                }
                self.special_power_strikes
                    .record_howitzer_shell_object_spawn();
            }
        }
    }

    /// Natural shell end (HeightDie impact or MaxLifespan detonate-at-end).
    pub fn update_spectre_howitzer_shell_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_spectre_howitzer_shell_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_spectre_howitzer_shell_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            SPECTRE_HOWITZER_DETONATION_FX, SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES,
            SPECTRE_HOWITZER_HEIGHT_DIE_TARGET_HEIGHT, SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES,
        };
        let frame = self.frame;
        // (id, detonation position) for shells that naturally end this frame.
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.spectre_howitzer_shell {
                    return None;
                }
                let Some(exp) = o.spectre_howitzer_shell_expires_frame else {
                    return None;
                };
                // C++ DumbProjectileBehavior::update (:561-565): lifetime end
                // demands detonation.
                if exp <= frame {
                    return Some(*id);
                }
                // C++ HeightDieUpdate with OnlyWhenMovingDown + InitialDelay:
                // the pad-safe ground kill arms only after InitialDelay (30f)
                // past spawn AND while the shell is descending.
                let spawn_frame = exp.saturating_sub(SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES);
                let descending = o.movement.velocity.y < 0.0;
                if frame
                    >= spawn_frame.saturating_add(SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES)
                    && descending
                    && o.get_position().y <= SPECTRE_HOWITZER_HEIGHT_DIE_TARGET_HEIGHT
                {
                    return Some(*id);
                }
                None
            })
            .collect();
        for id in due {
            // C++ DumbProjectileBehavior::detonate (:509-551): the detonation
            // weapon FX (ProjectileDetonationFX FX_SpectreHowitzerExplosion)
            // plays at the shell position and the projectile dies with
            // DEATH_DETONATED — the InstantDeath GENERIC routing
            // (FX_GenericMissileDeath, ALL -LASERED -DETONATED) never fires
            // for a natural detonation; it stays reserved for damage kills.
            let detonation_pos = self.objects.get(&id).map(|o| o.get_position());
            if let Some(pos) = detonation_pos {
                let _ = self.dispatch_fx_list_at_host_position_with_effects(
                    SPECTRE_HOWITZER_DETONATION_FX,
                    pos,
                    effects,
                );
                // C++ Weapon.cpp:897-941 handleProjectileDetonation — the FX
                // also registers in the host particle registry (visual parity).
                let _ = self.combat_particles.spawn_named(
                    crate::game_logic::combat_particles::CombatParticleKind::DeathExplosion,
                    SPECTRE_HOWITZER_DETONATION_FX,
                    pos,
                    frame,
                    Some(id),
                    None,
                    effects,
                );
            }
            if let Some(o) = self.objects.get_mut(&id) {
                o.status.death_type = crate::game_logic::host_usa_pilot::HostDeathType::Detonated;
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.spectre_howitzer_shell = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// C++ PoisonFieldAnthraxBomb / PoisonFieldLarge ThingFactory Object residual.
    pub fn spawn_anthrax_toxin_field_objects_for_new_fields(&mut self) {
        self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_TOXIN_FIELD_MAX_HEALTH, ANTHRAX_TOXIN_OBJECT_NAME,
            SCUD_POISON_FIELD_MAX_HEALTH, SCUD_POISON_OBJECT_NAME,
            SCUD_POISON_UPGRADED_FIELD_MAX_HEALTH, SCUD_POISON_UPGRADED_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3, u32, String)> = self
            .special_power_strikes
            .toxin_spawned_this_frame()
            .iter()
            .filter_map(|tid| {
                self.special_power_strikes
                    .toxin_fields()
                    .iter()
                    .find(|f| f.id == *tid && f.object_id.is_none())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            f.position,
                            f.expires_frame.saturating_sub(f.spawn_frame),
                            f.object_template.clone(),
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        for (tid, source, team, pos, lifetime, template) in pending {
            let max_hp = if template == SCUD_POISON_UPGRADED_OBJECT_NAME
                || template == "PoisonFieldUpgradedLarge"
            {
                SCUD_POISON_UPGRADED_FIELD_MAX_HEALTH
            } else if template == SCUD_POISON_OBJECT_NAME {
                SCUD_POISON_FIELD_MAX_HEALTH
            } else {
                ANTHRAX_TOXIN_FIELD_MAX_HEALTH
            };
            let tmpl = if template.is_empty() {
                ANTHRAX_TOXIN_OBJECT_NAME.to_string()
            } else {
                template
            };
            if !self.templates.contains_key(&tmpl) {
                let mut t = ThingTemplate::new(&tmpl);
                // C++ retail poison fields (PoisonFieldAnthraxBomb / Large /
                // UpgradedLarge) carry KindOf IMMOBILE CLEANUP_HAZARD INERT
                // NO_COLLIDE (host_toxin_tractor TOXIN_FIELD_KINDOF_CLEANUP_HAZARD)
                // + ArmorSet HazardousMaterialArmor (HAZARD_CLEANUP 100%, FLAME
                // 0% — flame cannot clean) instead of the StructureArmor fallback.
                t.add_kind_of(KindOf::Immobile)
                    .add_kind_of(KindOf::CleanupHazard)
                    .add_kind_of(KindOf::Inert)
                    .add_kind_of(KindOf::NoCollide)
                    .set_health(max_hp)
                    .set_cost(0, 0);
                t.armor_sets.push(crate::game_logic::HostArmorSet {
                    conditions: 0,
                    armor: Some(
                        crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR
                            .to_string(),
                    ),
                    damage_fx: None,
                });
                self.templates.insert(tmpl.clone(), t);
            }
            let expires = self.frame.saturating_add(lifetime.max(1));
            if let Some(oid) =
                self.create_object_with_script_effects(&tmpl, team, pos, None, effects)
            {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.anthrax_toxin_field = true;
                    o.note_producer(source);
                    o.anthrax_toxin_field_expires_frame = Some(expires);
                    // Bind the receiving module now, not by a later global name peel.
                    if let Some(native) = &o.native_lifecycle {
                        let deadline = native.first_lifetime_deadline();
                        if o.anthrax_toxin_field {
                            o.anthrax_toxin_field_expires_frame = deadline;
                        }
                        if o.nuke_radiation_field {
                            o.nuke_radiation_field_expires_frame = deadline;
                        }
                    } else {
                        o.lifetime_update = Some(
                            generals_sim::object::lifetime::LifetimeTimer {
                                expire_at_frame: expires,
                                active: true,
                            },
                        );
                    }
                    if o.thing().template.body_kind.is_none() {
                        o.health.maximum = max_hp;
                        Self::write_object_health_authority_aware(
                            o,
                            max_hp,
                            &mut self.health_events,
                        );
                    }
                }
                let _ = self.special_power_strikes.bind_toxin_object(tid, oid);
            }
        }
    }

    /// C++ NukeRadiationFieldWeapon ThingFactory Object residual.
    pub fn spawn_nuke_radiation_field_objects_for_new_fields(&mut self) {
        self.spawn_nuke_radiation_field_objects_for_new_fields_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_nuke_radiation_field_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            NUKE_RADIATION_DURATION_FRAMES, NUKE_RADIATION_FIELD_MAX_HEALTH,
            NUKE_RADIATION_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3)> = self
            .special_power_strikes
            .radiation_spawned_this_frame()
            .iter()
            .filter_map(|rid| {
                self.special_power_strikes
                    .radiation_fields()
                    .iter()
                    .find(|f| f.id == *rid && f.object_id.is_none())
                    .map(|f| (f.id, f.source_object, f.source_team, f.position))
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(NUKE_RADIATION_OBJECT_NAME) {
            let mut t = ThingTemplate::new(NUKE_RADIATION_OBJECT_NAME);
            // C++ NukeRadiationFieldWeapon retail Object residual
            // (radiation.rs NUKE_RADIATION_KIND_OF / NUKE_RADIATION_ARMOR):
            // KindOf IMMOBILE CLEANUP_HAZARD INERT NO_COLLIDE so the ambulance
            // CleanupHazardUpdate partition scan targets the field, and
            // ArmorSet HazardousMaterialArmor (HAZARD_CLEANUP 100%, FLAME 0% —
            // flame cannot clean) instead of the StructureArmor fallback.
            t.add_kind_of(KindOf::Immobile)
                .add_kind_of(KindOf::CleanupHazard)
                .add_kind_of(KindOf::Inert)
                .add_kind_of(KindOf::NoCollide)
                .set_health(NUKE_RADIATION_FIELD_MAX_HEALTH)
                .set_cost(0, 0);
            t.armor_sets.push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some(
                    crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR.to_string(),
                ),
                damage_fx: None,
            });
            self.templates
                .insert(NUKE_RADIATION_OBJECT_NAME.to_string(), t);
        }
        let expires = self.frame.saturating_add(NUKE_RADIATION_DURATION_FRAMES);
        for (rid, source, team, pos) in pending {
            if let Some(oid) = self.create_object_with_script_effects(
                NUKE_RADIATION_OBJECT_NAME,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.nuke_radiation_field = true;
                    o.note_producer(source);
                    o.nuke_radiation_field_expires_frame = Some(expires);
                    // Bind the receiving module now, not by a later global name peel.
                    if let Some(native) = &o.native_lifecycle {
                        let deadline = native.first_lifetime_deadline();
                        if o.anthrax_toxin_field {
                            o.anthrax_toxin_field_expires_frame = deadline;
                        }
                        if o.nuke_radiation_field {
                            o.nuke_radiation_field_expires_frame = deadline;
                        }
                    } else {
                        o.lifetime_update = Some(
                            generals_sim::object::lifetime::LifetimeTimer {
                                expire_at_frame: expires,
                                active: true,
                            },
                        );
                    }
                    if o.thing().template.body_kind.is_none() {
                        o.health.maximum = NUKE_RADIATION_FIELD_MAX_HEALTH;
                        Self::write_object_health_authority_aware(
                            o,
                            NUKE_RADIATION_FIELD_MAX_HEALTH,
                            &mut self.health_events,
                        );
                    }
                }
                let _ = self.special_power_strikes.bind_radiation_object(rid, oid);
            }
        }
    }

    /// C++ Medium/Intense ConnectorLaser ThingFactory Objects (STATUS_FIRING residual).
    pub fn spawn_particle_connector_laser_objects_for_new_beams(&mut self) {
        self.spawn_particle_connector_laser_objects_for_new_beams_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_particle_connector_laser_objects_for_new_beams_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_CONNECTOR_INTENSE_LASER, PARTICLE_CONNECTOR_LASER_MAX_HEALTH,
            PARTICLE_CONNECTOR_MEDIUM_LASER,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
            .special_power_strikes
            .beam_spawned_this_frame()
            .iter()
            .filter_map(|bid| {
                self.special_power_strikes
                    .beam_fields()
                    .iter()
                    .find(|f| f.id == *bid && f.connector_object_ids.is_empty())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            // Connector residual originates at caster building.
                            self.objects
                                .get(&f.source_object)
                                .map(|o| o.get_position())
                                .unwrap_or(f.position),
                            f.expires_frame.saturating_sub(f.spawn_frame),
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        for name in [
            PARTICLE_CONNECTOR_MEDIUM_LASER,
            PARTICLE_CONNECTOR_INTENSE_LASER,
        ] {
            if !self.templates.contains_key(name) {
                let mut t = ThingTemplate::new(name);
                t.add_kind_of(KindOf::Immobile)
                    .set_health(PARTICLE_CONNECTOR_LASER_MAX_HEALTH)
                    .set_cost(0, 0);
                self.templates.insert(name.to_string(), t);
            }
        }
        for (bid, source, team, pos, lifetime) in pending {
            let expires = self.frame.saturating_add(lifetime.max(1));
            // Medium connector slightly above building; intense higher toward orbit.
            let placements = [
                (
                    PARTICLE_CONNECTOR_MEDIUM_LASER,
                    Vec3::new(pos.x, pos.y + 40.0, pos.z),
                ),
                (
                    PARTICLE_CONNECTOR_INTENSE_LASER,
                    Vec3::new(pos.x, pos.y + 120.0, pos.z),
                ),
            ];
            let mut ids = Vec::new();
            for (name, cpos) in placements {
                if let Some(oid) =
                    self.create_object_with_script_effects(name, team, cpos, None, effects)
                {
                    if let Some(o) = self.objects.get_mut(&oid) {
                        o.particle_connector_laser = true;
                        o.note_producer(source);
                        o.particle_connector_laser_expires_frame = Some(expires);
                        o.health.maximum = PARTICLE_CONNECTOR_LASER_MAX_HEALTH;
                        Self::write_object_health_authority_aware(
                            o,
                            PARTICLE_CONNECTOR_LASER_MAX_HEALTH,
                            &mut self.health_events,
                        );
                    }
                    ids.push(oid);
                }
            }
            if !ids.is_empty() {
                let _ = self.special_power_strikes.bind_connector_objects(bid, &ids);
            }
        }
    }

    pub fn update_particle_connector_laser_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_connector_laser_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_connector_laser_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_connector_laser {
                    if let Some(exp) = o.particle_connector_laser_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_connector_laser = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// C++ ParticleUplinkCannon_OrbitalLaser ThingFactory Object residual.
    pub fn spawn_particle_orbital_laser_objects_for_new_beams(&mut self) {
        self.spawn_particle_orbital_laser_objects_for_new_beams_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_particle_orbital_laser_objects_for_new_beams_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_ORBITAL_LASER_MAX_HEALTH, PARTICLE_ORBITAL_LASER_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
            .special_power_strikes
            .beam_spawned_this_frame()
            .iter()
            .filter_map(|bid| {
                self.special_power_strikes
                    .beam_fields()
                    .iter()
                    .find(|f| f.id == *bid && f.object_id.is_none())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            f.position,
                            f.expires_frame.saturating_sub(f.spawn_frame),
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(PARTICLE_ORBITAL_LASER_NAME) {
            let mut t = ThingTemplate::new(PARTICLE_ORBITAL_LASER_NAME);
            t.add_kind_of(KindOf::Immobile)
                .set_health(PARTICLE_ORBITAL_LASER_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates
                .insert(PARTICLE_ORBITAL_LASER_NAME.to_string(), t);
        }
        for (bid, source, team, pos, lifetime) in pending {
            let expires = self.frame.saturating_add(lifetime.max(1));
            // Place orbital laser residual above target (retail laser origin altitude).
            let laser_pos = Vec3::new(pos.x, pos.y + 500.0, pos.z);
            if let Some(oid) = self.create_object_with_script_effects(
                PARTICLE_ORBITAL_LASER_NAME,
                team,
                laser_pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.particle_orbital_laser = true;
                    o.note_producer(source);
                    o.particle_orbital_laser_expires_frame = Some(expires);
                    o.health.maximum = PARTICLE_ORBITAL_LASER_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        PARTICLE_ORBITAL_LASER_MAX_HEALTH,
                        &mut self.health_events,
                    );
                }
                let _ = self.special_power_strikes.bind_beam_object(bid, oid);
            }
        }
    }

    pub fn update_particle_orbital_laser_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_orbital_laser_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_orbital_laser_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_orbital_laser {
                    if let Some(exp) = o.particle_orbital_laser_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_orbital_laser = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// C++ ParticleUplinkCannonTrailRemnant ThingFactory Object residual.
    pub fn spawn_particle_trail_remnant_objects_for_new_fields(&mut self) {
        self.spawn_particle_trail_remnant_objects_for_new_fields_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_particle_trail_remnant_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_REMNANT_DURATION_FRAMES, PARTICLE_REMNANT_MAX_HEALTH,
            PARTICLE_REMNANT_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3)> = self
            .special_power_strikes
            .remnant_spawned_this_frame()
            .iter()
            .filter_map(|rid| {
                self.special_power_strikes
                    .remnant_fields()
                    .iter()
                    .find(|f| f.id == *rid && f.object_id.is_none())
                    .map(|f| (f.id, f.source_object, f.source_team, f.position))
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(PARTICLE_REMNANT_OBJECT_NAME) {
            let mut t = ThingTemplate::new(PARTICLE_REMNANT_OBJECT_NAME);
            t.add_kind_of(KindOf::Immobile)
                .set_health(PARTICLE_REMNANT_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates
                .insert(PARTICLE_REMNANT_OBJECT_NAME.to_string(), t);
        }
        let expires = self.frame.saturating_add(PARTICLE_REMNANT_DURATION_FRAMES);
        for (rid, source, team, pos) in pending {
            if let Some(oid) = self.create_object_with_script_effects(
                PARTICLE_REMNANT_OBJECT_NAME,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.particle_trail_remnant = true;
                    o.note_producer(source);
                    o.particle_trail_remnant_expires_frame = Some(expires);
                    o.health.maximum = PARTICLE_REMNANT_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        PARTICLE_REMNANT_MAX_HEALTH,
                        &mut self.health_events,
                    );
                }
                let _ = self.special_power_strikes.bind_remnant_object(rid, oid);
            }
        }
    }

    pub fn update_particle_trail_remnant_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_trail_remnant_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_trail_remnant_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_trail_remnant {
                    if let Some(exp) = o.particle_trail_remnant_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_trail_remnant = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// Tick residual DamagePulseRemnant trail fields spawned by Particle Uplink
    /// beam pulses. ParticleUplinkCannonTrailRemnant Object residual closed.
    pub(in super::super) fn update_particle_remnant_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_particle_remnant_fields_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_particle_remnant_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.special_power_strikes.plan_due_remnant_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let (damage_type, death_type) =
                crate::game_logic::special_power_strikes::particle_remnant_authored_types(
                    self.weapon_definitions.as_ref(),
                );

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = damage_type;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            owned_damage_type,
                            death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            self.special_power_strikes.record_remnant_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.special_power_strikes.prune_expired_remnant(frame);
        Ok(())
    }
}

/// C++ AcademyStats::recordSpecialPowerUsed increments only when
/// `getAcademyClassificationType() == ACT_SUPERPOWER`.
fn special_power_is_act_superpower(
    world: &GameLogic,
    source: ObjectId,
    power: &crate::command_system::SpecialPowerType,
) -> bool {
    if let Some(content) = world.receiving_module_content.as_ref() {
        return world
            .host_object(source)
            .and_then(|object| object.thing().template.special_power_module_for_command(power))
            .and_then(|module| {
                content
                    .action_definitions()
                    .powers
                    .find_template(&module.special_power_template)
            })
            .is_some_and(|template| {
                template.get_academy_classification_type()
                    == game_engine::common::rts::special_power::AcademyClassificationType::Superpower
            });
    }
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;
    if HostSuperweaponKind::from_command_power(power).is_some() {
        return true;
    }
    // Retail SuperweaponCIAIntelligence / CommunicationsDownload AcademyClassify.
    if matches!(
        power,
        SpecialPowerType::CiaIntelligence | SpecialPowerType::CommunicationsDownload
    ) {
        return true;
    }
    false
}

#[cfg(all(test, feature = "game_client"))]
#[path = "beam_fx_owner_tests.rs"]
mod beam_fx_owner_tests;

#[cfg(test)]
#[path = "terrain_consumer_owner_tests.rs"]
mod terrain_consumer_owner_tests;

#[cfg(test)]
#[path = "particle_waypoint_owner_tests.rs"]
mod particle_waypoint_owner_tests;

#[cfg(test)]
#[path = "particle_drive_parity_tests.rs"]
mod particle_drive_parity_tests;
