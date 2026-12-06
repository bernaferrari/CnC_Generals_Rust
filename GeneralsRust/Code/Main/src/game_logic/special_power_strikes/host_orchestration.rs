//! Host orchestration for special-power strikes: presentation dispatch seams,
//! terrain-driven beam driving, and waypoint coupling that stay Main-owned.
//!
//! The serde'd registry, strike/field data, and every plain-data planner live
//! in `generals_sim::special_power_strikes`. This module re-supplies the exact
//! legacy call surface through an extension trait so Main consumers keep their
//! original method syntax while the state itself is sim-owned.
//!
//! C++ behavioral references: ParticleUplinkCannonUpdate.cpp:483-584 (beam
//! drive), createEffects outer-node flares, BeamLaunchFX, scorch scheduling.

use generals_sim::special_power_strikes::{
    HostSpecialPowerStrikeRegistry, HostSuperweaponKind, PARTICLE_GROUND_HIT_FX, ParticleIntensity,
    particle_outer_node_bone_position, particle_swath_position,
    PARTICLE_OUTER_EFFECT_NUM_BONES, play_particle_beam_launch_fx_with_dispatch,
};
use generals_sim::damage::{CombatDamage, DeathOutcome as HostDeathType};
use crate::game_logic::ObjectId;
use glam::Vec3;

type FxDispatch<'a> = &'a mut dyn FnMut(&str, Vec3, Option<Vec3>, f32, f32, Option<glam::Mat4>) -> bool;

fn host_dispatch_fx(
    name: &str,
    position: Vec3,
    secondary: Option<Vec3>,
    speed: f32,
    radius: f32,
    matrix: Option<glam::Mat4>,
) -> bool {
    crate::game_logic::dispatch_fx_list_at_pos_oriented(
        name, position, secondary, speed, radius, matrix,
    )
}

/// Main-owned orchestration methods for the sim-owned strike registry.
///
/// Each method preserves the exact legacy body; only the ownership of the
/// data type changed. Presentation dispatch is injected through the same
/// closures the legacy direct variants used.
pub trait HostSpecialPowerStrikeRegistryMainExt {
    /// Record impact results after GameLogic applied damage (final single wave).
    fn record_impact_complete(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
    );

    /// Record one multi-strike impact wave (or a one-shot final impact).
    fn record_impact_wave(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenters: &[Vec3],
    );

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    #[cfg(feature = "game_client")]
    fn record_impact_wave_with_view(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenters: &[Vec3],
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    );

    /// C++ NeutronMissileSlowDeathBehavior activation residual at impact.
    fn spawn_neutron_slow_death_field(
        &mut self,
        source_object: ObjectId,
        source_team: crate::game_logic::Team,
        position: Vec3,
        spawn_frame: u32,
        parent_strike_id: u32,
    ) -> u32;

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    #[cfg(feature = "game_client")]
    fn spawn_neutron_slow_death_field_with_view(
        &mut self,
        source_object: ObjectId,
        source_team: crate::game_logic::Team,
        position: Vec3,
        spawn_frame: u32,
        parent_strike_id: u32,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) -> u32;

    /// Live non-A10 DeliverPayload flight credit.
    fn credit_live_flight_impact(
        &mut self,
        kind: HostSuperweaponKind,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenter: Vec3,
    ) -> Option<u32>;

    /// Credit a live A10 warhead to its exact queued strike ID.
    fn credit_live_a10_delivery_impact(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        is_final_wave: bool,
        epicenter: Vec3,
    ) -> bool;

    /// Advance charge, beam phases, and recurring launch effects before impact.
    fn advance_particle_intensity_schedule(&mut self, current_frame: u32);

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    #[cfg(feature = "game_client")]
    fn advance_particle_intensity_schedule_with_view(
        &mut self,
        current_frame: u32,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    );

