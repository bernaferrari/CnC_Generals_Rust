//! Whole-player `AutoHealBehavior` pulses (TechHospital / TechRepairBay).
//!
//! C++ `AutoHealBehavior::update` (`AutoHealBehavior.cpp:180-199`) iterates the
//! healer's controlling player, filters dead, off-map, wrong-kind, forbidden-kind,
//! and full-health objects (`AutoHealBehavior.cpp:45-65`), then pulses each one.
//! Because the retail tech-building modules have radius zero, those pulses use
//! ordinary `Object::attemptHealing`; they are not sole-benefactor exclusive.

use super::ObjectId;
use crate::game_logic::GameLogic;
use generals_sim::object::auto_heal_behavior::AutoHealBehaviorModuleData;
use std::collections::HashMap;

const LOGIC_FRAMES_PER_SECOND: f64 = 30.0;

#[derive(Debug, Clone)]
struct HostWholePlayerAutoHealModule {
    healer: ObjectId,
    owner_player: Option<u32>,
    tag: Box<str>,
    amount: f32,
    delay_frames: u32,
    required_kind: u128,
    forbidden_kind: u128,
    skip_self: bool,
    radius: f32,
}

#[derive(Debug, Clone)]
struct HostWholePlayerAutoHealClock {
    elapsed_frames: f64,
}

/// Per-object/module pulse clocks. Whole-player AutoHeal continues cycling while
/// a tech building is neutral, so capture does not restart its next pulse.
#[derive(Debug, Clone, Default)]
pub(crate) struct HostWholePlayerAutoHealRegistry {
    clocks: HashMap<ObjectId, HashMap<Box<str>, HostWholePlayerAutoHealClock>>,
}

impl HostWholePlayerAutoHealRegistry {
    pub(crate) fn clear(&mut self) {
        self.clocks.clear();
    }

    /// Advance one authored module and report whether this frame is its pulse.
    /// The constructor-equivalent 1..=HealingDelay phase is deterministic for
    /// this object/module pair, keeping independent tech buildings desynchronized
    /// without consuming unrelated shared logic-random draws at first scan time.
    fn advance_module(
        &mut self,
        module: &HostWholePlayerAutoHealModule,
        dt_frames: f64,
    ) -> bool {
        if dt_frames <= 0.0 || !dt_frames.is_finite() {
            return false;
        }

        let object_clocks = self.clocks.entry(module.healer).or_default();
        if !object_clocks.contains_key(&*module.tag) {
            let initial_elapsed = constructor_phase_elapsed_frames(
                module.healer,
                &module.tag,
                module.delay_frames,
            );
            object_clocks.insert(
                module.tag.clone(),
                HostWholePlayerAutoHealClock {
                    elapsed_frames: initial_elapsed,
                },
            );
        }
        let Some(clock) = object_clocks.get_mut(&*module.tag) else {
            return false;
        };

        let delay = f64::from(module.delay_frames);
        if delay <= 0.0 {
            return true;
        }

        clock.elapsed_frames += dt_frames;
        if clock.elapsed_frames + f64::EPSILON < delay {
            return false;
        }
        clock.elapsed_frames -= delay;
        if clock.elapsed_frames < 0.0 {
            clock.elapsed_frames = 0.0;
        }
        true
    }
}

/// Initial elapsed time that makes the first pulse occur after a stable
/// constructor-style phase in the inclusive range 1..=delay frames.
fn constructor_phase_elapsed_frames(healer: ObjectId, tag: &str, delay_frames: u32) -> f64 {
    if delay_frames == 0 {
        return 0.0;
    }
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ u64::from(healer.0);
    for byte in tag.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let phase = 1 + hash % u64::from(delay_frames);
    (u64::from(delay_frames) - phase) as f64
}

/// C++ `TEST_KINDOFMASK_ANY`: any intersection, not `isKindOfMulti`'s all-bits test.
fn kind_mask_intersects(object_mask: u128, mask: u128) -> bool {
    mask != 0 && (object_mask & mask) != 0
}

