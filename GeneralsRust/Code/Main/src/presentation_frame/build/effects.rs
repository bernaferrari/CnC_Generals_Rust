//! Projectile visuals and one-shot event delivery for a single publication.
use super::*;

impl FrameEffects {
    pub(super) fn freeze(
        logic: &GameLogic,
        world_env: &PresentationWorldEnv,
        fow_grid: &PresentationFowGrid,
        emoticon_candidates: Vec<(u64, ObjectId)>,
    ) -> Self {
        let particle_systems: Vec<PresentationParticleSystem> = logic
            .combat_particles()
            .systems_in_id_order()
            .map(PresentationParticleSystem::from_combat_entry)
            .collect();

        let laser_beams = freeze_weapon_lasers(logic);
        let projectile_streams = freeze_projectile_streams(logic);

        // DumbProjectileBehavior writes the pose without changing the Draw
        // condition bank. Freeze the receiving source and environment here.
        use crate::game_logic::host_enum_table_residual::{night_model_bit, snow_model_bit};
        let projectile_conditions = (u128::from(world_env.night_model_condition)
            << night_model_bit())
            | (u128::from(world_env.is_snow) << snow_model_bit());
        let projectiles: Vec<PresentationProjectile> = logic
            .combat_system()
            .get_projectiles()
            .values()
            .map(|projectile| {
                PresentationProjectile::from_receiving_combat(
                    projectile,
                    logic,
                    projectile_conditions,
                )
            })
            .collect();

        // InGameUI floating text + MoneyPickUp Anim2D: freeze host registries.
        let mut floating_texts = collect_presentation_floating_texts(logic);
        for (_, obj_id) in emoticon_candidates {
            let Some(obj) = logic.host_object(obj_id) else {
                continue;
            };
            let pos = obj.get_position();
            floating_texts.push(PresentationFloatingText::from_parts(
                PresentationFloatingTextKind::Emoticon,
                obj.display.appearance.emoticon.name.clone(),
                obj.display.appearance.emoticon.name.clone(),
                glam::Vec3::new(pos.x, pos.y + 12.0, pos.z),
                (255, 255, 200, 255),
                0,
                logic.timing.frame,
                obj.id,
            ));
        }
        let world_anims = collect_presentation_world_anims(logic);

        Self {
            script_skybox_enabled: logic.peek_script_skybox_enabled(),
            #[cfg(feature = "game_client")]
            airborne: super::super::environment::visible_air(logic, fow_grid),
            #[cfg(feature = "game_client")]
            nuclear_bursts: super::super::environment::visible_bursts(logic, fow_grid),
            particle_systems,
            laser_beams,
            // Native publication appends lines from the receiving client.
            scene_lines: Vec::new(),
            projectile_streams,
            projectiles,
            floating_texts,
            world_anims,
        }
    }
}

fn freeze_projectile_streams(logic: &GameLogic) -> Vec<PresentationProjectileStream> {
    // GunfireTracker::hoses renders enhanced streams. Skip the simulation
    // snapshot entirely, including the copy of every stream's points.
    if logic.rules.motion_rules.enhanced() {
        return Vec::new();
    }
    let mut streams: Vec<_> = logic
        .projectile_stream_snapshot()
        .into_iter()
        .map(|(shooter_id, stream_name, points, target_id)| {
            let authored = logic
                .definitions.object_content.receiving_module_content
                .as_ref()
                .and_then(|content| content.admitted_template(&stream_name))
                .and_then(|template| {
                    template.draw_modules().iter().find_map(|entry| {
                        let guard = entry.data.read();
                        guard
                            .as_any()
                            .downcast_ref::<gamelogic::object::draw::W3DProjectileStreamDrawModuleData>()
                            .map(|data| {
                                (
                                    data.texture_name.as_str().to_string(),
                                    data.width,
                                    data.tile_factor,
                                    data.scroll_rate,
                                )
                            })
                    })
                });
            let (texture_name, width, tile_factor, scroll_rate) = match authored {
                Some((tex, w, tf, sr)) => (tex, Some(w), Some(tf), Some(sr)),
                None => (String::new(), None, None, None),
            };
            PresentationProjectileStream {
                shooter_id,
                stream_name,
                points: points.into_iter().map(|p| (p.x, p.y, p.z)).collect(),
                target_id,
                texture_name,
                width,
                tile_factor,
                scroll_rate,
            }
        })
        .collect();

    // The legacy driver publishes completed Z-up ribbons. Never tick its
    // projectiles here, or connect lines separated by a retarget or death.
    for ribbon in
        gamelogic::weapon::WeaponStore::visible_projectile_streams(&logic.services.world_services)
    {
        let geometry = ribbon.geometry;
        for line in geometry.lines {
            streams.push(PresentationProjectileStream {
                shooter_id: ObjectId(ribbon.shooter_id),
                stream_name: ribbon.stream_name.clone(),
                points: line.into_iter().map(|p| (p.x, p.z, p.y)).collect(),
                target_id: ribbon.target_id.map(ObjectId),
                texture_name: geometry.texture_name.as_str().to_owned(),
                width: Some(geometry.width),
                tile_factor: Some(geometry.tile_factor),
                scroll_rate: Some(geometry.scroll_rate),
            });
        }
    }
    streams
}