    /// Stamp each beam's cannon world position so SwathOfDeath rotates onto
    /// building→target (C++ `me->getPosition()` / leftover).
    fn bind_beam_source_axes(
        &mut self,
        object_positions: &[(ObjectId, Vec3, crate::game_logic::Team, bool)],
    );

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    #[cfg(feature = "game_client")]
    fn bind_beam_source_axes_with_view(
        &mut self,
        object_positions: &[(ObjectId, Vec3, crate::game_logic::Team, bool)],
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    );

    /// C++ ParticleUplinkCannonUpdate.cpp:483-584: position one live beam
    /// frame, then ground the shared current target before laser/scorch/damage.
    /// No consumer repositions the target or rereads terrain after callbacks.
    fn advance_beam_targets(
        &mut self,
        current_frame: u32,
        terrain: &gamelogic::terrain::TerrainLogic,
        random: &game_engine::common::random_value::SessionRandom,
    );
}

impl HostSpecialPowerStrikeRegistryMainExt for HostSpecialPowerStrikeRegistry {
    fn record_impact_complete(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
    ) {
        self.record_impact_complete_with_dispatch(
            strike_id,
            total_damage,
            objects_hit,
            objects_destroyed,
            &mut host_dispatch_fx,
        );
    }

    fn record_impact_wave(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenters: &[Vec3],
    ) {
        self.record_impact_wave_with_dispatch(
            strike_id,
            total_damage,
            objects_hit,
            objects_destroyed,
            wave_shell_count,
            is_final_wave,
            epicenters,
            &mut host_dispatch_fx,
        );
    }

