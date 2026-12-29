//! Special power strike queueing, receiving attack nuggets, academy stats, PUC loop audio, and view objects.
#![allow(unused_imports, non_snake_case)]
use super::*;

use crate::command_system::SpecialPowerType;
use crate::game_logic::ScriptPresentationEffects;
use crate::game_logic::special_power_strikes::{
    A10StrikeScienceTier, ArtilleryBarrageScienceTier, CarpetBombFactionTier, HostStrikePhase,
    HostSuperweaponKind, ScudStormAnthraxTier, SpectreGunshipScienceTier, StrikeDelivery,
};

/// Only the firing player's sciences can affect the selected delivery. Keep
/// the other registry tiers at their defaults without copying the science set.
#[derive(Default)]
struct StrikeTiers {
    artillery: ArtilleryBarrageScienceTier,
    spectre: SpectreGunshipScienceTier,
    scud: ScudStormAnthraxTier,
    a10: A10StrikeScienceTier,
    carpet: CarpetBombFactionTier,
}

impl StrikeTiers {
    fn resolve<'a>(
        kind: HostSuperweaponKind,
        power: &SpecialPowerType,
        team: Team,
        sciences: impl Iterator<Item = &'a str>,
    ) -> Self {
        use HostSuperweaponKind::*;
        let mut tiers = Self::default();
        match kind {
            ArtilleryBarrage => {
                tiers.artillery = ArtilleryBarrageScienceTier::highest_from_sciences(sciences)
            }
            SpectreGunship => {
                tiers.spectre = SpectreGunshipScienceTier::highest_from_sciences(sciences)
            }
            ScudStorm => tiers.scud = ScudStormAnthraxTier::highest_from_upgrades(sciences),
            A10Strike => tiers.a10 = A10StrikeScienceTier::highest_from_sciences(sciences),
            CarpetBomb => {
                tiers.carpet = match power {
                    SpecialPowerType::EarlyChinaCarpetBomb
                    | SpecialPowerType::NukeChinaCarpetBomb => CarpetBombFactionTier::China,
                    SpecialPowerType::AirForceCarpetBomb => CarpetBombFactionTier::AirForce,
                    _ => CarpetBombFactionTier::highest_from_team_and_sciences(team, sciences),
                };
            }
            _ => {}
        }
        tiers
    }
}

/// Captured before any launch callbacks. The carrier and the delayed strike
/// must agree even if the source is retired or changes owner during creation.
struct StrikeLaunch {
    source: ObjectId,
    target: Vec3,
    kind: HostSuperweaponKind,
    authored: bool,
    tiers: StrikeTiers,
}

impl GameLogic {
    #[cfg(test)]
    /// CarpetBomb faction tier stored on a queued/completed strike.
    pub fn special_power_strike_carpet_tier(
        &self,
        strike_id: u32,
    ) -> Option<crate::game_logic::special_power_strikes::CarpetBombFactionTier> {
        self.special_ops.special_power_strikes
            .get(strike_id)
            .map(|s| s.carpet_tier)
    }

    #[cfg(test)]
    pub fn special_power_strike_a10_tier(
        &self,
        strike_id: u32,
    ) -> Option<crate::game_logic::special_power_strikes::A10StrikeScienceTier> {
        self.special_ops.special_power_strikes
            .get(strike_id)
            .map(|s| s.a10_tier)
    }

