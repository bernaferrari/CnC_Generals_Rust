//! Host combat `impl GameLogic` — `registries`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::*;

use crate::read_or_recover;

mod container_evacuation_and_rappel;
mod strike_missile_flights;
mod artillery_delivery;
mod support_flights;
#[cfg(test)]
mod garrison_evac_door_tests;
#[cfg(test)]
mod support_flight_owner_tests;

mod garrison_exit;

#[path = "a10_delivery.rs"]
mod a10_delivery;

#[cfg(test)]
#[path = "a10_delivery_tests.rs"]
mod a10_delivery_tests;

#[cfg(test)]
#[path = "rappel_kill_owner_tests.rs"]
mod rappel_kill_owner_tests;

fn garrison_evac_rand(seed: u32, lo: f32, hi: f32) -> f32 {
    let t = (seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) >> 8) as f32
        / ((1u32 << 24) as f32);
    lo + (hi - lo) * t
}

/// C++ GarrisonContain::exitObjectViaDoor EVAC_TO_LEFT / EVAC_TO_RIGHT.
fn garrison_evac_side_points(
    origin: glam::Vec3,
    yaw: f32,
    major: f32,
    minor: f32,
    evac: u8,
    seed: u32,
) -> (glam::Vec3, glam::Vec3) {
    let scalar = if evac == 1 { 1.0 } else { -1.0 };
    let door_x = garrison_evac_rand(seed, -major / 4.0, major / 4.0);
    let door_y = garrison_evac_rand(seed.wrapping_add(1), minor / 2.0, minor * 2.0) * scalar;
    let walk_x = garrison_evac_rand(seed.wrapping_add(2), -major, major);
    let walk_y = minor * 10.0 * scalar;
    let (sin, cos) = yaw.p_sin_cos();
    let start = glam::Vec3::new(
        origin.x + door_x * cos - door_y * sin,
        origin.y,
        origin.z + door_x * sin + door_y * cos,
    );
    let end = glam::Vec3::new(
        origin.x + walk_x * cos - walk_y * sin,
        origin.y,
        origin.z + walk_x * sin + walk_y * cos,
    );
    (start, end)
}

/// C++ GarrisonContain::exitObjectViaDoor cliff-bunker start walk.
/// If the building origin is not standable, try front then back along facing.
fn garrison_evac_cliff_start(
    origin: glam::Vec3,
    yaw: f32,
    major: f32,
    grid: &super::super::pathfinding::PathfindingGrid,
) -> glam::Vec3 {
    use generals_sim::pathfinding::SURFACE_GROUND;
    if grid.width() <= 0 || grid.height() <= 0 {
        return origin;
    }
    let standable = |pos: glam::Vec3| {
        let cell = grid.world_to_grid(pos);
        grid.is_valid_pos(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false)
    };
    if standable(origin) {
        return origin;
    }
    let (sin, cos) = yaw.p_sin_cos();
    let mut front = origin;
    front.x -= major * cos;
    front.z -= major * sin;
    if standable(front) {
        return front;
    }
    let mut back = origin;
    back.x += major * cos;
    back.z += major * sin;
    if standable(back) {
        return back;
    }
    origin
}

/// C++ EVAC_BURST_FROM_CENTER: end starts at start, then
/// `Pathfinder::adjustToPossibleDestination` so the occupant walks out.
fn garrison_evac_burst_end(
    start: glam::Vec3,
    major: f32,
    grid: &super::super::pathfinding::PathfindingGrid,
    ground: &PathfindingGround<'_>,
) -> glam::Vec3 {
    use generals_sim::pathfinding::SURFACE_GROUND;
    let cell_size = grid.grid_size().max(1.0);
    if grid.width() > 0 && grid.height() > 0 {
        let seed = grid.world_to_grid(start);
        if let Some(adj) = grid.adjust_destination(seed, SURFACE_GROUND, false, 400, ground) {
            let world = grid.grid_to_world(adj, ground);
            let dx = world.x - start.x;
            let dz = world.z - start.z;
            if dx * dx + dz * dz > 0.25 {
                return glam::Vec3::new(world.x, start.y, world.z);
            }
        }
    }
    // Empty / unstamped grid: first C++ spiral step is +X. Still leave the
    // enclosing footprint so burst does not idle at the origin.
    glam::Vec3::new(start.x + major.max(cell_size), start.y, start.z)
}

#[cfg(test)]
pub(in super::super) fn garrison_evac_side_points_for_test(
    origin: glam::Vec3,
    yaw: f32,
    major: f32,
    minor: f32,
    evac: u8,
    seed: u32,
) -> (glam::Vec3, glam::Vec3) {
    garrison_evac_side_points(origin, yaw, major, minor, evac, seed)
}

