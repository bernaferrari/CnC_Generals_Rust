//! Delivery radius decals and Spectre Gunship deployment/flight updates.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    /// C++ ProneUpdate residual countdown + NO_ATTACK / PRONE condition.
    /// C++ OCL DeliveryDecal: create radius decal on SW host.
    pub fn create_delivery_radius_decal(&mut self, host_id: ObjectId, target_pos: Vec3) -> bool {
        self.create_delivery_radius_decal_with_radius(host_id, target_pos, 0.0)
    }

    /// `radius <= 0` uses the host-template default (Scud/nuke). Cargo flights pass the OCL peel.
    pub fn create_delivery_radius_decal_with_radius(
        &mut self,
        host_id: ObjectId,
        target_pos: Vec3,
        radius: f32,
    ) -> bool {
        let frame = self.timing.frame;
        let owner = self
            .objects
            .get(&host_id)
            .and_then(|object| object.owner_player_id);
        let players = self.radius_decal_player_view(owner);
        let Some(obj) = self.objects.get_mut(&host_id) else {
            return false;
        };
        let ok =
            obj.create_delivery_radius_decal_with_player_view(target_pos, frame, radius, players);
        if ok {
            self.behavior.behavior_modules.radius_decal_update_reg.record_create();
            obj.status.attacking = true;
            true
        } else {
            false
        }
    }

    /// The driving native command/update validates this recipient before any
    /// callbacks. Allocation itself may fail without interrupting gameplay.
    pub(crate) fn create_delivery_radius_decal_with_effects(
        &mut self,
        host_id: ObjectId,
        target_pos: Vec3,
        radius: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let frame = self.timing.frame;
        let owner = self
            .objects
            .get(&host_id)
            .and_then(|object| object.owner_player_id);
        let players = self.radius_decal_player_view(owner);
        let Some(obj) = self.objects.get_mut(&host_id) else {
            return false;
        };
        let ok = obj.create_delivery_radius_decal_with_player_view_and_effects(
            target_pos, frame, radius, players, effects,
        );
        if ok {
            self.behavior.behavior_modules.radius_decal_update_reg.record_create();
            obj.status.attacking = true;
        }
        ok
    }

    pub(in super::super) fn create_authored_delivery_decal(
        &mut self,
        transport: ObjectId,
        target: Vec3,
        data: &generals_sim::object_creation_list::DeliverPayloadData,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_radius_decal_update::HostRadiusDecalTemplate;

        let decal = &data.delivery_decal_template;
        if data.delivery_decal_radius <= 0.0 || decal.texture_name.is_empty() {
            return;
        }
        let owner = self.objects.get(&transport).and_then(|object| object.owner_player_id);
        let players = self.radius_decal_player_view(owner);
        if let Some(object) = self.objects.get_mut(&transport) {
            let name = decal.texture_name.as_str();
            let state = object.display.appearance.radius_decal_update.get_or_insert_with(Default::default);
            state.create_radius_decal_with_player_view_and_effects(
                HostRadiusDecalTemplate {
                    name: name.into(),
                    texture: name.into(),
                    opacity_min: decal.min_opacity,
                    opacity_max: decal.max_opacity,
                    throb_frames: decal.opacity_throb_time,
                    only_visible_to_owner: decal.only_visible_to_owning_player,
                    color: decal.color,
                },
                data.delivery_decal_radius, target, self.timing.frame,
                owner.map(|id| id as i32), players, effects,
            );
            state.set_kill_when_no_longer_attacking(false);
            if !state.delivery_decal.is_empty() {
                self.behavior.behavior_modules.radius_decal_update_reg.record_create();
                object.status.attacking = true;
            }
        }
    }

    /// C++ RadiusDecalUpdate::update.
    /// C++ CheckpointUpdate (open gate for allies when clear of enemies).
    /// C++ SpectreGunshipDeploymentUpdate::initiateIntent (default
    /// Level2 tier — the no-science-context entry; retail default OrbitTime).
    pub fn initiate_spectre_gunship_deployment(
        &mut self,
        caster_id: ObjectId,
        target_pos: Vec3,
    ) -> Option<ObjectId> {
        self.initiate_spectre_gunship_deployment_with_effects(
            caster_id,
            target_pos,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn initiate_spectre_gunship_deployment_with_effects(
        &mut self,
        caster_id: ObjectId,
        target_pos: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.initiate_spectre_gunship_deployment_with_tier_with_effects(
            caster_id,
            target_pos,
            crate::game_logic::special_power_strikes::SpectreGunshipScienceTier::Level2,
            presentation_effects,
        )
    }

    /// C++ SpectreGunshipDeploymentUpdate::initiateIntent.
    ///
    /// The first passing deployment module spawns ITS GunshipTemplateName:
    /// AirF hosts resolve the module from the unlocked science tier
    /// (AirF_AmericaJetSpectreGunship1/2/3, OrbitTime 10000/15000/20000 ms);
    /// vanilla USA (no RequiredScience module) keeps AmericaJetSpectreGunship
    /// at 15000 ms. The spawned ship departs exactly when firing stops —
    /// `orbit_frames` carries the module's OrbitTime
    /// (SpectreGunshipUpdate.cpp:450).
    pub fn initiate_spectre_gunship_deployment_with_tier(
        &mut self,
        caster_id: ObjectId,
        target_pos: Vec3,
        tier: crate::game_logic::special_power_strikes::SpectreGunshipScienceTier,
    ) -> Option<ObjectId> {
        self.initiate_spectre_gunship_deployment_with_tier_with_effects(
            caster_id,
            target_pos,
            tier,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn initiate_spectre_gunship_deployment_with_tier_with_effects(
        &mut self,
        caster_id: ObjectId,
        target_pos: Vec3,
        tier: crate::game_logic::special_power_strikes::SpectreGunshipScienceTier,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_spectre_gunship_deployment::default_map_extents;
        use crate::game_logic::{KindOf, ThingTemplate};

        let (source_pos, team, plan) = {
            let obj = self.objects.get_mut(&caster_id)?;
            obj.install_spectre_gunship_deployment_if_needed();
            let source_pos = obj.get_position();
            let team = obj.team;
            // C++: select the passing module's GunshipTemplateName before the
            // spawn plan reads it. Admitted INI templates follow their
            // authored SpectreGunshipDeploymentUpdate modules and Side;
            // template-name matching applies only to bare fixtures.
            let template = spectre_gunship_template_for_caster(obj, tier);
            let dep = obj.abilities.powers.spectre_gunship_deployment.as_mut()?;
            dep.gunship_template_name = template;
            let (minx, minz, maxx, maxz) = default_map_extents();
            // Prefer live terrain extents when present.
            let (minx, minz, maxx, maxz) = if let Some(t) = self.battle.terrain.as_ref() {
                // Best-effort residual: keep default if no extent API.
                let _ = t;
                (minx, minz, maxx, maxz)
            } else {
                (minx, minz, maxx, maxz)
            };
            let plan = dep.plan_initiate(source_pos, target_pos, minx, minz, maxx, maxz);
            self.weapons.warheads.spectre_gunship_deployment_reg.record_initiate();
            (source_pos, team, plan)
        };
        let _ = source_pos;

        // C++ initiateIntent: if prior gunship exists, only `m_gunshipID = INVALID_ID`.
        // `disengageAndDepartAO` is commented out — prior ship keeps orbiting.
        // Clear prior gunship residual = unbind id, never destroy
        // (C++ never kills on recast).
        if plan.replace_prior.is_some() {
            if let Some(dep) = self
                .objects
                .get_mut(&caster_id)
                .and_then(|o| o.abilities.powers.spectre_gunship_deployment.as_mut())
            {
                dep.clear_gunship();
            }
            self.weapons.warheads.spectre_gunship_deployment_reg.record_prior_clear();
        }

        // Ensure gunship template exists.
        if !self.definitions.templates.contains_key(&plan.gunship_template) {
            let mut tpl = ThingTemplate::new(&plan.gunship_template);
            tpl.add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .set_health(500.0);
            self.definitions.templates.insert(plan.gunship_template.clone(), tpl);
        }

        let caster_owner = self.objects.get(&caster_id).and_then(|o| o.owner_player_id);
        let gunship_id = self.create_object_with_script_effects(
            &plan.gunship_template,
            team,
            plan.spawn_pos,
            None,
            presentation_effects,
        )?;
        if let Some(g) = self.objects.get_mut(&gunship_id) {
            g.work.producer_id = Some(caster_id);
            if let Some(owner) = caster_owner {
                g.owner_player_id = Some(owner);
            }
            g.template_mut().add_kind_of(KindOf::Selectable);
            g.set_orientation_with_partition_owner(plan.orientation, &mut self.partition_manager);
            // Preferred altitude.
            let mut p = g.get_position();
            p.y = plan.spawn_pos.y;
            let _ = g;
            if !self.set_owned_object_position_with_effects(gunship_id, p, self.timing.frame, presentation_effects) {
                return None;
            }
            let g = self.objects.get_mut(&gunship_id)?;
            // C++ SpectreGunshipUpdate::initiateIntent: INSERTING, doors CLOSING,
            // afterburners on, panic loco, overridable reticle dest.
            g.set_special_power_overridable_destination(
                target_pos,
                Some(crate::command_system::SpecialPowerType::SpectreGunship),
            );
        }
        let gunship_owner = self
            .objects
            .get(&gunship_id)
            .and_then(|object| object.owner_player_id);
        let gunship_players = self.radius_decal_player_view(gunship_owner);
        if let Some(g) = self.objects.get_mut(&gunship_id) {
            g.install_spectre_gunship_update_if_needed();
            let mut flight =
                crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData::default();
            if let Some(existing) = g.abilities.powers.spectre_gunship_update.as_ref() {
                flight.orbit_radius = existing.orbit_radius;
                flight.orbit_frames = existing.orbit_frames;
                flight.orbit_insertion_slope = existing.orbit_insertion_slope;
                flight.attack_area_radius = existing.attack_area_radius;
                flight.targeting_reticle_radius = existing.targeting_reticle_radius;
                flight.preferred_elevation = existing.preferred_elevation;
            }
            flight.initiate_with_player_view_and_effects(
                target_pos,
                self.timing.frame,
                gunship_owner.map(|id| id as i32),
                gunship_players,
                presentation_effects,
            );
            // C++ GUNSHIP_STATUS_ORBITING transition:
            // m_orbitEscapeFrame = frame + m_orbitFrames where m_orbitFrames
            // is the spawning module's OrbitTime (.cpp:450) — the ship departs
            // exactly when its bombardment residual ends.
            flight.orbit_frames = tier.orbit_duration_frames();
            crate::game_logic::host_spectre_gunship_update::apply_spectre_door_and_afterburner(
                g,
                flight.door_opening,
                flight.afterburners_on,
            );
            crate::game_logic::host_upgrade_module::apply_choose_locomotor_set_in(
                g,
                crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
                false,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
            g.abilities.powers.spectre_gunship_update = Some(Box::new(flight));
        }
        if let Some(dep) = self
            .objects
            .get_mut(&caster_id)
            .and_then(|o| o.abilities.powers.spectre_gunship_deployment.as_mut())
        {
            dep.bind_gunship(gunship_id);
        }
        self.weapons.warheads.spectre_gunship_deployment_reg.record_spawn();
        // C++ SpectreGunshipDeploymentUpdate::initiateIntent
        // TheGameLogic->selectObject(newGunship, TRUE, playerMask, TRUE).
        if let Some(pid) = self
            .objects
            .get(&caster_id)
            .and_then(|o| self.player_owner_for_host_object(o))
        {
            self.select_object_list(1u32 << pid.min(31), vec![gunship_id], true);
        }
        // C++ friend_enableAfterburners(TRUE) starts Afterburner per-unit sound.
        if let Some(g) = self.objects.get(&gunship_id) {
            let pos = g.get_position();
            let template_name = g.identity.template_name.clone();
            self.queue_afterburner_per_unit_sound(gunship_id, &template_name, pos, true);
        }
        if let Some(g) = self.objects.get_mut(&gunship_id) {
            g.aircraft.jet_ai.afterburner_sound_playing = true;
        }
        Some(gunship_id)
    }

    pub(in super::super::super) fn update_spectre_gunship_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_spectre_gunship_update::apply_spectre_door_and_afterburner;
        use crate::game_logic::host_upgrade_module::HostLocomotorSetKind;
        let frame = self.timing.frame;
        let draw_icon_ui = self.get_draw_icon_ui();
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.abilities.powers.spectre_gunship_update.is_some())
            .map(|(id, _)| *id)
            .collect();
        let mut destroy = Vec::new();
        let mut audio: Vec<(ObjectId, String, Vec3, bool)> = Vec::new();
        for id in ids {
            let owner = self
                .objects
                .get(&id)
                .and_then(|object| object.owner_player_id);
            let players = self.radius_decal_player_view(owner);

            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            if o.status.destroyed || !o.is_alive() {
                continue;
            }
            if o.abilities.powers.spectre_gunship_update.as_ref().is_none_or(|data| {
                data.status
                    == crate::game_logic::host_spectre_gunship_update::HostGunshipStatus::Idle
            }) {
                continue;
            }
            let pos = o.get_position();
            let facing = o.get_orientation();
            let Some(data) = o.abilities.powers.spectre_gunship_update.as_mut() else {
                continue;
            };
            let was_ab = data.afterburners_on;
            let tick = data.tick_with_player_view_and_effects(
                pos,
                facing,
                frame,
                draw_icon_ui,
                owner.map(|id| id as i32),
                players,
                presentation_effects,
            );
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, tick.pos, self.timing.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.set_velocity_per_tick(tick.vel);
            if tick.vel.length_squared() > 1.0e-6 {
                o.set_orientation_with_partition_owner(
                    tick.vel.z.p_atan2(tick.vel.x),
                    &mut self.partition_manager,
                );
            }
            apply_spectre_door_and_afterburner(o, tick.door_opening, tick.afterburners_on);
            crate::game_logic::host_upgrade_module::apply_choose_locomotor_set_in(
                o,
                if tick.panic_loco {
                    HostLocomotorSetKind::Panic
                } else {
                    HostLocomotorSetKind::Normal
                },
                false,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
            // C++ sets these once after chooseLocomotorSet(PANIC). The host
            // re-chooses every tick, which clears ultra-accurate, including orbit.
            o.set_allow_invalid_position(true);
            o.set_ultra_accurate(true);
            if was_ab != tick.afterburners_on {
                audio.push((id, o.identity.template_name.clone(), tick.pos, tick.afterburners_on));
            }
            if tick.destroy {
                destroy.push(id);
            }
        }
        for (id, template_name, pos, on) in audio {
            if let Some(o) = self.objects.get_mut(&id) {
                o.aircraft.jet_ai.afterburner_sound_playing = on;
            }
            self.queue_afterburner_per_unit_sound(id, &template_name, pos, on);
        }
        for id in destroy {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
            if let Some(o) = self.objects.get_mut(&id) {
                o.abilities.powers.spectre_gunship_update = None;
            }
        }
    }
}

fn spectre_gunship_template_for_caster(
    caster: &Object,
    tier: crate::game_logic::special_power_strikes::SpectreGunshipScienceTier,
) -> String {
    use crate::game_logic::host_spectre_gunship_deployment::{
        SPECTRE_GUNSHIP_TEMPLATE, airf_gunship_template_for_tier,
    };
    use crate::game_logic::special_power_strikes::SpectreGunshipScienceTier;

    if let Some(def) = caster
        .get_template()
        .modules
        .receiving_object_definition
        .as_deref()
    {
        let mut ungated: Option<&str> = None;
        for module in &def.behavior_modules {
            if !module
                .class_name
                .eq_ignore_ascii_case("SpectreGunshipDeploymentUpdate")
            {
                continue;
            }
            let gunship = module
                .attribute("GunshipTemplateName")
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match module
                .attribute("RequiredScience")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(science) => {
                    if SpectreGunshipScienceTier::from_science_name(science) == Some(tier)
                        && let Some(name) = gunship
                    {
                        return name.to_string();
                    }
                }
                None => {
                    if ungated.is_none() {
                        ungated = gunship;
                    }
                }
            }
        }
        if let Some(name) = ungated {
            return name.to_string();
        }
        let is_airforce_side = def.attributes.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("Side")
                && v.trim().eq_ignore_ascii_case("AmericaAirForceGeneral")
        });
        return if is_airforce_side {
            airf_gunship_template_for_tier(tier).to_string()
        } else {
            SPECTRE_GUNSHIP_TEMPLATE.to_string()
        };
    }

    let n = caster.identity.template_name.to_ascii_lowercase();
    if n.contains("airf") || n.contains("airforce") {
        airf_gunship_template_for_tier(tier).to_string()
    } else {
        SPECTRE_GUNSHIP_TEMPLATE.to_string()
    }
}