    #[cfg(feature = "game_client")]
    fn record_impact_wave_with_view(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenters: &[Vec3],
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        self.record_impact_wave_with_dispatch(
            strike_id,
            total_damage,
            objects_hit,
            objects_destroyed,
            wave_shell_count,
            is_final_wave,
            epicenters,
            &mut |name, position, secondary, speed, radius, matrix| {
                crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
                    name, position, secondary, speed, radius, matrix, view,
                )
            },
        );
    }

    fn spawn_neutron_slow_death_field(
        &mut self,
        source_object: ObjectId,
        source_team: crate::game_logic::Team,
        position: Vec3,
        spawn_frame: u32,
        parent_strike_id: u32,
    ) -> u32 {
        self.spawn_neutron_slow_death_field_with_dispatch(
            source_object,
            source_team,
            position,
            spawn_frame,
            parent_strike_id,
            &mut host_dispatch_fx,
        )
    }

    #[cfg(feature = "game_client")]
    fn spawn_neutron_slow_death_field_with_view(
        &mut self,
        source_object: ObjectId,
        source_team: crate::game_logic::Team,
        position: Vec3,
        spawn_frame: u32,
        parent_strike_id: u32,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) -> u32 {
        self.spawn_neutron_slow_death_field_with_dispatch(
            source_object,
            source_team,
            position,
            spawn_frame,
            parent_strike_id,
            &mut |name, position, secondary, speed, radius, matrix| {
                crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
                    name, position, secondary, speed, radius, matrix, view,
                )
            },
        )
    }

    fn credit_live_flight_impact(
        &mut self,
        kind: HostSuperweaponKind,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        wave_shell_count: u32,
        is_final_wave: bool,
        epicenter: Vec3,
    ) -> Option<u32> {
        self.credit_live_flight_impact_with_dispatch(
            kind,
            total_damage,
            objects_hit,
            objects_destroyed,
            wave_shell_count,
            is_final_wave,
            epicenter,
            &mut host_dispatch_fx,
        )
    }

    fn credit_live_a10_delivery_impact(
        &mut self,
        strike_id: u32,
        total_damage: f32,
        objects_hit: u32,
        objects_destroyed: u32,
        is_final_wave: bool,
        epicenter: Vec3,
    ) -> bool {
        self.credit_live_a10_delivery_impact_with_dispatch(
            strike_id,
            total_damage,
            objects_hit,
            objects_destroyed,
            is_final_wave,
            epicenter,
            &mut host_dispatch_fx,
        )
    }

    fn advance_particle_intensity_schedule(&mut self, current_frame: u32) {
        self.advance_particle_intensity_schedule_with_dispatch(
            current_frame,
            &mut host_dispatch_fx,
        )
    }

    #[cfg(feature = "game_client")]
    fn advance_particle_intensity_schedule_with_view(
        &mut self,
        current_frame: u32,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        self.advance_particle_intensity_schedule_with_effects(current_frame, view)
    }

    fn bind_beam_source_axes(
        &mut self,
        object_positions: &[(ObjectId, Vec3, crate::game_logic::Team, bool)],
    ) {
        self.bind_beam_source_axes_with_dispatch(object_positions, &mut host_dispatch_fx)
    }

    #[cfg(feature = "game_client")]
    fn bind_beam_source_axes_with_view(
        &mut self,
        object_positions: &[(ObjectId, Vec3, crate::game_logic::Team, bool)],
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        self.bind_beam_source_axes_with_effects(object_positions, view)
    }

    fn advance_beam_targets(
        &mut self,
        current_frame: u32,
        terrain: &gamelogic::terrain::TerrainLogic,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        for field in &mut self.beam_fields {
            if current_frame < field.spawn_frame
                || field.is_expired(current_frame)
                || field.last_drive_update_frame == current_frame
            {
                continue;
            }
            if field.manual_target_mode || field.scripted_waypoint_mode {
                let fast = field.scripted_waypoint_mode
                    || field.manual_drive_settings.is_fast_drive(
                        field.last_driving_click_frame,
                        field.second_last_driving_click_frame,
                    );
                let mut step = field.manual_drive_settings.speed_per_frame(fast);
                let dx = field.override_destination.x - field.current_target_position.x;
                let dz = field.override_destination.z - field.current_target_position.z;
                let dy = field.override_destination.y - field.current_target_position.y;
                // Original Coord3D x/y/height accumulation in host Y-up.
                let distance = ((dx * dx + dz * dz) + dy * dy).sqrt();
                if distance < step {
                    step = distance;
                    if field.scripted_waypoint_mode {
                        if let Some((next_id, next_pos)) =
                            particle_waypoint_next(terrain, random, field.next_dest_waypoint_id)
                        {
                            field.next_dest_waypoint_id = next_id;
                            field.override_destination = next_pos;
                        }
                    }
                }
                // Keep the old vector for this step after admitting the next link.
                if distance != 0.0 {
                    field.current_target_position.x += (dx / distance) * step;
                    field.current_target_position.z += (dz / distance) * step;
                    field.manual_drive_distance_total += step;
                    field.manual_drive_applications =
                        field.manual_drive_applications.saturating_add(1);
                    if fast {
                        field.fast_drive_applications =
                            field.fast_drive_applications.saturating_add(1);
                    }
                }
            } else {
                field.current_target_position = particle_swath_position(
                    field.source_position,
                    field.position,
                    current_frame,
                    field.spawn_frame,
                    field.expires_frame,
                    field.swath_settings.swath_of_death_distance,
                    field.swath_settings.swath_of_death_amplitude,
                );
            }
            field.current_target_position.y = terrain.get_ground_height(
                field.current_target_position.x,
                field.current_target_position.z,
                None,
            );
            field.last_drive_update_frame = current_frame;
        }
    }
}

/// One source waypoint observation, borrowed from the driving session.
/// Positive link counts consume one existing stream draw, in authored link order.
fn particle_waypoint_next(
    terrain: &gamelogic::terrain::TerrainLogic,
    random: &game_engine::common::random_value::SessionRandom,
    id: u32,
) -> Option<(u32, Vec3)> {
    let waypoint = terrain.waypoints().by_id(id)?;
    let count = waypoint.get_num_links();
    if count == 0 {
        return None;
    }
    let which = (random.next_u32() % count as u32) as usize;
    let next_id = waypoint.get_link(which)?;
    let next = terrain.waypoints().by_id(next_id)?;
    let pos = next.get_location();
    Some((next.get_id(), Vec3::new(pos.x, pos.z, pos.y)))
}

