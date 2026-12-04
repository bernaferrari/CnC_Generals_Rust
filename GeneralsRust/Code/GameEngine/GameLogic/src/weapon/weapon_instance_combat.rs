//! Combat/firing/damage leftover impls for Weapon.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::common::LOGICFRAMES_PER_SECOND;
use crate::common::Relationship;
use crate::common::{Coord3D, INVALID_ID};
use crate::common::{KindOf, LocomotorSetType, PathfindLayerEnum};
use crate::common::{Matrix3D, ObjectStatusTypes, TurretType};
use crate::damage::{DamageType, DeathType, HUGE_DAMAGE_AMOUNT};
use crate::effects::{FXList, ObjectCreationList};
use crate::helpers::{
    TheGameLogic, TheTerrainLogic, TheThingFactory, get_game_logic_random_value,
    get_game_logic_random_value_real,
};
use crate::modules::CountermeasuresBehaviorInterface;
use crate::object::Object;
use crate::object::collide::GameObject;
use crate::object::drawable::DrawableArcExt;
use crate::object::update::MissileAIUpdateModuleData;
use crate::system::engine_stores::{WorldServices, try_active_services};
use crate::system::game_logic::TheObjectFactory;
use crate::weapon::projectile_launch_cast::{
    ProjectileLaunchKindMut, module_projectile_launch_kind,
};
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;
use game_engine::common::system::Snapshotable;

use super::helpers::{
    INVALID_OBJECT_ID, ObjectId, ammo_count_for_clip_size, dual_world_registry_unavailable,
    map_weapon_slot_to_common,
};
use super::masks_enums::*;
use super::store::with_weapon_store_mut;
use super::weapon_instance::Weapon;

/// Source values read once at the firing boundary, before draw callbacks.
/// The drawable is a temporary presentation handle; no live Object is retained.
pub(crate) struct SourceFireFx {
    pub veterancy: crate::common::VeterancyLevel,
    pub stealth_suppressed: bool,
    pub drawable: Option<Arc<RwLock<crate::object::drawable::Drawable>>>,
    pub pose: Option<crate::object::draw::draw_module::WeaponFireFxSource>,
}

pub(crate) struct RadiusDamageTarget {
    pub(crate) id: ObjectId,
    pub(crate) distance_squared: f32,
    /// The firing Object is already borrowed by Object::fireCurrentWeapon.
    registered: Option<Arc<RwLock<Object>>>,
}

impl RadiusDamageTarget {
    pub(super) fn live_registered(&self, world: &WorldServices) -> Option<&Arc<RwLock<Object>>> {
        let observed = self.registered.as_ref()?;
        world
            .object_registry()
            .get_object(self.id)
            .is_some_and(|current| Arc::ptr_eq(&current, observed))
            .then_some(observed)
    }
}

impl Weapon {
    pub fn handle_projectileless_flight_damage(
        &mut self,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        target_obj_id: Option<ObjectId>,
        target_position: &Coord3D,
        speed: f32,
        bonus: &WeaponBonus,
        inflict_damage: bool,
    ) -> Result<(), WeaponError> {
        self.handle_projectileless_flight_damage_with_source(
            source_obj_id,
            source_pos,
            target_obj_id,
            target_position,
            speed,
            bonus,
            inflict_damage,
            None,
            None,
        )
    }

    pub(crate) fn handle_projectileless_flight_damage_with_source(
        &mut self,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        target_obj_id: Option<ObjectId>,
        target_position: &Coord3D,
        speed: f32,
        bonus: &WeaponBonus,
        inflict_damage: bool,
        borrowed_source: Option<&mut crate::object::Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<(), WeaponError> {
        self.handle_projectileless_flight_damage_with_queue(
            source_obj_id, source_pos, target_obj_id, target_position, speed, bonus,
            inflict_damage, borrowed_source, base_targeter,
            |template, position, delay, source, victim, bonus| {
                let when = TheGameLogic::get_frame().wrapping_add(delay);
                let result = with_weapon_store_mut(|store| {
                    store.set_delayed_damage(template, position, when, source, victim, bonus);
                });
                if let Err(error) = result {
                    // Weapon.cpp:1057: an absent store skips the delayed hit.
                    log::warn!(
                        "Failed to queue delayed damage for '{}' (source {}, delay {}): {:?}; not applying early",
                        template.name, source, delay, error
                    );
                }
            },
        )
    }

    /// Compatibility entry for direct projectileless callers. It supplies the
    /// same facts to the sim delivery decision as the production fire path,
    /// then executes only the admitted effect.
    pub(super) fn handle_projectileless_flight_damage_with_queue(
        &mut self,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        target_obj_id: Option<ObjectId>,
        target_position: &Coord3D,
        speed: f32,
        bonus: &WeaponBonus,
        inflict_damage: bool,
        borrowed_source: Option<&mut crate::object::Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
        queue: impl FnOnce(&Arc<super::WeaponTemplate>, &Coord3D, u32, ObjectId, ObjectId, &WeaponBonus),
    ) -> Result<(), WeaponError> {
        let decision = generals_sim::weapon::evaluate_weapon_delivery(
            generals_sim::weapon::WeaponDeliveryFacts {
                has_projectile_template: false,
                is_projectile_detonation: false,
                is_laser: false,
                scatter_radius: 0.0,
                primary_damage_radius: self.template.get_primary_damage_radius(bonus),
                secondary_damage_radius: self.template.get_secondary_damage_radius(bonus),
                damage_dealt_at_self_position: self.template.damage_dealt_at_self_position,
                source_victim_distance: source_pos.distance(*target_position),
                weapon_speed: speed,
                victim_exists: target_obj_id.is_some(),
                inflict_damage,
                current_frame: TheGameLogic::get_frame(),
            },
        );
        self.execute_projectileless_delivery_with_queue(
            decision,
            source_obj_id,
            source_pos,
            target_obj_id,
            target_position,
            bonus,
            inflict_damage,
            borrowed_source,
            base_targeter,
            queue,
        )
    }

    /// Execute a sim-admitted projectileless immediate/delayed damage effect.
    /// The queue is a host effect and is invoked only for delayed delivery.
    pub(super) fn execute_projectileless_delivery_with_queue(
        &mut self,
        decision: generals_sim::weapon::WeaponDeliveryDecision,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        target_obj_id: Option<ObjectId>,
        target_position: &Coord3D,
        bonus: &WeaponBonus,
        inflict_damage: bool,
        borrowed_source: Option<&mut crate::object::Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
        queue: impl FnOnce(&Arc<super::WeaponTemplate>, &Coord3D, u32, ObjectId, ObjectId, &WeaponBonus),
    ) -> Result<(), WeaponError> {
        use generals_sim::weapon::WeaponDeliveryDecision;

        if !inflict_damage {
            return Ok(());
        }

        let (damage_at_source, damage_id_is_victim, delay_whole_frames) = match decision {
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source,
                damage_id_is_victim,
            } => (damage_at_source, damage_id_is_victim, None),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames,
                damage_at_source,
                damage_id_is_victim,
                ..
            } => (damage_at_source, damage_id_is_victim, Some(whole_frames)),
            _ => {
                return Err(WeaponError::SystemError(
                    "non-projectileless delivery reached damage executor".into(),
                ));
            }
        };
        let damage_id = if damage_at_source || !damage_id_is_victim {
            INVALID_OBJECT_ID
        } else {
            target_obj_id.unwrap_or(INVALID_OBJECT_ID)
        };
        let damage_position = if damage_at_source {
            *source_pos
        } else {
            *target_position
        };

        if let Some(delay_whole_frames) = delay_whole_frames {
            queue(
                &self.template,
                &damage_position,
                delay_whole_frames,
                source_obj_id,
                damage_id,
                bonus,
            );
            return Ok(());
        }

