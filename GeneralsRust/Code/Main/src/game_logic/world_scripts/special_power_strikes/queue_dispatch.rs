//! Special power strike queueing, receiving attack nuggets, academy stats, PUC loop audio, and view objects.
#![allow(unused_imports, non_snake_case)]
use super::*;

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
                    let terrain = read_or_recover(owner);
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
    pub(super) fn drain_puc_loop_audio(&mut self) {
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