#[cfg(test)]
mod spectre_template_selection_tests {
    use super::spectre_gunship_template_for_caster;
    use crate::game_logic::host_spectre_gunship_deployment::{
        SPECTRE_GUNSHIP_TEMPLATE, SPECTRE_GUNSHIP_TEMPLATE_AIRF1, SPECTRE_GUNSHIP_TEMPLATE_AIRF3,
    };
    use crate::game_logic::special_power_strikes::SpectreGunshipScienceTier;
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use std::sync::Arc;

    fn admitted(name: &str, body: &str) -> Object {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(&format!("Object {name}\n{body}\nEnd\n"), "spectre.ini")
            .expect("parse object");
        let mut tmpl = ThingTemplate::new(name);
        tmpl.modules.receiving_object_definition =
            Some(Arc::new(parser.get_definition(name).expect("def").clone()));
        Object::new(tmpl, ObjectId(1), Team::USA)
    }

    #[test]
    fn spectre_gunship_template_follows_authored_modules_and_side_not_name() {
        let decoy = admitted(
            "AirForceDecoyCC",
            "Side = America\nBehavior = SpectreGunshipDeploymentUpdate DeployTag\n  GunshipTemplateName = AmericaJetSpectreGunship\nEnd",
        );
        assert_eq!(
            spectre_gunship_template_for_caster(&decoy, SpectreGunshipScienceTier::Level3),
            SPECTRE_GUNSHIP_TEMPLATE
        );

        let modded = admitted(
            "ModdedAirCC",
            "Side = America\nBehavior = SpectreGunshipDeploymentUpdate Deploy1\n  RequiredScience = SCIENCE_SpectreGunship1\n  GunshipTemplateName = Mod_Gunship_Mk1\nEnd\nBehavior = SpectreGunshipDeploymentUpdate Deploy3\n  RequiredScience = SCIENCE_SpectreGunship3\n  GunshipTemplateName = Mod_Gunship_Mk3\nEnd",
        );
        assert_eq!(
            spectre_gunship_template_for_caster(&modded, SpectreGunshipScienceTier::Level3),
            "Mod_Gunship_Mk3"
        );

        let renamed_airf = admitted("RenamedVanillaCC", "Side = AmericaAirForceGeneral");
        assert_eq!(
            spectre_gunship_template_for_caster(&renamed_airf, SpectreGunshipScienceTier::Level1),
            SPECTRE_GUNSHIP_TEMPLATE_AIRF1
        );

        let bare = Object::new(
            ThingTemplate::new("AirF_AmericaCommandCenter"),
            ObjectId(2),
            Team::USA,
        );
        assert_eq!(
            spectre_gunship_template_for_caster(&bare, SpectreGunshipScienceTier::Level3),
            SPECTRE_GUNSHIP_TEMPLATE_AIRF3
        );
    }
}