impl GameLogic {
    pub fn is_paused(&self) -> bool {
        self.timing.is_paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.set_paused_with_music(paused, true);
    }

    pub fn set_paused_with_music(&mut self, paused: bool, pause_music: bool) {
        if std::mem::replace(&mut self.timing.is_paused, paused) == paused {
            return;
        }
        // C++ GameLogic::setGamePaused (GameLogic.cpp:4164-4222): music stops
        // and resumes with the game only when `pause_music` is set.
        use game_engine::common::audio::with_engine_audio;
        use generals_game_domain::audio::AudioAffect;
        let affected: &[AudioAffect] = if pause_music {
            &[AudioAffect::All]
        } else {
            &[AudioAffect::Sound, AudioAffect::Sound3D, AudioAffect::Speech]
        };
        with_engine_audio(self.services.world_services.common(), |audio| {
            for &affect in affected {
                if paused {
                    audio.pause_audio(affect);
                } else {
                    audio.resume_audio(affect);
                }
            }
        });
        log::debug!("Game {}", if paused { "paused" } else { "unpaused" });
    }

    /// Host combat particle registry (kill/fire feedback). Fail-closed residual.
    pub fn combat_particles(&self) -> &crate::game_logic::combat_particles::CombatParticleHost {
        &self.weapons.combat_particles
    }

    /// Host combat system (projectiles) for presentation freeze.
    pub fn combat_system(&self) -> &crate::game_logic::combat::CombatSystem {
        &self.weapons.combat_system
    }

    pub fn combat_system_mut(&mut self) -> &mut crate::game_logic::combat::CombatSystem {
        &mut self.weapons.combat_system
    }

    /// Mutable access for tests / presentation drain of frame events.
    pub fn combat_particles_mut(
        &mut self,
    ) -> &mut crate::game_logic::combat_particles::CombatParticleHost {
        &mut self.weapons.combat_particles
    }

    /// Host superweapon strike registry (queue + complete residual).
    pub fn special_power_strikes(
        &self,
    ) -> &crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry {
        &self.special_ops.special_power_strikes
    }

    /// Mutable host superweapon strike registry (tests / presentation drain).
    pub fn special_power_strikes_mut(
        &mut self,
    ) -> &mut crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry {
        &mut self.special_ops.special_power_strikes
    }

    #[cfg(test)]
    /// Host America Paradrop / Airborne mission registry (queue + drop residual).
    pub fn host_paradrops(&self) -> &crate::game_logic::host_paradrop::HostParadropRegistry {
        &self.special_ops.deployments.host_paradrops
    }

    #[cfg(test)]
    /// Host GLA Rebel Ambush mission registry (queue + spawn residual).
    pub fn host_ambushes(&self) -> &crate::game_logic::host_ambush::HostAmbushRegistry {
        &self.special_ops.deployments.host_ambushes
    }

    #[cfg(test)]
    /// Host USA Leaflet Drop mission registry (queue + delayed disable residual).
    pub fn host_leaflet_drops(
        &self,
    ) -> &crate::game_logic::host_leaflet_drop::HostLeafletDropRegistry {
        &self.special_ops.deployments.host_leaflet_drops
    }

    #[cfg(test)]
    /// Host GLA Sneak Attack mission registry (queue + tunnel spawn residual).
    pub fn host_sneak_attacks(
        &self,
    ) -> &generals_sim::sneak_attack::HostSneakAttackRegistry {
        &self.special_ops.deployments.host_sneak_attacks
    }

    /// Host upgrade research registry (queue + complete residual).
    pub fn host_upgrades(&self) -> &crate::game_logic::host_upgrades::HostUpgradeRegistry {
        &self.behavior.upgrade_effects.host_upgrades
    }

    /// Mutable host upgrade research registry (tests / honesty drain).
    pub fn host_upgrades_mut(
        &mut self,
    ) -> &mut crate::game_logic::host_upgrades::HostUpgradeRegistry {
        &mut self.behavior.upgrade_effects.host_upgrades
    }

    #[cfg(test)]
    /// Total residual cash credited from Supply Lines drop-off boost (observability).
    pub fn supply_lines_bonus_cash_total(&self) -> u32 {
        self.observations.support.supply_lines_bonus_cash_total
    }

    #[cfg(test)]
    /// Residual Black Market deposit count (observability).
    pub fn black_market_deposits(&self) -> u32 {
        self.economy.income.black_markets.deposits()
    }

    #[cfg(test)]
    /// Total residual cash credited via Black Market AutoDeposit (observability).
    pub fn black_market_cash_total(&self) -> u32 {
        self.economy.income.black_markets.cash_total()
    }