pub(crate) fn particle_waypoint_initial_override(
    terrain: &gamelogic::terrain::TerrainLogic,
    random: &game_engine::common::random_value::SessionRandom,
    id: u32,
) -> Option<(u32, Vec3)> {
    particle_waypoint_next(terrain, random, id).or_else(|| {
        let pos = terrain.waypoints().by_id(id)?.get_location();
        Some((id, Vec3::new(pos.x, pos.z, pos.y)))
    })
}

/// C++ `ParticleUplinkCannonUpdate::createEffects` outer-node flares.
///
/// Attaches Light/Medium/Intense templates at FX01..FX05 ring locals so the
/// dish is not visually idle through CHARGING→FIRING.
pub fn spawn_particle_outer_node_flares(
    source: ObjectId,
    building_origin: Vec3,
    intensity: ParticleIntensity,
    particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
) {
    let name = intensity.outer_flare_name();
    if name.is_empty() {
        return;
    }
    #[cfg(feature = "game_client")]
    {
        let Some(manager) = particle_owner.particle_systems_mut() else {
            return;
        };
        if let Err(error) = manager.admit_effective_definitions() {
            log::error!("receiving Particle Uplink definitions unavailable: {error}");
            return;
        }
        let Some(template) = manager.find_template(name) else {
            return;
        };
        for i in 0..PARTICLE_OUTER_EFFECT_NUM_BONES {
            let local = particle_outer_node_bone_position(building_origin, i) - building_origin;
            let Ok(id) = manager.create_particle_system(&template, true) else {
                continue;
            };
            if let Some(system) = manager.find_particle_system_mut(id) {
                system.set_position(Vec3::new(local.x, local.z, local.y));
                system.attach_to_object(source.0);
            }
        }
    }
    #[cfg(not(feature = "game_client"))]
    let _ = (source, building_origin, particle_owner);
}

/// C++ `ParticleUplinkCannonUpdate.cpp:711-721` BeamLaunchFX at laser origin.
pub fn play_particle_beam_launch_fx(origin: Vec3) {
    play_particle_beam_launch_fx_with_dispatch(origin, &mut host_dispatch_fx);
}

/// Borrowed receiving view used by Main while the strike registry is loaned.
#[cfg(feature = "game_client")]
pub fn play_particle_beam_launch_fx_with_view(
    origin: Vec3,
    view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
) {
    play_particle_beam_launch_fx_with_dispatch(
        origin,
        &mut |name, pos, secondary, speed, radius, matrix| {
            crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
                name, pos, secondary, speed, radius, matrix, view,
            )
        },
    );
}

/// Receiving-session variant for headless Main. The scorch is applied to the
/// same terrain owner that admitted the world, then GroundHitFX is dispatched
/// synchronously, matching `ParticleUplinkCannonUpdate.cpp:603-614`.
///
/// Returns false when the receiving terrain capability is absent. GroundHitFX
/// still runs in that case, as it did when the legacy client singleton was
/// unavailable; no global scorch recipient is consulted.
pub(crate) fn apply_particle_beam_scorch_and_ground_hit_fx_with_terrain(
    position: Vec3,
    scorch_radius: f32,
    terrain: &mut Option<&mut dyn crate::game_logic::NativeTerrainEffects>,
    random: &mut game_engine::common::random_value::RandomState,
    dispatch_fx: FxDispatch<'_>,
) -> bool {
    const SCORCH_1: i32 = 0;
    const SCORCH_4: i32 = 3;
    let Some(terrain) = terrain.as_mut() else {
        let _ = dispatch_fx(PARTICLE_GROUND_HIT_FX, position, None, 0.0, 0.0, None);
        return false;
    };

    let scorch_id = random.next_int(SCORCH_1, SCORCH_4);
    terrain.add_scorch(
        [position.x, position.z, position.y],
        scorch_radius,
        scorch_id,
    );
    let _ = dispatch_fx(PARTICLE_GROUND_HIT_FX, position, None, 0.0, 0.0, None);
    true
}