fn whole_player_auto_heal_accepts_target(
    target_dead: bool,
    same_controlling_player: bool,
    target_off_map: bool,
    skip_self: bool,
    is_self: bool,
    object_kind_mask: u128,
    required_kind: u128,
    forbidden_kind: u128,
    health: f32,
    max_health: f32,
) -> bool {
    if target_dead || !same_controlling_player || target_off_map {
        return false;
    }
    if skip_self && is_self {
        return false;
    }
    if !kind_mask_intersects(object_kind_mask, required_kind) {
        return false;
    }
    if kind_mask_intersects(object_kind_mask, forbidden_kind) {
        return false;
    }
    health < max_health
}

impl GameLogic {
    /// C++ whole-player AutoHeal pass for authored `AutoHealBehavior` modules.
    pub fn update_whole_player_auto_heal(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_whole_player_auto_heal_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_whole_player_auto_heal_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if dt <= 0.0 {
            return Ok(());
        }

        // Snapshot every active authored whole-player AutoHeal module. The host
        // owns residual module scheduling rather than instantiating C++ module
        // objects, so scalar module data is copied out before the mutable heal pass.
        let mut modules = Vec::new();
        for (healer_id, object) in self.objects.registered() {
            // AutoHealBehavior::update returns forever when the healer itself is
            // effectively dead. This is deliberately not an HP-derived predicate.
            if object.status.effectively_dead {
                continue;
            }
            let Some(template) = object.get_template().draw.receiving_client_template.as_ref() else {
                continue;
            };
            if !template.has_whole_player_auto_heal() {
                continue;
            }
            for entry in template.behavior_modules().iter() {
                if !entry.name.as_str().eq_ignore_ascii_case("AutoHealBehavior") {
                    continue;
                }
                let guard = entry.data.read();
                let Some(data) = guard.downcast_ref::<AutoHealBehaviorModuleData>() else {
                    continue;
                };
                if !data.affects_whole_player || !data.initially_active {
                    continue;
                }
                modules.push(HostWholePlayerAutoHealModule {
                    healer: *healer_id,
                    owner_player: object.owner_player_id,
                    tag: entry.module_tag.as_str().into(),
                    amount: data.healing_amount as f32,
                    delay_frames: data.healing_delay,
                    required_kind: data.kind_of,
                    forbidden_kind: data.forbidden_kind_of,
                    skip_self: data.skip_self_for_healing,
                    radius: data.radius,
                });
            }
        }

        if modules.is_empty() {
            return Ok(());
        }

        let dt_frames = f64::from(dt) * LOGIC_FRAMES_PER_SECOND;
        let mut due_modules = Vec::new();
        for module in modules {
            if self
                .logistics.healing.whole_player_auto_heal
                .advance_module(&module, dt_frames)
            {
                due_modules.push(module);
            }
        }
        if due_modules.is_empty() {
            return Ok(());
        }

        let object_ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        let now = self.timing.frame;

        for module in due_modules {
            let targets_to_heal: Vec<ObjectId> = object_ids
                .iter()
                .filter_map(|target_id| {
                    let legal = self.objects.get(target_id).is_some_and(|target| {
                        whole_player_auto_heal_accepts_target(
                            target.status.effectively_dead,
                            target.owner_player_id == module.owner_player,
                            target.status.off_map,
                            module.skip_self,
                            *target_id == module.healer,
                            target.kind_of_cpp_mask(),
                            module.required_kind,
                            module.forbidden_kind,
                            target.active_body_ledger.health.current,
                            target.active_body_ledger.health.maximum,
                        )
                    });
                    legal.then_some(*target_id)
                })
                .collect();

            // C++ collects the player scan before any pulseHealObject callback;
            // keep this scan fixed across the module's pulse series.
            for target_id in targets_to_heal {
                // pulseHealObject chooses ordinary attemptHealing only for radius
                // zero. Retail TechHospital/TechRepairBay take this branch, so
                // multiple healers can pulse the same beneficiary independently.
                if module.radius == 0.0 {
                    let _ = self.apply_owned_healing_with_effects(
                        target_id,
                        module.amount,
                        Some(module.healer),
                        presentation_effects,
                    )?;
                } else {
                    let _ = self.attempt_owned_healing_from_sole_benefactor_with_effects(
                        target_id,
                        module.amount,
                        module.healer,
                        module.delay_frames,
                        now,
                        presentation_effects,
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use glam::Vec3;

    fn auto_heal_world() -> GameLogic {
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "whole-player-auto-heal.ini".to_string(),
            "Object TestTechHospital\n KindOf = STRUCTURE\n Body = ActiveBody BodyTag\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = AutoHealBehavior ModuleTag_AutoHeal01\n HealingAmount = 2\n HealingDelay = 1000\n AffectsWholePlayer = Yes\n StartsActive = Yes\n KindOf = INFANTRY\n End\nEnd\n\
             Object TestInfantry\n KindOf = INFANTRY\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
             Object TestVehicle\n KindOf = VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
                .to_string(),
        )])
        .unwrap();
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "HealerOwner", true));
        world.add_player(Player::new(2, Team::China, "OtherOwner", true));
        world.admit_receiving_module_content(content).unwrap();
        world
    }