    #[cfg(test)]
    /// Total residual cash from Oil Derrick periodic AutoDeposit (observability).
    pub fn oil_derrick_cash_total(&self) -> u32 {
        self.economy.income.oil_derricks.cash_total()
    }

    #[cfg(test)]
    /// Total residual cash from Oil Derrick InitialCaptureBonus (observability).
    pub fn oil_derrick_capture_bonus_cash_total(&self) -> u32 {
        self.economy.income.oil_derricks.capture_bonus_cash_total()
    }

    #[cfg(test)]
    /// Total residual SupplyLines boost cash on oil derrick deposits (observability).
    pub fn oil_derrick_supply_lines_boost_cash_total(&self) -> u32 {
        self.economy.income.oil_derricks.supply_lines_boost_cash_total()
    }

    #[cfg(test)]
    /// Residual Hacker deposit count (observability).
    pub fn hacker_deposits(&self) -> u32 {
        self.economy.income.hacker_income.deposits()
    }

    #[cfg(test)]
    /// Total residual cash from Hacker income (observability).
    pub fn hacker_cash_total(&self) -> u32 {
        self.economy.income.hacker_income.cash_total()
    }

    /// Host MoneyCrateCollide registry (observability / tests).
    pub fn host_money_crates(
        &self,
    ) -> &crate::game_logic::host_money_crate::HostMoneyCrateRegistry {
        &self.economy.income.host_money_crates
    }

    #[cfg(test)]
    /// Residual Supply Drop Zone drop count (observability).
    pub fn supply_drop_zone_drops(&self) -> u32 {
        self.economy.income.supply_drop_zones.drops()
    }

    #[cfg(test)]
    /// Residual Supply Drop Zone cargo flights started (observability).
    pub fn supply_drop_zone_flights(&self) -> u32 {
        self.economy.income.supply_drop_zones.flights_started()
    }

    #[cfg(test)]
    /// Total residual cash credited via Supply Drop Zone OCL residual (observability).
    pub fn supply_drop_zone_cash_total(&self) -> u32 {
        self.economy.income.supply_drop_zones.cash_total()
    }

    #[cfg(test)]
    /// Residual SupplyLines boost cash from Supply Drop Zone crates (observability).
    pub fn supply_drop_zone_supply_lines_boost_cash_total(&self) -> u32 {
        self.economy.income.supply_drop_zones.supply_lines_boost_cash_total()
    }

    #[cfg(test)]
    /// Host DeliverPayload registry (observability / tests).
    pub fn host_deliver_payloads(
        &self,
    ) -> &crate::game_logic::host_deliver_payload::HostDeliverPayloadRegistry {
        &self.economy.income.host_deliver_payloads
    }

    #[cfg(test)]
    /// Residual garrison honesty: successful structure enter count.
    pub fn garrison_enters(&self) -> u32 {
        self.observations.support.garrison_enters
    }

    #[cfg(test)]
    /// Residual garrison honesty: successful exit/evacuate count.
    pub fn garrison_exits(&self) -> u32 {
        self.observations.support.garrison_exits
    }

    #[cfg(test)]
    /// Residual garrison honesty: fire-from-garrison shots applied.
    pub fn garrison_fires(&self) -> u32 {
        self.observations.support.garrison_fires
    }

    #[cfg(test)]
    /// Residual transport honesty: successful vehicle load count.
    pub fn transport_loads(&self) -> u32 {
        self.observations.support.transport_loads
    }

    #[cfg(test)]
    /// Residual transport honesty: successful unload/evacuate count.
    pub fn transport_unloads(&self) -> u32 {
        self.observations.support.transport_unloads
    }

    #[cfg(test)]
    /// Residual Overlord BattleBunker honesty: successful infantry enter count.
    pub fn overlord_bunker_enters(&self) -> u32 {
        self.observations.support.overlord_bunker_enters
    }

    #[cfg(test)]
    /// Residual Overlord BattleBunker honesty: successful exit/evacuate count.
    pub fn overlord_bunker_exits(&self) -> u32 {
        self.observations.support.overlord_bunker_exits
    }

    /// Record a residual structure-garrison enter (tests / host path).
    pub fn record_garrison_enter(&mut self) {
        #[cfg(test)] { self.observations.support.garrison_enters = self.observations.support.garrison_enters.saturating_add(1); }
    }

    /// Record a residual garrison exit (tests / host path).
    pub fn record_garrison_exit(&mut self) {
        #[cfg(test)] { self.observations.support.garrison_exits = self.observations.support.garrison_exits.saturating_add(1); }
    }

    /// Record a residual transport load (tests / host path).
    pub fn record_transport_load(&mut self) {
        #[cfg(test)] { self.observations.support.transport_loads = self.observations.support.transport_loads.saturating_add(1); }
    }