        let victim = (damage_id != INVALID_OBJECT_ID).then_some(damage_id);
        self.deal_damage_internal_with_source(
            source_obj_id,
            victim,
            &damage_position,
            bonus,
            false,
            borrowed_source,
            base_targeter,
        )?;
        Ok(())
    }

    /// Calculate scatter for target position.
    ///
    /// C++ Weapon.cpp:953-995 — `scatterRadius = m_scatterRadius`; infantry
    /// adds `m_infantryInaccuracyDist`. No type multipliers. Structures are
    /// re-centered by the caller before this runs.
    pub fn calculate_scatter(
        &self,
        target: Coord3D,
        _distance_to_target: f32,
        target_object_type: ObjectType,
    ) -> Coord3D {
        self.scatter_aim_point(target, target_object_type, PathfindLayerEnum::Ground)
            .0
    }

    /// Returns `(aim_point, rolled_scatter_radius)` after C++ randomization.
    pub(crate) fn scatter_aim_point(
        &self,
        target: Coord3D,
        target_object_type: ObjectType,
        layer: PathfindLayerEnum,
    ) -> (Coord3D, f32) {
        self.scatter_aim_point_with_observations(
            target,
            target_object_type,
            &mut |lo, hi| self.random_float(lo, hi),
            &mut |x, y| TheTerrainLogic::get().map(|terrain| terrain.get_layer_height(x, y, layer)),
        )
    }

    /// The same scatter geometry with an explicitly supplied simulation stream
    /// and map. No active-world selection occurs on this route.
    pub fn calculate_scatter_with_services(
        &self,
        target: Coord3D,
        target_object_type: ObjectType,
        random: &mut dyn game_engine::common::common_services::LogicRandom,
        terrain: &crate::terrain::TerrainLogic,
    ) -> Coord3D {
        self.scatter_aim_point_with_observations(
            target,
            target_object_type,
            &mut |lo, hi| random.next_real(lo, hi),
            &mut |x, y| {
                Some(terrain.get_layer_height(
                    x,
                    y,
                    crate::path::PathfindLayerEnum::Ground,
                    None,
                    false,
                ))
            },
        )
        .0
    }

    pub(super) fn authored_scatter_radius(&self, target_object_type: ObjectType) -> f32 {
        let mut scatter_radius = self.template.scatter_radius;
        if target_object_type == ObjectType::Infantry
            && self.template.infantry_inaccuracy_dist > 0.0
        {
            scatter_radius += self.template.infantry_inaccuracy_dist;
        }
        scatter_radius
    }

    fn scatter_aim_point_with_observations(
        &self,
        mut target: Coord3D,
        target_object_type: ObjectType,
        random: &mut dyn FnMut(f32, f32) -> f32,
        height: &mut dyn FnMut(f32, f32) -> Option<f32>,
    ) -> (Coord3D, f32) {
        let scatter_radius = self.authored_scatter_radius(target_object_type);
        if scatter_radius <= 0.0 {
            return (target, 0.0);
        }

        let rolled = random(0.0, scatter_radius);
        let angle = random(0.0, std::f32::consts::PI * 2.0);
        target.x += rolled * angle.cos();
        target.y += rolled * angle.sin();
        if let Some(height) = height(target.x, target.y) {
            target.z = height;
        }
        (target, rolled)
    }

    /// C++ Weapon.cpp:2584-2609 — one unused scatter index per shot.
    pub(crate) fn take_scatter_target_pos(
        &mut self,
        primary_target_pos: &Coord3D,
        layer: PathfindLayerEnum,
    ) -> Option<Coord3D> {
        self.take_scatter_target_pos_with_services(
            primary_target_pos,
            |last| get_game_logic_random_value(0, last) as usize,
            |x, y| TheTerrainLogic::get().map(|terrain| terrain.get_ground_height(x, y, None)),
        )
    }

    /// The original scatter-table consumption with the driving match's choice
    /// and ground-height services. Victim layer does not select terrain here.
    pub(crate) fn take_scatter_target_pos_with_services(
        &mut self,
        primary_target_pos: &Coord3D,
        pick: impl FnOnce(i32) -> usize,
        ground_height: impl FnOnce(f32, f32) -> Option<f32>,
    ) -> Option<Coord3D> {
        if self.scatter_targets_unused.is_empty() {
            return None;
        }
        let last = self.scatter_targets_unused.len() as i32 - 1;
        let random_pick = pick(last);
        let target_index = self.scatter_targets_unused.swap_remove(random_pick) as usize;
        let Some(scatter_target) = self.template.scatter_targets.get(target_index).copied() else {
            return None;
        };
        let scalar = self.template.get_scatter_target_scalar();
        let mut pos = *primary_target_pos;
        pos.x += scatter_target.x * scalar;
        pos.y += scatter_target.y * scalar;
        if let Some(height) = ground_height(pos.x, pos.y) {
            // C++ Weapon.cpp:2605 uses getGroundHeight, not the victim layer.
            pos.z = height;
        }
        Some(pos)
    }

    /// C++ Weapon.cpp:2896-2910 processRequestAssistance.
    pub(crate) fn process_request_assistance(
        &self,
        source_obj_id: ObjectId,
        victim_obj_id: ObjectId,
    ) {
        if dual_world_registry_unavailable() {
            return;
        }
        let Some(requesting_arc) = TheGameLogic::find_object_by_id(source_obj_id) else {
            return;
        };
        let Ok(requesting_guard) = requesting_arc.read() else {
            return;
        };
        let Some(player_arc) = requesting_guard.get_controlling_player() else {
            return;
        };
        let requesting_template = requesting_guard.get_template().clone();
        let range = self.template.get_request_assist_range();
        // C++ processRequestAssistance does not re-test sign here: it only
        // reaches this scan from a floating-point nonzero gate and then
        // squares the signed value (Weapon.cpp:2906-2909).
        if range == 0.0 {
            return;
        }
        let request_dist_sqr = range * range;
        let requesting_pos = *requesting_guard.get_position();
        drop(requesting_guard);

        let Ok(player_guard) = player_arc.read() else {
            return;
        };
        let object_ids = player_guard.get_all_objects();
        drop(player_guard);
        for object_id in object_ids {
            if object_id == source_obj_id {
                continue;
            }
            let Some(behaviors) = crate::object::registry::OBJECT_REGISTRY
                .with_object(object_id, |object_guard| {
                    if !requesting_template.is_equivalent_to(object_guard.get_template().as_ref()) {
                        return None;
                    }
                    let dx = object_guard.get_position().x - requesting_pos.x;
                    let dy = object_guard.get_position().y - requesting_pos.y;
                    if dx * dx + dy * dy > request_dist_sqr {
                        return None;
                    }
                    Some(object_guard.get_behavior_modules())
                })
                .flatten()
            else {
                continue;
            };
            for mut behavior in behaviors {
                if let Ok(mut behavior_guard) = behavior.access() {
                    let Some(assist) = behavior_guard.get_assisted_targeting_update_interface()
                    else {
                        continue;
                    };
                    if assist.is_free_to_assist() {
                        assist.assist_attack(source_obj_id, victim_obj_id);
                    }
                    break;
                }
            }
        }
    }

    pub(crate) fn build_engine_damage_info(
        &self,
        damage_info: &crate::damage::DamageInfo,
    ) -> crate::damage::DamageInfo {
        damage_info.clone()
    }

    fn projectile_name_launches_object(name: &str) -> bool {
        let name = name.trim();
        !name.is_empty() && !name.eq_ignore_ascii_case("NONE")
    }

    /// Deal damage internally (THE CRITICAL BRIDGE TO OBJECT DAMAGE)
    /// C++ Reference: Weapon.cpp lines 1221-1500 (dealDamageInternal)
    ///
    /// # Behavior
    /// - Creates DamageInfo from weapon template
    /// - Handles radius/splash damage
    /// - Handles single-target damage
    /// - Calls object.attempt_damage() for each target
    /// - Returns total damage applied

    pub(crate) fn deal_damage_internal(
        &mut self,
        source_obj_id: ObjectId,
        target_obj_id: Option<ObjectId>,
        impact_pos: &Coord3D,
        bonus: &WeaponBonus,
        is_projectile_detonation: bool,
    ) -> Result<u32, WeaponError> {
        self.deal_damage_internal_with_source(
            source_obj_id,
            target_obj_id,
            impact_pos,
            bonus,
            is_projectile_detonation,
            None,
            None,
        )
    }

    pub(crate) fn deal_damage_internal_with_source(
        &mut self,
        source_obj_id: ObjectId,
        target_obj_id: Option<ObjectId>,
        impact_pos: &Coord3D,
        bonus: &WeaponBonus,
        is_projectile_detonation: bool,
        borrowed_source: Option<&mut crate::object::Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<u32, WeaponError> {
        // Weapon.cpp:1199-1203 and :1265/:1476-1479 entry admission is
        // sim-owned. The Rust API always carries a position reference, so the
        // C++ null-position rejection cannot occur inside this compatibility
        // entry point.
        match generals_sim::combat::damage_admission::admit_deal_damage_internal(
            source_obj_id == INVALID_OBJECT_ID,
            target_obj_id.map_or(true, |id| id == INVALID_OBJECT_ID),
            true,
            Self::projectile_name_launches_object(&self.template.projectile_name),
            is_projectile_detonation,
        ) {
            generals_sim::combat::damage_admission::DealDamageInternalAdmission::MissingSource
            | generals_sim::combat::damage_admission::DealDamageInternalAdmission::MissingDestination => {
                return Ok(0);
            }
            generals_sim::combat::damage_admission::DealDamageInternalAdmission::ProjectileWeaponNotDetonation => {
                return Err(WeaponError::SystemError(
                    "Projectile weapons should not call deal_damage_internal directly".to_string(),
                ));
            }
            generals_sim::combat::damage_admission::DealDamageInternalAdmission::Execute => {}
        }

        let mut borrowed_source = borrowed_source.filter(|source| source.get_id() == source_obj_id);
        let damage_source_id =
            self.projectile_damage_source_id(source_obj_id, borrowed_source.as_deref());
        let source_arc = if borrowed_source.is_none() {
            TheGameLogic::find_object_by_id(source_obj_id)
        } else {
            None
        };
        let damage_source_arc = if damage_source_id == source_obj_id {
            None
        } else {
            TheGameLogic::find_object_by_id(damage_source_id)
        };
        let mut impact_pos = *impact_pos;
        self.template
            .apply_historic_bonus(source_obj_id, &impact_pos);
        // Weapon.cpp:1169–1251 delivers historical fire before ordinary damage
        // observations. A nested bonus can damage the firer or its producer:
        // retain their identities here, never their read loans across delivery.
        let source_guard = source_arc.as_ref().and_then(|arc| arc.try_read().ok());
        let damage_source_guard = damage_source_arc.as_ref().and_then(|arc| arc.read().ok());
        let mut primary_victim_id = None;
        if let Some(target_id) = target_obj_id {
            if let Some(target) = borrowed_source
                .as_deref()
                .filter(|source| source.get_id() == target_id)
            {
                impact_pos = *target.get_position();
                primary_victim_id = Some(target_id);
            } else if let Some(target_arc) = TheGameLogic::find_object_by_id(target_id) {
                if let Ok(target_guard) = target_arc.try_read() {
                    impact_pos = *target_guard.get_position();
                    primary_victim_id = Some(target_id);
                }
            }
        }

        // Create base damage info
        let mut damage_info = crate::damage::DamageInfo::new();
        damage_info.input.source_id = damage_source_id;
        damage_info.input.damage_type = self.template.damage_type.into();
        damage_info.input.damage_status_type = self.template.damage_status_type.into();
        damage_info.input.death_type = self.template.death_type.into();
        damage_info.input.amount = self.template.get_primary_damage(bonus);
        damage_info.input.shock_wave_amount = self.template.shock_wave_amount;
        damage_info.input.shock_wave_radius = self.template.shock_wave_radius;
        damage_info.input.shock_wave_taper_off = self.template.shock_wave_taper_off;
        if let Some(source) = damage_source_guard
            .as_deref()
            .or(borrowed_source.as_deref())
            .or(source_guard.as_deref())
        {
            if let Some(player) = source.get_controlling_player() {
                if let Ok(player_guard) = player.read() {
                    damage_info.input.source_player_mask = player_guard.get_player_mask();
                }
            }
        }
        if damage_info.input.source_player_mask.is_empty() {
            if let Some(mask) = self.caller_player_mask() {
                damage_info.input.source_player_mask = mask;
            }
        }
        damage_info.sync_from_input();

        let primary_radius = self.template.get_primary_damage_radius(bonus);
        let secondary_radius = self.template.get_secondary_damage_radius(bonus);

        let mut total_damage = 0u32;

        // Determine if this is radius damage
        let max_radius = primary_radius.max(secondary_radius);
        if max_radius > 0.0 {
            // Drop the firer read before the gather and the victim loop.
            // A second read of the same RwLock hangs when the blast includes it.
            drop(source_guard);
            drop(damage_source_guard);
            let Some(world) = try_active_services() else {
                return Ok(0);
            };
            let targets = self.snapshot_radius_targets(
                &world,
                source_obj_id,
                &impact_pos,
                max_radius,
                borrowed_source.as_deref(),
            )?;

            for target in targets {
                let obj_id = target.id;
                let borrowed_victim = borrowed_source
                    .as_deref()
                    .filter(|source| source.get_id() == obj_id);
                let victim_arc = target.live_registered(&world);
                let victim_lease = victim_arc.and_then(|actor| actor.try_read().ok());
                let Some(victim_guard) = borrowed_victim.or(victim_lease.as_deref()) else {
                    continue;
                };
                if victim_guard.get_id() != obj_id {
                    continue;
                }
                let obj_pos = *victim_guard.get_position();
                let source_now = if borrowed_source.is_some() || obj_id == source_obj_id {
                    None
                } else {
                    source_arc.as_ref().and_then(|arc| arc.try_read().ok())
                };
                let source_ref = if obj_id == source_obj_id {
                    Some(&*victim_guard)
                } else {
                    borrowed_source.as_deref().or(source_now.as_deref())
                };
                let is_primary_victim = primary_victim_id == Some(obj_id);
                let source_producer_id = source_ref.and_then(|source| {
                    let producer = source.get_producer_id();
                    (producer != INVALID_OBJECT_ID).then_some(producer)
                });
                // Weapon.cpp:1313-1376. Sim owns the exact short-circuit order:
                // primary-victim exemption, KILLS_SELF, self/producer,
                // similar-template+ally, airborne, then victim-to-source
                // relationship. These closures preserve the same laziness.
                let admission =
                    generals_sim::combat::damage_admission::evaluate_radius_victim_admission(
                        self.template.affects_mask.bits(),
                        source_ref.is_some(),
                        source_obj_id,
                        obj_id,
                        is_primary_victim,
                        source_producer_id,
                        || {
                            source_ref.is_some_and(|source| {
                                source
                                    .get_template()
                                    .is_equivalent_to(victim_guard.get_template().as_ref())
                            })
                        },
                        || {
                            source_ref.map_or(Relationship::Neutral, |source| {
                                source.relationship_to(victim_guard)
                            })
                        },
                        || victim_guard.is_significantly_above_terrain(),
                        || {
                            source_ref.map_or(Relationship::Neutral, |source| {
                                victim_guard.relationship_to(source)
                            })
                        },
                    );
                let kill_self = match admission {
                    generals_sim::combat::damage_admission::RadiusVictimAdmission::Admit => false,
                    generals_sim::combat::damage_admission::RadiusVictimAdmission::KillSelf => true,
                    generals_sim::combat::damage_admission::RadiusVictimAdmission::Skip => {
                        drop(source_now);
                        continue;
                    }
                };

                let coord_to_sim = |pos: Coord3D| glam::Vec3::new(pos.x, pos.y, pos.z);
                let sim_to_coord = |pos: glam::Vec3| Coord3D::new(pos.x, pos.y, pos.z);
                let source_position = source_ref.map(|source| coord_to_sim(*source.get_position()));
                let source_x_axis = source_ref.map(|source| {
                    let axis = source.get_transform_matrix().x_axis;
                    glam::Vec3::new(axis.x, axis.y, axis.z)
                });
                // Weapon.cpp:1393-1408. A directional weapon with no live
                // source rejects even zero-length/zero-vector candidates in sim.
                if !generals_sim::combat::damage_admission::radius_damage_cone_allows(
                    self.template.radius_damage_angle,
                    source_position,
                    source_x_axis,
                    coord_to_sim(obj_pos),
                ) {
                    drop(source_now);
                    continue;
                }

                let source_player_mask = source_ref
                    .and_then(|source| source.get_controlling_player())
                    .and_then(|player| {
                        player
                            .read()
                            .ok()
                            .map(|player| player.get_player_mask().bits())
                    })
                    .unwrap_or(0);
                let source_facts = source_ref.map(|source| {
                    let axis = source.get_transform_matrix().x_axis;
                    generals_sim::combat::damage_admission::DamageSourceFacts {
                        position: coord_to_sim(*source.get_position()),
                        x_axis: glam::Vec3::new(axis.x, axis.y, axis.z),
                        producer_id: source_producer_id,
                        controlling_player_mask: source_player_mask,
                        projectile_launcher_id: (damage_source_id != source_obj_id)
                            .then_some(damage_source_id),
                    }
                });
                drop(source_now);
                // Weapon.cpp:1378-1468. Amount-band selection, KILLS_SELF
                // escalation, shock-input construction, projectile-launcher
                // attribution, and source-player-mask population are sim-owned.
                // C++ attempts even a zero-damage victim hit; Body decides
                // whether it has an effect.
                let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
                    obj_id,
                    coord_to_sim(obj_pos),
                    target.distance_squared,
                    kill_self,
                    source_facts,
                    generals_sim::combat::damage_admission::DamageHitWeaponFacts {
                        source_id: source_obj_id,
                        primary_damage: self.template.get_primary_damage(bonus),
                        secondary_damage: self.template.get_secondary_damage(bonus),
                        primary_radius,
                        shock_wave_amount: self.template.shock_wave_amount,
                        shock_wave_radius: self.template.shock_wave_radius,
                        shock_wave_taper_off: self.template.shock_wave_taper_off,
                    },
                );
                let mut target_damage_info = damage_info.clone();
                target_damage_info.input.amount = hit.amount;
                target_damage_info.input.source_id = hit.attributed_source_id;
                target_damage_info.input.source_player_mask =
                    crate::damage::PlayerMaskType::from_bits_truncate(hit.source_player_mask);
                target_damage_info.input.shock_wave_vector = sim_to_coord(hit.shock_wave_vector);
                target_damage_info.input.shock_wave_radius = hit.shock_wave_radius;
                target_damage_info.input.shock_wave_taper_off = hit.shock_wave_taper_off;
                target_damage_info.sync_from_input();

                drop(victim_lease);
                let actual_damage = if let Some(victim) = victim_arc
                    && self.caller_source(obj_id).is_none()
                {
                    victim.write().ok().and_then(|mut victim| {
                        victim
                            .attempt_damage_with_attacker_targeter(
                                &mut target_damage_info,
                                borrowed_source.as_deref_mut(),
                                base_targeter,
                            )
                            .ok()?;
                        Some(target_damage_info.output.actual_damage_dealt)
                    })
                } else {
                    self.apply_damage_to_object_with_source(
                        obj_id,
                        &mut target_damage_info,
                        borrowed_source.as_deref_mut(),
                        base_targeter,
                    )
                    .ok()
                };
                if let Some(actual_damage) = actual_damage {
                    total_damage += actual_damage as u32;
                }
            }
        } else {
            // Weapon.cpp:1291-1307: a radius-zero KILLS_SELF weapon damages
            // the source immediately and returns. This early DamageInfo does
            // not carry shock input, projectile-launcher substitution, or a
            // source-player mask; those are populated only in the victim loop.
            let source_available = borrowed_source.is_some() || source_guard.is_some();
            if source_available
                && self
                    .template
                    .affects_mask
                    .contains(WeaponAffectsMask::KILLS_SELF)
            {
                drop(source_guard);
                drop(damage_source_guard);
                let mut self_damage = damage_info.clone();
                self_damage.input.source_id = source_obj_id;
                self_damage.input.source_player_mask = crate::damage::PlayerMaskType::none();
                self_damage.input.amount = HUGE_DAMAGE_AMOUNT;
                self_damage.input.shock_wave_vector = Coord3D::new(0.0, 0.0, 0.0);
                self_damage.input.shock_wave_amount = 0.0;
                self_damage.input.shock_wave_radius = 0.0;
                self_damage.input.shock_wave_taper_off = 0.0;
                self_damage.sync_from_input();
                return self
                    .apply_damage_to_object_with_source(
                        source_obj_id,
                        &mut self_damage,
                        borrowed_source.as_deref_mut(),
                        base_targeter,
                    )
                    .map(|actual| actual as u32);
            }

            // Weapon.cpp:1286-1303 leaves the radius-zero primary victim in
            // the same victim loop as splash candidates. Recreate that single
            // iteration here: primary victims bypass affects, but the cone,
            // amount selection, shock input, source mask, and projectile
            // attribution still use the sim-owned hit plan.
            if let Some(target_id) = target_obj_id {
                let coord_to_sim = |pos: Coord3D| glam::Vec3::new(pos.x, pos.y, pos.z);
                let sim_to_coord = |pos: glam::Vec3| Coord3D::new(pos.x, pos.y, pos.z);
                let source_ref = borrowed_source.as_deref().or(source_guard.as_deref());
                let source_position = source_ref.map(|source| coord_to_sim(*source.get_position()));
                let source_x_axis = source_ref.map(|source| {
                    let axis = source.get_transform_matrix().x_axis;
                    glam::Vec3::new(axis.x, axis.y, axis.z)
                });
                if generals_sim::combat::damage_admission::radius_damage_cone_allows(
                    self.template.radius_damage_angle,
                    source_position,
                    source_x_axis,
                    coord_to_sim(impact_pos),
                ) {
                    let source_player_mask = source_ref
                        .and_then(|source| source.get_controlling_player())
                        .and_then(|player| {
                            player
                                .read()
                                .ok()
                                .map(|player| player.get_player_mask().bits())
                        })
                        .unwrap_or(0);
                    let source_facts = source_ref.map(|source| {
                        let axis = source.get_transform_matrix().x_axis;
                        let producer = source.get_producer_id();
                        generals_sim::combat::damage_admission::DamageSourceFacts {
                            position: coord_to_sim(*source.get_position()),
                            x_axis: glam::Vec3::new(axis.x, axis.y, axis.z),
                            producer_id: (producer != INVALID_OBJECT_ID).then_some(producer),
                            controlling_player_mask: source_player_mask,
                            projectile_launcher_id: (damage_source_id != source_obj_id)
                                .then_some(damage_source_id),
                        }
                    });
                    let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
                        target_id,
                        coord_to_sim(impact_pos),
                        0.0,
                        false,
                        source_facts,
                        generals_sim::combat::damage_admission::DamageHitWeaponFacts {
                            source_id: source_obj_id,
                            primary_damage: self.template.get_primary_damage(bonus),
                            secondary_damage: self.template.get_secondary_damage(bonus),
                            primary_radius,
                            shock_wave_amount: self.template.shock_wave_amount,
                            shock_wave_radius: self.template.shock_wave_radius,
                            shock_wave_taper_off: self.template.shock_wave_taper_off,
                        },
                    );
                    damage_info.input.amount = hit.amount;
                    damage_info.input.source_id = hit.attributed_source_id;
                    damage_info.input.source_player_mask =
                        crate::damage::PlayerMaskType::from_bits_truncate(hit.source_player_mask);
                    damage_info.input.shock_wave_vector = sim_to_coord(hit.shock_wave_vector);
                    damage_info.input.shock_wave_radius = hit.shock_wave_radius;
                    damage_info.input.shock_wave_taper_off = hit.shock_wave_taper_off;
                    damage_info.sync_from_input();

                    // Drop the firer read before attempt_damage write-locks
                    // that object.
                    drop(source_guard);
                    drop(damage_source_guard);
                    if let Ok(actual_damage) = self.apply_damage_to_object_with_source(
                        target_id,
                        &mut damage_info,
                        borrowed_source.as_deref_mut(),
                        base_targeter,
                    ) {
                        total_damage = actual_damage as u32;
                    }
                } else {
                    drop(source_guard);
                    drop(damage_source_guard);
                }
            } else {
                drop(source_guard);
                drop(damage_source_guard);
            }
        }

        Ok(total_damage)
    }

    /// Calculate radius damage falloff
    /// C++ Reference: Weapon.cpp (damage calculation logic)
    pub(crate) fn calculate_radius_damage_falloff(
        &self,
        distance_squared: f32,
        primary_radius: f32,
        secondary_radius: f32,
        primary_damage: f32,
        secondary_damage: f32,
    ) -> f32 {
        if distance_squared <= primary_radius * primary_radius
            || distance_squared <= secondary_radius * secondary_radius
        {
            generals_sim::combat::projectile_impact::damage_in_radius(
                distance_squared,
                primary_radius,
                primary_damage,
                secondary_damage,
            )
        } else {
            0.0
        }
    }

    /// Compute whether the weapon is aimed at the target position.
    /// Matches C++ turret-aiming logic — checks if facing direction is within `aimDelta` of target.
    /// Contact weapons always return `true`.
    pub fn compute_aim(&self, source_id: ObjectId, target_pos: &Coord3D) -> bool {
        // Wave 265: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.is_contact_weapon() {
            return true;
        }

        let aim_delta = self.template.aim_delta;
        if aim_delta <= 0.0 {
            return true;
        }

        let Some(ok) =
            crate::object::registry::OBJECT_REGISTRY.with_object(source_id, |source_guard| {
                let source_pos = source_guard.get_position();
                let dx = target_pos.x - source_pos.x;
                let dy = target_pos.y - source_pos.y;
                if dx.abs() < f32::EPSILON && dy.abs() < f32::EPSILON {
                    return true;
                }
                let angle_to_target = dy.atan2(dx);
                let current_angle = source_guard.get_orientation();

                let mut angle_diff = angle_to_target - current_angle;
                if angle_diff > std::f32::consts::PI {
                    angle_diff -= 2.0 * std::f32::consts::PI;
                } else if angle_diff < -std::f32::consts::PI {
                    angle_diff += 2.0 * std::f32::consts::PI;
                }

                angle_diff.abs() <= aim_delta
            })
        else {
            return false;
        };
        ok
    }

    /// Apply damage to a target object.
    /// Matches C++ `Object::attemptDamage(&DamageInfo)`. Armor/FX/death handled by body module.
    /// Returns actual damage dealt after armor, or 0.0 on failure.
    pub fn deal_damage(
        &self,
        target_id: ObjectId,
        amount: f32,
        damage_type: crate::damage::DamageType,
        source_id: Option<ObjectId>,
    ) -> f32 {
        // Wave 265: empty dual-world → zero.
        if dual_world_registry_unavailable() {
            return 0.0;
        }

        let mut damage_info = crate::damage::DamageInfo::with_simple(
            amount,
            source_id.unwrap_or(INVALID_OBJECT_ID),
            damage_type,
            crate::damage::DeathType::Normal,
        );

        if let Some(src_id) = source_id {
            if let Some(mask) =
                crate::object::registry::OBJECT_REGISTRY.with_object(src_id, |src_guard| {
                    src_guard
                        .get_controlling_player()
                        .and_then(|player| player.read().ok().map(|p| p.get_player_mask()))
                })
            {
                if let Some(mask) = mask {
                    damage_info.input.source_player_mask = mask;
                }
            }
        }
        damage_info.sync_from_input();

        crate::object::registry::OBJECT_REGISTRY
            .with_object_mut(target_id, |target_guard| {
                if target_guard.is_destroyed() {
                    return 0.0;
                }
                match target_guard.attempt_damage_with_return(&mut damage_info) {
                    Ok(actual) => actual,
                    Err(_) => 0.0,
                }
            })
            .unwrap_or(0.0)
    }

    /// Enable or disable a weapon bonus condition on the owning object.
    /// Matches C++ `Object::setWeaponBonusCondition(WeaponBonusConditionType, Bool)`.
    pub fn set_weapon_bonus_condition(
        &self,
        source_id: ObjectId,
        condition: crate::common::types::WeaponBonusConditionType,
        enabled: bool,
    ) {
        // Wave 265: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let _ =
            crate::object::registry::OBJECT_REGISTRY.with_object_mut(source_id, |source_guard| {
                if enabled {
                    source_guard.set_weapon_bonus_condition(condition);
                } else {
                    source_guard.clear_weapon_bonus_condition(condition);
                }

                let flags = source_guard.get_weapon_bonus_condition()
                    | super::weapon_bonus::container_passenger_bonus_flags(
                        source_guard.get_contained_by(),
                    );
                let _ = source_guard
                    .weapon_set
                    .weapon_set_on_weapon_bonus_change(flags);
            });
    }

    /// Update weapon state per frame
    /// C++ Reference: Weapon.cpp update logic
    ///
    /// # Behavior
    /// - Decrements cooldown timers
    /// - Transitions weapon status when ready
    /// - Handles continuous firing state
    pub fn update(&mut self, _delta_time: f32, current_frame: u32) -> Result<(), WeaponError> {
        // Check if cooldown has expired
        if current_frame >= self.when_we_can_fire_again {
            match self.load_status() {
                WeaponStatus::BetweenFiringShots => {
                    self.store_status(WeaponStatus::ReadyToFire);
                }
                WeaponStatus::ReloadingClip => {
                    // C++ refills in reloadWithBonus (Weapon.cpp:1884-1886).
                    // Keep a late refill only when ammo is still empty so
                    // start-of-reload unlimited clips (0x7fffffff) are not
                    // overwritten with clip_size as u32 (0).
                    if self.ammo_in_clip == 0 {
                        self.ammo_in_clip = ammo_count_for_clip_size(self.template.clip_size);
                    }
                    self.store_status(WeaponStatus::ReadyToFire);
                }
                _ => {}
            }
        }

        if self.load_status() == WeaponStatus::PreAttack
            && current_frame >= self.when_pre_attack_finished
        {
            if self.ammo_in_clip > 0 {
                self.store_status(WeaponStatus::ReadyToFire);
            } else {
                self.store_status(WeaponStatus::OutOfAmmo);
            }
        }

        Ok(())
    }

    /// Get object position (interfaces with object manager)
    ///
    /// Matches C++ Object->getPosition() calls throughout Weapon.cpp
    pub(crate) fn get_object_position(&self, _obj_id: ObjectId) -> Result<Coord3D, WeaponError> {
        if let Some(source) = self.caller_source(_obj_id) {
            return Ok(source.position);
        }
        let Some(obj_arc) = TheGameLogic::find_object_by_id(_obj_id) else {
            return Err(WeaponError::InvalidTarget);
        };
        let obj_guard = obj_arc
            .try_read()
            .map_err(|_| WeaponError::SystemError("Failed to lock object position".to_string()))?;
        Ok(*obj_guard.get_position())
    }

    /// Get object type (interfaces with object manager)
    ///
    /// Used for scatter calculation - infantry get more inaccuracy
    pub(crate) fn get_object_type(&self, _obj_id: ObjectId) -> ObjectType {
        let Some(obj_arc) = TheGameLogic::find_object_by_id(_obj_id) else {
            return ObjectType::Unknown;
        };
        let Ok(obj_guard) = obj_arc.try_read() else {
            return ObjectType::Unknown;
        };

        if obj_guard.is_kind_of(KindOf::Projectile) {
            return ObjectType::Projectile;
        }
        if obj_guard.is_kind_of(KindOf::Structure) || obj_guard.is_kind_of(KindOf::Building) {
            return ObjectType::Structure;
        }
        if obj_guard.is_kind_of(KindOf::Infantry) {
            return ObjectType::Infantry;
        }
        if obj_guard.is_kind_of(KindOf::Vehicle) || obj_guard.is_kind_of(KindOf::Aircraft) {
            return ObjectType::Vehicle;
        }

        ObjectType::Unknown
    }

    /// Check if target is valid and alive
    ///
    /// Validates target still exists and hasn't been destroyed
    pub(crate) fn is_target_valid(&self, _obj_id: ObjectId) -> bool {
        let Some(obj_arc) = TheGameLogic::find_object_by_id(_obj_id) else {
            return false;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return false;
        };
        !obj_guard.is_destroyed()
    }

    /// Check if source can see target within vision range
    ///
    /// # Behavior
    /// - Gets vision range from source object
    /// - Calculates distance to target
    /// - Returns true if target is within vision range
    /// - Returns false if target is beyond vision range
    pub(crate) fn can_see_target(&self, source_id: ObjectId, target_id: ObjectId) -> bool {
        use crate::object_manager::get_object_manager;

        let object_manager = get_object_manager();
        let Ok(obj_mgr) = object_manager.read() else {
            return false; // Can't see if we can't access objects
        };

        // Borrow-first: extract pose/vision under the manager lock (no Arc clone).
        let Some((source_pos, vision_range)) = obj_mgr.with_object(source_id, |src| {
            let pos = src.get_position().clone();
            let vision = src
                .base()
                .read()
                .map(|base| base.get_vision_range())
                .unwrap_or(0.0);
            (pos, vision)
        }) else {
            return false; // Source not found / lock poisoned
        };
        let Some(target_pos) = obj_mgr.with_object(target_id, |tgt| tgt.get_position().clone())
        else {
            return false; // Target not found / lock poisoned
        };

        // Calculate distance and check if within vision range
        let distance = source_pos.distance(target_pos);
        distance <= vision_range
    }

    /// Check if target is an enemy (not on same team/alliance)
    /// Weapons can only fire on enemies, not on friendlies
    ///
    /// # Behavior
    /// - Gets teams for both source and target objects
    /// - Uses Team.get_relationship() to check team attitudes
    /// - Returns true if target is an Enemy (not Ally, Friend, or self)
    /// - Returns false for friendlies and self
    pub(crate) fn is_enemy_target(&self, source_obj_id: ObjectId, target_obj_id: ObjectId) -> bool {
        use crate::common::Relationship;
        use crate::object_manager::get_object_manager;

        // Early exit: can't be enemy to self
        if source_obj_id == target_obj_id {
            return false;
        }

        let object_manager = get_object_manager();
        let Ok(obj_mgr) = object_manager.read() else {
            return true; // If lock fails, assume enemy (safe fallback)
        };

        // Borrow-first: clone team Arcs under manager lock (no object Arc clone).
        let Some(source_team) = obj_mgr.with_object(source_obj_id, |src| src.get_team()) else {
            return true; // Source not found, assume enemy
        };
        let Some(target_team) = obj_mgr.with_object(target_obj_id, |tgt| tgt.get_team()) else {
            return true; // Target not found, assume enemy
        };
        drop(obj_mgr);

        // Check team relationship
        match (source_team, target_team) {
            (Some(source_team_lock), Some(target_team_lock)) => {
                // Both have teams, check relationship
                if let (Ok(source_t), Ok(target_t)) =
                    (source_team_lock.read(), target_team_lock.read())
                {
                    let relationship = source_t.get_relationship(&target_t);
                    // Only enemies can be targeted; not allies, friends, or self
                    matches!(relationship, Relationship::Enemies)
                } else {
                    true // Lock error, assume enemy
                }
            }
            (None, None) => {
                // Neither has a team - treat as enemies (can fire on neutral objects)
                true
            }
            (Some(_source_team_lock), None) => {
                // Target has no team but source does - assume neutral, can fire
                true
            }
            (None, Some(_target_team_lock)) => {
                // Source has no team but target does - assume neutral, can fire
                true
            }
        }
    }

    /// Determine fire mode based on weapon template
    pub(crate) fn determine_fire_mode(&self) -> FireMode {
        if !self.template.projectile_name.trim().is_empty() {
            let speed = self.template.weapon_speed;
            let lifetime = if speed > 0.0 {
                (self.template.attack_range / speed).max(0.0)
            } else {
                0.0
            };
            FireMode::Projectile { speed, lifetime }
        } else if self.template.is_contact_weapon() {
            FireMode::InstantImpact {
                splash_radius: self.template.primary_damage_radius,
            }
        } else if !self.template.laser_name.is_empty() {
            FireMode::ContinuousBeam {
                duration: 1.0,
                damage_per_frame: self.template.primary_damage / LOGICFRAMES_PER_SECOND as f32,
            }
        } else {
            let speed = self.template.weapon_speed;
            let lifetime = if speed > 0.0 {
                (self.template.attack_range / speed).max(0.0)
            } else {
                0.0
            };
            FireMode::Projectile { speed, lifetime }
        }
    }
    pub(crate) fn create_projectile(
        &self,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        target_pos: &Coord3D,
        target_obj_id: Option<ObjectId>,
        speed: f32,
        lifetime: f32,
        bonus: &WeaponBonus,
    ) -> Result<ObjectId, WeaponError> {
        // PARITY_NOTE: C++ projectile creation uses simple distance/speed for flight time,
        // not a fabricated ballistics calculator. The trajectory variable is unused here
        // because C++ creates projectiles as Object instances with DumbProjectileBehavior/MissileAIUpdate.
        let _flight_time = if speed > 0.1 {
            source_pos.distance(*target_pos) / speed
        } else {
            lifetime
        };

        log::debug!(
            "Creating projectile '{}' from {:?} to {:?}",
            self.template.projectile_name,
            source_pos,
            target_pos
        );

        if let Some(projectile_template) =
            TheObjectFactory::find_template(&self.template.projectile_name)
        {
            let mut owning_player = self.caller_player();
            let mut projectile_team = self.caller_team.clone();
            let mut source_veterancy = self
                .caller_veterancy
                .unwrap_or(crate::common::VeterancyLevel::Regular);

            if projectile_team.is_none() {
                if let Some(source_arc) = TheGameLogic::find_object_by_id(source_obj_id) {
                    if let Ok(source_guard) = source_arc.try_read() {
                        owning_player = source_guard.get_controlling_player();
                        source_veterancy = source_guard.get_veterancy_level();
                        if let Some(player_arc) = &owning_player {
                            if let Ok(player_guard) = player_arc.read() {
                                projectile_team = player_guard.get_default_team();
                            }
                        }
                        if projectile_team.is_none() {
                            projectile_team = source_guard.get_team();
                        }
                    }
                }
            }

            let projectile_arc = TheObjectFactory::new_object(
                projectile_template,
                projectile_team.as_ref().map(Arc::clone),
            )
            .map_err(|e| WeaponError::SystemError(format!("Projectile create failed: {}", e)))?;

            let projectile_id = projectile_arc
                .read()
                .map_err(|_| WeaponError::SystemError("Projectile lock failed".to_string()))?
                .get_id();

            {
                let mut proj_guard = projectile_arc
                    .write()
                    .map_err(|_| WeaponError::SystemError("Projectile lock failed".to_string()))?;
                let _ = proj_guard.set_position(source_pos);

                if let Some(source_arc) = TheGameLogic::find_object_by_id(source_obj_id) {
                    if let Ok(source_guard) = source_arc.try_read() {
                        proj_guard.set_producer(Some(&source_guard));
                        if source_guard.notify_special_power_completion_die() {
                            proj_guard.set_special_power_completion_creator(INVALID_OBJECT_ID);
                        } else {
                            proj_guard.set_special_power_completion_creator(source_obj_id);
                        }
                    } else {
                        proj_guard.set_special_power_completion_creator(source_obj_id);
                    }
                }
            }

            if let Some(player_arc) = owning_player {
                if let Ok(player_guard) = player_arc.read() {
                    if player_guard.get_num_battle_plans_active() > 0 {
                        if let Ok(mut proj_guard) = projectile_arc.write() {
                            player_guard.apply_battle_plan_bonuses_for_object(&mut proj_guard);
                        }
                    }
                }
            }

            let exhaust = self.template.get_projectile_exhaust(source_veterancy);

            let weapon_template = Arc::clone(&self.template);
            let mut launched = false;
            if let Ok(mut proj_guard) = projectile_arc.write() {
                let modules = proj_guard.behavior_modules();
                drop(proj_guard);

                for module in modules {
                    let mut did_launch = false;
                    module.with_module(|behavior| {
                        let Some(projectile_behavior) = module_projectile_launch_kind(behavior)
                        else {
                            return;
                        };

                        match projectile_behavior {
                            ProjectileLaunchKindMut::MissileAIUpdateBehavior(missile) => {
                                missile.projectile_launch_at_object_or_position(
                                    target_obj_id,
                                    target_pos,
                                    Some(source_obj_id),
                                    self.weapon_slot,
                                    self.current_barrel,
                                    Some(Arc::downgrade(&weapon_template)),
                                    exhaust.clone(),
                                );
                                did_launch = true;
                            }
                            ProjectileLaunchKindMut::NeutronMissileUpdate(neutron) => {
                                if let Some(launcher_arc) =
                                    TheGameLogic::find_object_by_id(source_obj_id)
                                {
                                    if let Ok(launcher_guard) = launcher_arc.read() {
                                        if let Some(victim_id) = target_obj_id {
                                            if let Some(victim_arc) =
                                                TheGameLogic::find_object_by_id(victim_id)
                                            {
                                                if let Ok(victim_guard) = victim_arc.read() {
                                                    neutron
                                                        .projectile_launch_at_object_or_position(
                                                            Some(&victim_guard),
                                                            Some(target_pos),
                                                            Some(&launcher_guard),
                                                            map_weapon_slot_to_common(
                                                                self.weapon_slot,
                                                            ),
                                                            self.current_barrel,
                                                            Some(&weapon_template),
                                                            None,
                                                        );
                                                    did_launch = true;
                                                }
                                            }
                                        } else {
                                            neutron.projectile_launch_at_object_or_position(
                                                None,
                                                Some(target_pos),
                                                Some(&launcher_guard),
                                                map_weapon_slot_to_common(self.weapon_slot),
                                                self.current_barrel,
                                                Some(&weapon_template),
                                                None,
                                            );
                                            did_launch = true;
                                        }
                                    }
                                }
                            }
                            ProjectileLaunchKindMut::DumbProjectileBehavior(dumb) => {
                                dumb.projectile_launch_at_object_or_position(
                                    target_obj_id,
                                    target_pos,
                                    source_obj_id,
                                    self.weapon_slot,
                                    self.current_barrel,
                                    Some(Arc::clone(&weapon_template)),
                                );
                                did_launch = true;
                            }
                        }
                    });

                    if did_launch {
                        launched = true;
                        break;
                    }
                }
            }

            report_missile_for_countermeasures(projectile_id, target_obj_id);

            return Ok(projectile_id);
        }

        Err(WeaponError::SystemError(format!(
            "Projectile template '{}' not found",
            self.template.projectile_name
        )))
    }

    pub(crate) fn create_laser_object(
        &self,
        source_obj_id: ObjectId,
        target_obj_id: Option<ObjectId>,
        target_pos: &Coord3D,
        damage_per_frame: f32,
        duration: f32,
    ) -> Result<Option<ObjectId>, WeaponError> {
        if self.template.laser_name.is_empty() {
            return Ok(None);
        }

        let Some(source_arc) = TheGameLogic::find_object_by_id(source_obj_id) else {
            return Err(WeaponError::InvalidTarget);
        };
        let (team_arc, source_pos) = {
            let source_guard = source_arc
                .read()
                .map_err(|_| WeaponError::SystemError("Source object lock failed".to_string()))?;
            let team_arc = source_guard
                .get_controlling_player()
                .and_then(|player| {
                    player
                        .read()
                        .ok()
                        .and_then(|guard| guard.get_default_team())
                })
                .or_else(|| source_guard.get_team());
            let Some(team_arc) = team_arc else {
                return Err(WeaponError::SystemError(
                    "Laser creation requires source player default team".to_string(),
                ));
            };
            (team_arc, *source_guard.get_position())
        };

        let team_guard = team_arc
            .read()
            .map_err(|_| WeaponError::SystemError("Source team lock failed".to_string()))?;

        let Some(template) =
            crate::helpers::TheThingFactory::find_template(&self.template.laser_name)
        else {
            return Err(WeaponError::SystemError(format!(
                "Laser template '{}' not found",
                self.template.laser_name
            )));
        };

        let factory = crate::helpers::TheThingFactory::get()
            .map_err(|e| WeaponError::SystemError(e.to_string()))?;
        let laser_obj = factory
            .new_object(template, &team_guard)
            .map_err(|e| WeaponError::SystemError(e.to_string()))?;

        let mut laser_guard = laser_obj
            .write()
            .map_err(|_| WeaponError::SystemError("Laser object lock failed".to_string()))?;
        // C++ Weapon.cpp:2442-2448. Start from the passed aim point. Raise
        // non-projectile, non-airborne victims by 10 so the beam is not in
        // their feet. Do not replace the aim point with getPosition().
        let mut end_pos = *target_pos;
        if let Some(target_id) = target_obj_id {
            let raise = TheGameLogic::find_object_by_id(target_id)
                .and_then(|arc| {
                    arc.read().ok().map(|guard| {
                        !guard.is_kind_of(KindOf::Projectile) && !guard.is_airborne_target()
                    })
                })
                .unwrap_or(false);
            if raise {
                end_pos.z += 10.0;
            }
        }
        let _ = laser_guard.set_position(&source_pos);
        let laser_id = laser_guard.get_id();

        let _ = (damage_per_frame, duration);

        let client_modules = laser_guard.client_update_modules();
        drop(laser_guard);

        let source_guard = source_arc
            .read()
            .map_err(|_| WeaponError::SystemError("Source object lock failed".to_string()))?;
        let target_arc = target_obj_id.and_then(TheGameLogic::find_object_by_id);
        let target_guard = match target_arc.as_ref() {
            Some(arc) => arc.read().ok(),
            None => None,
        };
        let target_ref = target_guard.as_deref();

        for module in client_modules {
            module.with_module(|module| {
                if let Some(laser_update) = module.get_laser_update_interface() {
                    laser_update.init_laser(
                        Some(source_guard.get_id()),
                        target_ref.map(|target| target.get_id()),
                        Some(source_pos.to_array()),
                        Some(end_pos.to_array()),
                        self.template.laser_bone_name.clone(),
                        0,
                    );
                }
            });
        }

        Ok(Some(laser_id))
    }

    /// Fire weapon effects (sound, VFX).
    ///
    /// C++ Weapon.cpp:899-950 — detonation uses projectile detonate FX/OCL;
    /// SuspendFXDelay nulls FX; undetected stealth skips muzzle FX/sound.
    pub(crate) fn fire_weapon_effects(
        &self,
        source_obj_id: ObjectId,
        source_pos: &Coord3D,
        impact_pos: &Coord3D,
        is_projectile_detonation: bool,
        bonus: &WeaponBonus,
        borrowed_source: Option<&crate::object::Object>,
    ) -> Result<(), WeaponError> {
        let current_frame = TheGameLogic::get_frame();
        let fx_suspended = current_frame < self.suspend_fx_frame;

        let borrowed_source = borrowed_source.filter(|source| source.get_id() == source_obj_id);
        let SourceFireFx {
            veterancy,
            stealth_suppressed: stealthed_hidden,
            drawable,
            pose,
        } = self.source_fire_fx(source_obj_id, borrowed_source);
        let skip_muzzle_fx = stealthed_hidden || fx_suspended;
        // FireSound is FiringTracker::shotFired, not this FX path.

        let fx = if skip_muzzle_fx {
            None
        } else if is_projectile_detonation {
            self.template.get_projectile_detonate_fx(veterancy)
        } else {
            self.template.get_fire_fx(veterancy)
        };
        let fx = fx.map(|name| crate::effects::FXList::new(name.name()));
        let fx = fx.as_ref();
        let weapon_speed = self.template.weapon_speed;
        let damage_radius = self.template.get_primary_damage_radius(bonus);
        // Drop the object read before the drawable write. Model draw reads
        // bones and must not re-enter a guard this thread still holds.
        let mut handled = stealthed_hidden;
        if !stealthed_hidden {
            if let Some(drawable) = &drawable {
                if let Ok(mut draw) = drawable.try_write() {
                    let recoil = self.template.weapon_recoil;
                    let recoil_angle = if recoil == 0.0 {
                        0.0
                    } else {
                        (impact_pos.y - source_pos.y).atan2(impact_pos.x - source_pos.x)
                    };
                    if let Some(source) = borrowed_source {
                        draw.apply_weapon_recoil_from_orientation(
                            recoil,
                            recoil_angle,
                            source.get_orientation(),
                        );
                    } else {
                        draw.apply_weapon_recoil(recoil, recoil_angle);
                    }
                    handled = draw.handle_weapon_fire_fx(
                        self.weapon_slot,
                        self.current_barrel,
                        fx,
                        impact_pos,
                        weapon_speed,
                        damage_radius,
                        pose.as_ref(),
                    );
                }
            }
        }

        if !handled {
            if let Some(fx_list) = fx {
                let where_without_drawable = if self.template.is_contact_weapon() {
                    *impact_pos
                } else {
                    *source_pos
                };
                let (where_pos, matrix) = drawable
                    .as_ref()
                    .and_then(|drawable| {
                        drawable.try_read().ok().map(|draw| {
                            let pos = if self.template.is_contact_weapon() {
                                *impact_pos
                            } else {
                                draw.get_position()
                            };
                            (pos, Some(draw.get_transform_matrix()))
                        })
                    })
                    .unwrap_or((where_without_drawable, None));
                let _ = fx_list.do_fx_pos(
                    &where_pos,
                    matrix.as_ref(),
                    weapon_speed,
                    Some(impact_pos),
                    damage_radius,
                );
            }
        }
        let ocl = if is_projectile_detonation {
            self.template.get_projectile_detonation_ocl(veterancy)
        } else {
            self.template.get_fire_ocl(veterancy)
        };
        if let Some(ocl) = ocl {
            if let Some(source) = borrowed_source {
                let ctx = crate::object_creation_list::live_creation_context();
                let _ = ocl.create_with_objects(&ctx, source, None, 0);
            } else if let Some(source_arc) = TheGameLogic::find_object_by_id(source_obj_id) {
                let _ = ObjectCreationList::create(&ocl, &source_arc, None);
            } else {
                let _ = ocl.create_at_position(source_pos, source_obj_id);
            }
        }

        Ok(())
    }

    /// CPP Weapon.cpp:899–926: read source state at the FX boundary. The
    /// existing client drawable handle is a temporary visual boundary, never
    /// independently owned gameplay or a retained source reference in Weapon.
    pub(crate) fn source_fire_fx(
        &self,
        source_obj_id: ObjectId,
        borrowed_source: Option<&crate::object::Object>,
    ) -> SourceFireFx {
        let read_source = |source: &crate::object::Object| {
            let hidden = !source.is_locally_controlled()
                && source.test_status(ObjectStatusTypes::Stealthed)
                && !source.test_status(ObjectStatusTypes::Detected)
                && !source.test_status(ObjectStatusTypes::Disguised)
                && !source.is_kind_of(KindOf::Mine)
                && !self.template.play_fx_when_stealthed;
            SourceFireFx {
                veterancy: source.get_veterancy_level(),
                stealth_suppressed: hidden,
                drawable: source.get_drawable(),
                pose: Some(crate::object::draw::draw_module::WeaponFireFxSource {
                    position: *source.get_position(),
                    transform: source.get_transform_matrix(),
                }),
            }
        };
        borrowed_source
            .filter(|source| source.get_id() == source_obj_id)
            .map(read_source)
            .or_else(|| {
                crate::object::registry::OBJECT_REGISTRY.with_object(source_obj_id, read_source)
            })
            .unwrap_or(SourceFireFx {
                veterancy: crate::common::VeterancyLevel::Regular,
                stealth_suppressed: false,
                drawable: None,
                pose: None,
            })
    }

    pub(crate) fn projectile_damage_source_id(
        &self,
        source_obj_id: ObjectId,
        borrowed_source: Option<&crate::object::Object>,
    ) -> ObjectId {
        let borrowed_source = borrowed_source.filter(|source| source.get_id() == source_obj_id);
        let source_arc = if borrowed_source.is_none() {
            TheGameLogic::find_object_by_id(source_obj_id)
        } else {
            None
        };
        let source_lease = source_arc.as_ref().and_then(|arc| arc.read().ok());
        let Some(source) = borrowed_source.or(source_lease.as_deref()) else {
            return source_obj_id;
        };
        if !source.is_kind_of(KindOf::Projectile) {
            return source_obj_id;
        }

        for mut behavior in source.get_behavior_modules() {
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            let Some(projectile) = guard.get_projectile_update_interface() else {
                continue;
            };
            let launcher_id = projectile.projectile_get_launcher_id();
            if launcher_id != INVALID_ID {
                return launcher_id;
            }
        }

        source_obj_id
    }

    /// Weapon.cpp:1281–1284 captures victim identity and 3D sphere distance
    /// before any hit callback can move or remove another object.
    pub(crate) fn snapshot_radius_targets(
        &self,
        world: &WorldServices,
        source_obj_id: ObjectId,
        center: &Coord3D,
        radius: f32,
        borrowed_source: Option<&crate::object::Object>,
    ) -> Result<Vec<RadiusDamageTarget>, WeaponError> {
        // Mounted collision populates these COIs. Core's separate GameLogic
        // centre index tracks positions without the original COI traversal.
        let candidates = world
            .logic_managers()
            .partition
            .try_read()
            .map_err(|error| {
                WeaponError::SystemError(format!("Blast partition unavailable: {error}"))
            })?
            .ordered_search_candidates(center, radius);
        let radius_squared = radius * radius;
        let source = borrowed_source.filter(|source| source.get_id() == source_obj_id);
        // The partition walks the first occurrence of every COI. The C++
        // iterator prepends each match and ITER_FASTEST skips the sort.
        Ok(candidates
            .into_iter()
            .rev()
            .filter_map(|id| {
                let borrowed = source.filter(|actor| actor.get_id() == id);
                let stored = if borrowed.is_none() {
                    world.object_registry().get_object(id)
                } else {
                    None
                };
                let lease = stored.as_ref().and_then(|actor| actor.try_read().ok());
                let actor = borrowed.or(lease.as_deref())?;
                let geometry = actor.get_geometry_info();
                let delta = geometry.get_center_position(actor.get_position()) - *center;
                let center_squared = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
                let sphere = geometry.get_bounding_sphere_radius();
                let distance_squared =
                    generals_sim::object::sphere_edge_distance_squared(center_squared, sphere);
                // PartitionManager.cpp:903 uses an open outer boundary.
                drop(lease);
                (distance_squared < radius_squared).then_some(RadiusDamageTarget {
                    id,
                    distance_squared,
                    registered: stored,
                })
            })
            .collect())
    }

    /// Weapon.cpp:1470 calls the actual victim's damage handlers.
    fn apply_damage_to_object_with_source(
        &mut self,
        obj_id: ObjectId,
        damage_info: &mut crate::damage::DamageInfo,
        mut borrowed_source: Option<&mut Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<f32, WeaponError> {
        use crate::object_manager::get_object_manager;

        if let Some(source) = borrowed_source
            .as_deref_mut()
            .filter(|source| source.get_id() == obj_id)
        {
            source.attempt_damage(damage_info).map_err(|error| {
                WeaponError::SystemError(format!("Failed to apply damage: {error}"))
            })?;
            return Ok(damage_info.output.actual_damage_dealt);
        }

        log::debug!(
            "Applying {} damage (type: {:?}) to object {}",
            damage_info.input.amount,
            damage_info.input.damage_type,
            obj_id
        );

        if self.caller_source(obj_id).is_some() {
            self.queue_self_damage(self.build_engine_damage_info(damage_info));
            return Ok(damage_info.input.amount);
        }

        if let Some(result) =
            crate::object::registry::OBJECT_REGISTRY.with_object_mut(obj_id, |obj| {
                obj.attempt_damage_with_attacker_targeter(
                    damage_info,
                    borrowed_source,
                    base_targeter,
                )
                .map(|_| damage_info.output.actual_damage_dealt)
                .map_err(|err| WeaponError::SystemError(format!("Failed to apply damage: {}", err)))
            })
        {
            return result;
        }

        // Fallback lookup only. A damage callback such as RebuildHoleExposeDie
        // can create a new object in this manager before it returns.
        let base = get_object_manager()
            .read()
            .map_err(|error| {
                WeaponError::SystemError(format!("Failed to read object manager: {error}"))
            })?
            .with_object(obj_id, |instance| instance.base())
            .ok_or(WeaponError::InvalidTarget)?;
        let mut engine_damage_info = self.build_engine_damage_info(damage_info);
        base.write()
            .map_err(|_| WeaponError::SystemError("Failed to acquire base object lock".into()))?
            .attempt_damage(&mut engine_damage_info)
            .map_err(|error| {
                WeaponError::SystemError(format!("Failed to apply damage: {error}"))
            })?;
        damage_info.output.actual_damage_dealt = engine_damage_info.output.actual_damage_dealt;
        damage_info.output.actual_damage_clipped = engine_damage_info.output.actual_damage_clipped;
        damage_info.output.no_effect = engine_damage_info.output.no_effect;
        Ok(engine_damage_info.output.actual_damage_dealt)
    }

    /// Random float generator using synchronized game-logic RNG.
    pub(crate) fn random_float(&self, min: f32, max: f32) -> f32 {
        get_game_logic_random_value_real(min, max)
    }
}