fn freeze_weapon_lasers(logic: &GameLogic) -> Vec<PresentationLaserBeam> {
    let active_lasers = logic.active_weapon_lasers();
    let mut laser_beams = Vec::with_capacity(active_lasers.len());
    // Weapon.ini LaserName residual beams (combat fire path).
    if !active_lasers.is_empty() {
        let terrain = crate::read_or_recover(logic.services.world_services.terrain());
        let geometry = terrain.geometry();
        for (i, l) in active_lasers
            .iter()
            .filter(|l| l.is_active_at(logic.timing.frame))
            .enumerate()
        {
            let mid = Vec3::new(
                (l.from_x + l.to_x) * 0.5,
                (l.from_y + l.to_y) * 0.5,
                (l.from_z + l.to_z) * 0.5,
            );
            let (gh, from_terrain) = match logic.terrain_height_with_geometry(mid, geometry) {
                Some(h) if h.is_finite() => (h, true),
                _ => (PRESENTATION_DEFAULT_GROUND_HEIGHT, false),
            };
            laser_beams.push(PresentationLaserBeam::from_weapon_laser(
                l,
                i as u32,
                gh,
                from_terrain,
            ));
        }
    }
    laser_beams
}

/// Deliver each completed receipt once, in the same order the HUD and
/// audio systems observe. A query-only frame leaves discharges pending.
pub(super) fn freeze_events(
    logic: &mut GameLogic,
    discharges: Vec<crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent>,
) -> (
    Vec<PresentationEvent>,
    crate::game_logic::host_eva_log::EvaDelivery,
) {
    let destroyed_len = logic.combat_particles().destroyed_this_frame().len();
    let radar_notifications = logic.radar_notification_snapshot();
    let spawned_len = logic.combat_particles().spawned_this_frame().len();
    let mut events = Vec::with_capacity(
        destroyed_len + radar_notifications.len() + discharges.len() + spawned_len,
    );
    for (id, team) in logic.combat_particles().destroyed_this_frame() {
        events.push(PresentationEvent::ObjectDestroyed {
            id: *id,
            team: *team,
        });
    }
    // Freeze pending radar texts (UI drain later remains authoritative consumer).
    for entry in radar_notifications {
        events.push(PresentationEvent::RadarMessage {
            team: Team::Neutral, // host residual: text is global/team-agnostic here
            text: entry.text,
            args: entry.args,
            position: entry.position,
            kind: entry.kind as u8,
        });
    }
    // Drain: freeze this frame's completions into the snapshot (sole consumer).
    for ev in logic.feedback.construction_events.drain() {
        events.push(PresentationEvent::ConstructionComplete {
            id: ev.id,
            template: ev.template_name,
        });
    }
    for up in logic.host_upgrades().completed_this_frame_snapshot() {
        events.push(PresentationEvent::UpgradeComplete {
            name: up.name,
            player_id: up.player_id,
            team: up.team,
            units_affected: up.units_affected,
        });
    }
    // Consume this match’s completed production receipts exactly once.
    for ev in logic.events.production_events.take_completed() {
        let crate::game_logic::host_production_log::HostProductionEvent::Complete {
            producer,
            template_name,
            spawned,
        } = ev;
        events.push(PresentationEvent::ProductionComplete {
            producer,
            template: template_name,
            spawned,
        });
    }
    for ev in logic.events.ownership_events.take_completed() {
        events.push(PresentationEvent::OwnerChanged {
            id: ev.object,
            team: ev.team,
        });
    }
    for ev in logic.events.attack_events.take_completed() {
        events.push(PresentationEvent::AttackTargeted {
            attacker: ev.attacker,
            target: Some(ev.target),
        });
    }
    // A presentation frame can follow several fixed logic steps. Freeze
    // every real accepted discharge in order; the renderer must never
    // infer recoil from the lossy AI fire-intent residual.
    for ev in discharges {
        events.push(PresentationEvent::WeaponDischarged {
            source: ev.source,
            weapon_slot: ev.weapon_slot,
            fired_barrel: ev.fired_barrel,
            sequence: ev.sequence,
            logic_frame: ev.logic_frame,
            visual_plan: ev.visual_plan,
        });
    }
    // FireSound loop drain is a sibling of attack_log (not nested).
    // Nested drain only ran when attack_log was non-empty and could drop loops.
    for ev in logic
        .weapons
        .combat_system
        .fire_sound_loop_events
        .take_completed()
    {
        if ev.start {
            events.push(PresentationEvent::WeaponFireLoopStarted {
                unit: ev.unit,
                sound: ev.sound,
            });
        } else {
            events.push(PresentationEvent::WeaponFireLoopStopped {
                unit: ev.unit,
                sound: ev.sound,
            });
        }
    }
    for ev in logic.feedback.movement_events.take_completed() {
        if let Some(destination) = ev.destination {
            events.push(PresentationEvent::MoveOrdered {
                unit: ev.unit,
                destination,
                session: ev.session,
                logic_frame: ev.logic_frame,
                sequence: ev.sequence,
            });
        }
    }
    for ev in logic.feedback.health_events.take_last_damage() {
        events.push(PresentationEvent::DamageApplied {
            target: ev.target,
            amount: ev.amount,
            source: ev.source,
            destroyed: ev.destroyed,
        });
        // C++ addFloatingText is cash-only (Player.cpp / AutoDeposit /
        // SupplyCenter / crates). Do not invent CombatDamage -N floaters.
    }

    for ev in logic.feedback.health_events.take_last_heal() {
        events.push(PresentationEvent::HealApplied {
            target: ev.target,
            health: ev.health,
        });
    }
    for ev in logic.events.economy_events.take_completed() {
        events.push(PresentationEvent::EconomyChanged {
            player_id: ev.player_id,
            supplies: ev.supplies,
            power_available: ev.power_available,
        });
    }
    let eva_delivery = logic.feedback.eva_announcements.take_delivery();
    // SetEnabled clears waiting speech latches even for repeated true.
    // HUD diagnostics expose only requests remaining after the last control.
    if eva_delivery.enabled {
        let first = eva_delivery
            .operations
            .iter()
            .rposition(|op| {
                matches!(
                    op,
                    crate::game_logic::host_eva_log::EvaOperation::SetEnabled(_)
                )
            })
            .map_or(0, |i| i + 1);
        for operation in &eva_delivery.operations[first..] {
            if let crate::game_logic::host_eva_log::EvaOperation::Request(event) = operation {
                events.push(PresentationEvent::EvaAlert {
                    name: crate::game_logic::host_eva_log::eva_event_audio_name(*event),
                });
            }
        }
    }
    for pid in logic.combat_particles().spawned_this_frame() {
        if let Some(entry) = logic.combat_particles().get(*pid) {
            events.push(PresentationEvent::ParticleSystemSpawned {
                id: entry.id,
                kind: entry.kind,
                template_name: entry.template_name.clone(),
                position: entry.position,
            });
        }
    }
    (events, eva_delivery)
}