    #[cfg(test)]
    /// C++ GarrisonContain::onBodyDamageStateChange → orderAllPassengersToExit.
    pub fn flush_pending_garrison_really_damaged_ejects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.flush_pending_garrison_really_damaged_ejects_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub fn record_transport_unload(&mut self) {
        #[cfg(test)] { self.observations.support.transport_unloads = self.observations.support.transport_unloads.saturating_add(1); }
    }

    #[cfg(test)]
    /// Residual Battle Bus honesty: successful infantry load count.
    pub fn battle_bus_loads(&self) -> u32 {
        self.logistics.transports.battle_bus.loads
    }

    #[cfg(test)]
    /// Residual Battle Bus honesty: successful unload/evacuate count.
    pub fn battle_bus_unloads(&self) -> u32 {
        self.logistics.transports.battle_bus.unloads
    }

    /// Record a residual Battle Bus load (tests / host path).
    pub fn record_battle_bus_load(&mut self) {
        self.logistics.transports.battle_bus.record_load();
    }

    /// Record a residual Battle Bus unload/evacuate (tests / host path).
    pub fn record_battle_bus_unload(&mut self) {
        self.logistics.transports.battle_bus.record_unload();
    }

    #[cfg(test)]
    pub fn set_player_did_preorder(&mut self, team: Team, did: bool) {
        for p in self.roster.players.values_mut() {
            if p.team == team {
                p.did_preorder = did;
            }
        }
    }
}

#[cfg(feature = "game_client")]
impl crate::game_logic::GameLogic {
    #[cfg(test)]
    pub(crate) fn with_native_particle_object_lifecycle<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_client::effects::particle_manager::NativeParticleObjectLifecycle<'_>,
            &mut crate::command_system::ReplayPendingState,
            Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        ) -> R,
    ) -> R {
        self.with_native_display_draw_services(None, |lifecycle, commands, content, _| {
            operation(lifecycle, commands, content)
        })
    }

    pub(crate) fn with_native_display_draw_services<R>(
        &mut self,
        frame: Option<&crate::presentation_frame::PresentationFrame>,
        operation: impl FnOnce(
            &mut game_client::effects::particle_manager::NativeParticleObjectLifecycle<'_>,
            &mut crate::command_system::ReplayPendingState,
            Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
            &mut game_client::core::game_client::NativeDrawPhysics<'_>,
        ) -> R,
    ) -> R {
        let display_alpha = self.logic_interpolation_alpha();
        let player = self.local_player_id();
        let shroud = self.services.world_services.shroud();
        let objects = &self.objects;
        let projectiles = self.weapons.combat_system.get_projectiles();
        let terrain = self.services.world_services.terrain();
        let grid = &self.pathfinding_system.grid;
        let ground = |position: glam::Vec3| {
            let terrain = read_or_recover(terrain);
            Some(grid.particle_surface(&terrain, position))
        };
        let particles = &mut self.weapons.combat_particles;
        let pose = |id| {
            objects
                .get(&ObjectId(id))
                .map(|object| Self::observe_host_fx_object(object, player, shroud))
                .or_else(|| {
                    projectiles.get(&ObjectId(id)).map(|projectile| {
                        Self::observe_host_fx_projectile(projectile, player, shroud)
                    })
                })
        };
        let mut lost =
            |manager: &game_client::effects::particle_manager::ParticleSystemOwner, id, object| {
                particles.admit_client_object_attachment_lost(manager, id, object);
            };
        let mut lifecycle = game_client::effects::particle_manager::NativeParticleObjectLifecycle {
            object_pose: &pose,
            terrain: game_client::effects::particle_manager::ParticleTerrain {
                surface: &ground,
                crossing: &|from, to| {
                    let terrain = read_or_recover(terrain);
                    grid.flight_layers().particle_deck_crossing(terrain.geometry(), from, to)
                },
            },
            attached_object_lost: &mut lost,
        };
        let physics = &mut self.view.draw_effects.host_physics_visuals;
        let client_random = &mut self.view.session_view.client_random;
        let mut advance_physics =
            |binding: game_client::core::PresentationDirectDrawableBindingKey,
             loco: &mut Option<game_client::drawable::LocoInfo>| {
                let frame = frame?;
                let id = ObjectId(binding.object_id);
                let object = objects.lookup(&id)?;
                physics.advance_native_draw(
                    frame, id, object.display.visual_object_generation, loco, client_random,
                    display_alpha,
                )
            };
        operation(
            &mut lifecycle,
            &mut self.timing.replay_pending,
            self.definitions.object_content.receiving_module_content
                .as_mut()
                .map(|content| content.module_factory_mut()),
            &mut advance_physics,
        )
    }
}