/// C++ Weapon.cpp:1144-1155 — SMALL_MISSILE vs non-supersonic countermeasure victims.
/// generals-sim owns admission; this host only reads object facts and executes
/// the admitted report effect at the same synchronous launch point.
fn report_missile_for_countermeasures(projectile_id: ObjectId, victim_id: Option<ObjectId>) {
    let projectile_is_small_missile = TheGameLogic::find_object_by_id(projectile_id)
        .and_then(|proj_arc| {
            proj_arc
                .read()
                .ok()
                .map(|proj_guard| proj_guard.is_kind_of(KindOf::SmallMissile))
        })
        .unwrap_or(false);

    let victim_facts = victim_id.and_then(|victim_id| {
        let victim_arc = TheGameLogic::find_object_by_id(victim_id)?;
        let victim_guard = victim_arc.read().ok()?;
        let (has_ai, locomotor_is_supersonic) = match victim_guard.get_ai() {
            Some(ai) => (
                true,
                ai.lock()
                    .ok()
                    .map(|ai_guard| {
                        ai_guard.get_cur_locomotor_set_type() == LocomotorSetType::Supersonic
                    })
                    .unwrap_or(false),
            ),
            None => (false, false),
        };
        let facts = generals_sim::weapon::CountermeasureVictimReportFacts {
            has_active_countermeasures: victim_guard.has_countermeasures(),
            has_ai,
            locomotor_is_supersonic,
        };
        drop(victim_guard);
        Some((victim_arc, facts))
    });

    let decision = generals_sim::weapon::evaluate_countermeasure_report_at_launch(
        projectile_is_small_missile,
        victim_facts.as_ref().map(|(_, facts)| *facts),
    );
    if decision != generals_sim::weapon::CountermeasureReportDecision::ReportAtLaunch {
        return;
    }
    let Some((victim_arc, _)) = victim_facts else {
        return;
    };
    if let Ok(victim_guard) = victim_arc.read() {
        victim_guard.report_missile_for_countermeasures(projectile_id);
    }
}