/// C++ `ParticleUplinkCannonUpdate` pulse DamageInfo types.
///
/// Prefer leftover `ParticleUplinkCannonUpdateModuleData` (INI-authored).
/// Residual fallback is retail PARTICLE_BEAM / LASERED, not UNRESISTABLE.
pub fn particle_beam_authored_types(
    source_template: Option<&str>,
) -> (
    CombatDamage,
    HostDeathType,
) {
    if let Some(name) = source_template {
        if let Some(pair) = leftover_puc_authored_types(name) {
            return pair;
        }
    }
    (
        CombatDamage::ParticleBeam,
        HostDeathType::Lasered,
    )
}

fn leftover_puc_authored_types(
    template_name: &str,
) -> Option<(
    CombatDamage,
    HostDeathType,
)> {
    use std::str::FromStr;
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    for entry in tmpl.get_behavior_module_info().iter() {
        if !entry
            .name
            .as_str()
            .eq_ignore_ascii_case("ParticleUplinkCannonUpdate")
        {
            continue;
        }
        let data = entry.data.read();
        let ini_damage = data.get_ini_field("DamageType")
            .and_then(|raw| generals_sim::damage::DamageType::from_str(raw.trim()).ok())
            .map(CombatDamage::from_store);
        let ini_death = data.get_ini_field("DeathType")
            .map(|raw| parse_puc_death_type(raw.trim()));
        if let Some(damage) = ini_damage {
            return Some((
                damage,
                ini_death.unwrap_or(HostDeathType::Lasered),
            ));
        }
        if let Some(data) = data
            .downcast_ref::<gamelogic::object::behavior::ParticleUplinkCannonUpdateModuleData>(
        ) {
            return Some((
                CombatDamage::from_store(data.damage_type),
                HostDeathType::from_store(data.death_type),
            ));
        }
    }
    None
}

fn parse_puc_death_type(token: &str) -> HostDeathType {
    match token.to_ascii_uppercase().as_str() {
        "LASERED" => HostDeathType::Lasered,
        "BURNED" => HostDeathType::Burned,
        "EXPLODED" => HostDeathType::Exploded,
        "NORMAL" => HostDeathType::Normal,
        "NONE" => HostDeathType::None,
        "DETONATED" => HostDeathType::Detonated,
        _ => HostDeathType::Lasered,
    }
}

#[cfg(feature = "game_client")]
impl generals_sim::special_power_strikes::ParticleUplinkEffects
    for crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>
{
    fn dispatch(
        &mut self,
        name: &str,
        position: Vec3,
        secondary: Option<Vec3>,
        speed: f32,
        radius: f32,
        matrix: Option<glam::Mat4>,
    ) -> bool {
        crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
            name, position, secondary, speed, radius, matrix, self,
        )
    }
    fn outer_flares(&mut self, source: ObjectId, position: Vec3, intensity: ParticleIntensity) {
        spawn_particle_outer_node_flares(source, position, intensity, self);
    }
}

/// Immediate scorch + ground-hit FX applied through the driving session's
/// object-FX services view; scorch id draw order preserved (next_int(0,3)).
#[cfg(feature = "game_client")]
pub fn apply_particle_beam_scorch_and_ground_hit_fx_with_view(
    position: Vec3,
    scorch_radius: f32,
    view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
) {
    let scorch_id = view.session.client_random.next_int(0, 3);
    view.scorch(
        [position.x, position.z, position.y],
        scorch_radius,
        scorch_id,
    );
    let _ = crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
        PARTICLE_GROUND_HIT_FX,
        position,
        None,
        0.0,
        0.0,
        None,
        view,
    );
}