    pub fn queue_special_power_strike(
        &mut self,
        power: &SpecialPowerType,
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
        power: &SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        let kind = HostSuperweaponKind::from_command_power(power)?;
        let frame = self.timing.frame;
        let source = self.objects.get(&source_object);
        let team = source.map_or(Team::Neutral, |obj| obj.team);
        let authored = source.is_some_and(|obj| {
            obj.get_template()
                .modules
                .receiving_object_definition
                .is_some()
        });
        let sciences = source
            .and_then(|obj| obj.owner_player_id)
            .and_then(|owner| self.get_player(owner))
            .into_iter()
            .flat_map(|player| player.unlocked_sciences.iter().map(String::as_str));
        let tiers = StrikeTiers::resolve(kind, power, team, sciences);

        // An authored SCUD pad orders an attack now. The weapon owns all
        // later effects, so the registry records a completed dispatch.
        let phase = if authored && kind == HostSuperweaponKind::ScudStorm {
            HostStrikePhase::Completed
        } else {
            HostStrikePhase::Queued
        };
        let id = self
            .special_ops
            .special_power_strikes
            .queue_with_all_tiers_and_random(
                kind,
                source_object,
                team,
                target_position,
                frame,
                tiers.artillery,
                tiers.spectre,
                tiers.scud,
                tiers.a10,
                phase,
                kind == HostSuperweaponKind::ArtilleryBarrage,
                &self.timing.logic_random,
            );
        let launch = StrikeLaunch {
            kind,
            source: source_object,
            target: target_position,
            authored,
            tiers,
        };
        if let Some(delivery) = self.dispatch_strike(id, &launch, effects)
            && let Some(strike) = self.special_ops.special_power_strikes.get_mut(id)
        {
            strike.delivery = delivery;
        }
        if kind == HostSuperweaponKind::CarpetBomb {
            self.special_ops.special_power_strikes.apply_carpet_tier(
                id,
                launch.tiers.carpet,
                frame,
                target_position,
            );
        }

        // C++ SpecialPowerModule.cpp:528-575 SuperweaponLaunched EVA: only
        // ParticleCannon/NuclearMissile/ScudStorm variants announce, NOT
        // BaikonurRocket / BlackMarketNuke / DetonateDirtyNuke.
        if Self::classify_superweapon_eva_power(power).is_some() {
            let source_owner_player_id = self
                .objects
                .get(&source_object)
                .and_then(|obj| obj.owner_player_id);
            self.try_eva_superweapon_launched(source_owner_player_id, kind);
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
        // Distinct from source InitiateSound (CommandXlat).
        let at_location = kind.retail_initiate_at_location_sound();
        if !at_location.is_empty() {
            self.queue_audio_event(
                AudioEventRequest::new(at_location)
                    .with_position(target_position)
                    .with_priority(180),
            );
        }
        // Activation audio.
        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        // Launch-site combat particle (not full OCL aircraft).
        let _ = self.weapons.combat_particles.spawn(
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

    /// Return a replacement impact owner only when dispatch transfers
    /// responsibility. Registration already owns artillery and all fallbacks.
    fn dispatch_strike(
        &mut self,
        id: u32,
        launch: &StrikeLaunch,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<StrikeDelivery> {
        use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
        use crate::game_logic::host_ocl_fire_weapon_attack::{
            OclNuggetKind, ocl_nugget_for_host_kind,
        };
        use crate::game_logic::host_ocl_special_power::special_power_template_for_host_kind;
        use HostSuperweaponKind::*;

        let StrikeLaunch {
            source,
            target,
            kind,
            authored,
            ref tiers,
        } = *launch;
        // Each power has exactly one launch path. Running the generic OCL
        // alongside a dedicated DeliverPayload spawner would duplicate jets.
        match kind {
            ParticleCannon => self.configure_particle_launch(id, source, target),
            SpectreGunship => {
                // SpectreGunshipUpdate.cpp:532 disables wide acquisition for humans.
                if self
                    .objects
                    .get(&source)
                    .and_then(|obj| self.player_owner_for_host_object(obj))
                    .is_some_and(|owner| !self.is_local_player(owner))
                {
                    self.special_ops
                        .special_power_strikes
                        .note_spectre_ai_controller(source);
                }
                let _ = self.initiate_spectre_gunship_deployment_with_tier_with_effects(
                    source,
                    target,
                    tiers.spectre,
                    effects,
                );
            }
            CarpetBomb => {
                self.spawn_carpet_bomb_flight_with_effects(source, target, tiers.carpet, effects)?;
                return Some(StrikeDelivery::Carpet);
            }
            ArtilleryBarrage => {
                let _ = self.spawn_artillery_barrage_flight_with_effects(
                    source,
                    target,
                    tiers.artillery,
                    Some(id),
                    effects,
                );
            }
            A10Strike => {
                self.spawn_a10_strike_flight_for_strike_with_effects(
                    source, target, tiers.a10, id, effects,
                )?;
                return Some(StrikeDelivery::A10);
            }
            DaisyCutter => {
                // The same button selects MOAB through its first owned UpgradeOCL.
                let template = special_power_template_for_host_kind(kind.label())
                    .unwrap_or("SuperweaponDaisyCutter");
                let tier = self
                    .plan_ocl_special_power(template, source, target)
                    .map(|plan| DaisyFlightPayloadTier::from_ocl_name(&plan.ocl_name))
                    .unwrap_or(DaisyFlightPayloadTier::DaisyCutter);
                let _ = self.spawn_daisy_cutter_flight_with_effects(source, target, tier, effects);
            }
            AnthraxBomb => {
                let launched = self.spawn_anthrax_bomb_flight_with_effects(source, target, effects);
                // An authored no-op must suppress the fallback blast too.
                return (authored || launched.is_some()).then_some(StrikeDelivery::Anthrax);
            }
            ScudStorm if authored => self.execute_receiving_scud_attack(source, target, effects),
            ScudStorm => {
                self.create_delivery_radius_decal_with_effects(source, target, 0.0, effects);
                let OclNuggetKind::Attack(ocl) = ocl_nugget_for_host_kind(kind.label())? else {
                    return None;
                };
                return self
                    .execute_ocl_attack_with_effects(ocl, source, target, effects)
                    .then_some(StrikeDelivery::Scud);
            }
            NuclearMissile | CruiseMissile => {
                let OclNuggetKind::FireWeapon(ocl) = ocl_nugget_for_host_kind(kind.label())? else {
                    return None;
                };
                let primary = self
                    .objects
                    .get(&source)
                    .map_or(target, |object| object.get_position());
                let missile = self
                    .execute_ocl_fire_weapon_with_effects(ocl, source, primary, target, effects)?;
                // Only a live neutron missile takes over the delayed blast.
                if kind == NuclearMissile
                    && self
                        .objects
                        .neutron_missile_flight(missile)
                        .is_some_and(|flight| !flight.is_cruise)
                {
                    return Some(StrikeDelivery::Neutron);
                }
            }
            NapalmStrike => {
                let template = special_power_template_for_host_kind(kind.label())?;
                let _ =
                    self.execute_ocl_special_power_with_effects(template, source, target, effects);
            }
        }
        None
    }

    /// ParticleUplinkCannonUpdate.cpp:260-268. Scripted waypoints take
    /// priority over the manual hold used for a player's click.
    fn configure_particle_launch(&mut self, id: u32, source: ObjectId, target: Vec3) {
        let registry = &mut self.special_ops.special_power_strikes;
        let by_script = registry.take_script_fired_special_power(source);
        let waypoint = registry.take_scripted_waypoint_special_power(source);
        let Some(strike) = registry.get_mut(id) else {
            return;
        };
        // Keep the firing object's settings even after it retires.
        if let Some(settings) = self
            .objects
            .get(&source)
            .and_then(|obj| obj.get_template().particle_uplink_settings())
        {
            strike.uplink_settings = settings;
        }
        if let Some(waypoint) = waypoint {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let (next, position) =
                crate::game_logic::special_power_strikes::particle_waypoint_initial_override(
                    terrain.waypoints(),
                    &self.timing.logic_random,
                    waypoint,
                )
                .unwrap_or((waypoint, target));
            strike.steering.scripted_waypoint_mode = true;
            strike.steering.next_dest_waypoint_id = next;
            strike.steering.waypoint_override = position;
        } else if !by_script {
            strike.steering.manual_beam_hold = true;
        }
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
                .modules.receiving_object_definition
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
        let frame = self.timing.frame;
        // Even an empty decal replaces the previous marker.
        let Some(source) = self.objects.get_mut(&source_id) else {
            return;
        };
        let rd = source
            .display.appearance.radius_decal_update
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
    /// on CHARGING / PREPARING / FIRING.
    pub(super) fn drain_puc_loop_audio(&mut self) {
        let events = self.special_ops.special_power_strikes.take_puc_loop_audio_this_frame();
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

        if !self.definitions.templates.contains_key(VIEW_OBJECT_TEMPLATE) {
            let mut t = ThingTemplate::new(VIEW_OBJECT_TEMPLATE);
            t.add_kind_of(KindOf::Unattackable)
                .set_health(1.0)
                .set_cost(0, 0);
            self.definitions.templates.insert(VIEW_OBJECT_TEMPLATE.to_string(), t);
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
                o.sensors.vision.vision_range = range;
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
        let frame = self.timing.frame;
        let fow_reveal_ok = {
            let shroud = std::sync::Arc::clone(self.services.world_services.shroud());
            let mut shroud_mgr = match shroud.lock() {
                Ok(mgr) => mgr,
                Err(_) => {
                    self.special_ops.special_power_strikes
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

        self.special_ops.special_power_strikes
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
    if let Some(content) = world.definitions.object_content.receiving_module_content.as_ref() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, ThingTemplate};

    #[test]
    fn carpet_flight_and_impact_pattern_use_the_same_controlling_player_science() {
        let mut world = GameLogic::new();
        let mut air_force = Player::new(1, Team::USA, "Air Force", true);
        air_force
            .unlocked_sciences
            .insert("AirF_SUPERWEAPON_CarpetBomb".into());
        world.add_player(air_force);
        world.add_player(Player::new(2, Team::USA, "USA", false));
        let mut base = ThingTemplate::new("TestCommandCenter");
        base.add_kind_of(KindOf::Structure).set_health(5000.0);
        world
            .definitions
            .templates
            .insert("TestCommandCenter".into(), base);

        for (owner, tier) in [
            (1, CarpetBombFactionTier::AirForce),
            (2, CarpetBombFactionTier::America),
        ] {
            let source = world
                .create_object_for_player("TestCommandCenter", owner, Vec3::ZERO)
                .unwrap();
            let id = world
                .queue_special_power_strike(
                    &SpecialPowerType::CarpetBomb,
                    source,
                    Vec3::new(200.0, 0.0, 0.0),
                )
                .unwrap();
            let strike = world.special_ops.special_power_strikes.get(id).unwrap();
            assert_eq!(strike.carpet_tier, tier);
            assert_eq!(strike.delivery, StrikeDelivery::Carpet);
            assert_eq!(strike.targets.points.len(), tier.bomb_count() as usize);
            let bombers = world.objects.registered().filter(|(_, object)| {
                object.work.producer_id == Some(source)
                    && object.identity.template_name == tier.transport()
                    && object.owner_player_id == Some(owner)
            });
            assert_eq!(bombers.count(), 1);
        }
    }
}