    #[test]
    fn tech_hospital_pulses_same_player_damaged_infantry_only() {
        let mut world = auto_heal_world();
        let hospital = world
            .create_object_for_player("TestTechHospital", 1, Vec3::ZERO)
            .unwrap();
        let infantry = world
            .create_object_for_player("TestInfantry", 1, Vec3::ZERO)
            .unwrap();
        let enemy_infantry = world
            .create_object_for_player("TestInfantry", 2, Vec3::ZERO)
            .unwrap();
        let vehicle = world
            .create_object_for_player("TestVehicle", 1, Vec3::ZERO)
            .unwrap();
        let off_map_infantry = world
            .create_object_for_player("TestInfantry", 1, Vec3::ZERO)
            .unwrap();
        let dead_infantry = world
            .create_object_for_player("TestInfantry", 1, Vec3::ZERO)
            .unwrap();
        let full_infantry = world
            .create_object_for_player("TestInfantry", 1, Vec3::ZERO)
            .unwrap();

        for id in [infantry, enemy_infantry, vehicle, off_map_infantry, dead_infantry] {
            world.host_object_mut(id).unwrap().internal_change_health(-50.0);
        }
        world.host_object_mut(off_map_infantry).unwrap().status.off_map = true;
        world.host_object_mut(dead_infantry).unwrap().status.effectively_dead = true;
        assert!(world.objects.contains_key(&hospital));

        for _ in 0..30 {
            world.update_whole_player_auto_heal(1.0 / 30.0).unwrap();
        }

        assert_eq!(world.host_object(infantry).unwrap().active_body_ledger.health.current, 52.0);
        assert_eq!(world.host_object(enemy_infantry).unwrap().active_body_ledger.health.current, 50.0);
        assert_eq!(world.host_object(vehicle).unwrap().active_body_ledger.health.current, 50.0);
        assert_eq!(world.host_object(off_map_infantry).unwrap().active_body_ledger.health.current, 50.0);
        assert_eq!(world.host_object(dead_infantry).unwrap().active_body_ledger.health.current, 50.0);
        assert_eq!(world.host_object(full_infantry).unwrap().active_body_ledger.health.current, 100.0);
    }

    #[test]
    fn radius_zero_whole_player_healers_do_not_exclude_each_other() {
        let mut world = auto_heal_world();
        world
            .create_object_for_player("TestTechHospital", 1, Vec3::ZERO)
            .unwrap();
        world
            .create_object_for_player("TestTechHospital", 1, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        let infantry = world
            .create_object_for_player("TestInfantry", 1, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(infantry).unwrap().internal_change_health(-50.0);

        for _ in 0..60 {
            world.update_whole_player_auto_heal(1.0 / 30.0).unwrap();
        }

        // Two independent radius-zero module instances pulse twice each: 4 × 2 HP.
        assert_eq!(world.host_object(infantry).unwrap().active_body_ledger.health.current, 58.0);
    }

    #[test]
    fn target_filter_uses_any_kind_intersection() {
        assert!(whole_player_auto_heal_accepts_target(
            false, true, false, false, false, 0b0101, 0b0100, 0, 10.0, 100.0
        ));
        assert!(!whole_player_auto_heal_accepts_target(
            false, true, false, false, false, 0b0101, 0b0010, 0, 10.0, 100.0
        ));
        assert!(!whole_player_auto_heal_accepts_target(
            false, true, false, false, false, 0b0101, 0b0100, 0b0001, 10.0, 100.0
        ));
    }
}
