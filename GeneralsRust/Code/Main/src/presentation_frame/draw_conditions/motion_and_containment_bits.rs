use super::*;
impl DrawConditionFacts {
    pub(super) fn motion_and_containment_bits(&self, mut bits: u128) -> u128 {
        use crate::game_logic::host_enum_table_residual::{
            attacking_model_bit, deployed_model_bit, moving_model_bit, radar_extending_model_bit,
            radar_upgraded_model_bit,
        };
        // Wave 526: MOVING/ATTACKING via name-table helpers (parity with MC_BIT_*).
        let move_b = moving_model_bit();
        let atk_b = attacking_model_bit();
        bits &= !(1u128 << move_b);
        bits &= !(1u128 << atk_b);
        if self.moving {
            bits |= 1u128 << move_b;
        }
        if self.attacking {
            bits |= 1u128 << atk_b;
        }
        // Wave 517: slot-aware FIRING / BETWEEN / PREATTACK / RELOADING + PANICKING.
        // Combat popping fix: the twelve weapon condition bits are derived by
        // the host every logic frame (`sync_weapon_model_conditions_from_status`,
        // mirroring C++ Object::adjustModelConditionForWeaponStatus,
        // Object.cpp:4683-4761). Re-deriving them here per presentation frame
        // from coarser residuals (`attacking && !is_firing_weapon` → PREATTACK)
        // flapped the model condition between shots, popping units out of
        // their combat poses. Pass the host-synced bits through untouched and
        // only stamp PANICKING here (USING_WEAPON pairing lives in the Wave
        // 505 block further down).
        {
            use crate::game_logic::host_enum_table_residual::panicking_model_bit;
            if self.is_panicking {
                bits |= 1u128 << panicking_model_bit();
            }
            let _ = self.moving_backwards; // freeze residual; no dedicated ZH model bit
        }
        // Wave 524: clear door 1..4 banks then set active phase bit on each door bank
        // hq-tjodx: only the reserved hangar is driven by production_door_phase;
        // other hangars keep pose-authored DOOR_N bits (ProductionUpdate m_doors[]).
        {
            use crate::game_logic::host_enum_table_residual::{
                door_1_closing_model_bit, door_1_opening_model_bit, door_1_waiting_open_model_bit,
                door_1_waiting_to_close_model_bit, door_2_closing_model_bit,
                door_2_opening_model_bit, door_2_waiting_open_model_bit,
                door_2_waiting_to_close_model_bit, door_3_closing_model_bit,
                door_3_opening_model_bit, door_3_waiting_open_model_bit,
                door_3_waiting_to_close_model_bit, door_4_closing_model_bit,
                door_4_opening_model_bit, door_4_waiting_open_model_bit,
                door_4_waiting_to_close_model_bit,
            };
            let banks = [
                (
                    door_1_opening_model_bit(),
                    door_1_waiting_open_model_bit(),
                    door_1_waiting_to_close_model_bit(),
                    door_1_closing_model_bit(),
                ),
                (
                    door_2_opening_model_bit(),
                    door_2_waiting_open_model_bit(),
                    door_2_waiting_to_close_model_bit(),
                    door_2_closing_model_bit(),
                ),
                (
                    door_3_opening_model_bit(),
                    door_3_waiting_open_model_bit(),
                    door_3_waiting_to_close_model_bit(),
                    door_3_closing_model_bit(),
                ),
                (
                    door_4_opening_model_bit(),
                    door_4_waiting_open_model_bit(),
                    door_4_waiting_to_close_model_bit(),
                    door_4_closing_model_bit(),
                ),
            ];
            // Door 1 follows the legacy shared phase. Doors 2-4 keep pose bits.
            let (open_b, wait_b, wait_close_b, close_b) = banks[0];
            bits &= !(1u128 << open_b);
            bits &= !(1u128 << wait_b);
            bits &= !(1u128 << wait_close_b);
            bits &= !(1u128 << close_b);
            match self.production_door_phase {
                1 => bits |= 1u128 << open_b,
                2 => bits |= 1u128 << wait_b,
                // C++ ProductionUpdate never plays WAITING_TO_CLOSE.
                3 | 4 => bits |= 1u128 << close_b,
                _ => {}
            }
            let _ = banks;
        }
        // Wave 501: deployed / radar dish residual bits for mesh subobject selection.
        let dep_b = deployed_model_bit();
        if self.is_deployed {
            bits |= 1u128 << dep_b;
        } else {
            bits &= !(1u128 << dep_b);
        }
        let radar_ext_b = radar_extending_model_bit();
        let radar_up_b = radar_upgraded_model_bit();
        if self.radar_extend_complete {
            // A subsequent C++ extend request can set RADAR_EXTENDING while
            // the existing RADAR_UPGRADED condition remains set.
            bits |= 1u128 << radar_up_b;
        } else if self.radar_active {
            // Dish animating / active without complete → extending residual.
            bits |= 1u128 << radar_ext_b;
            bits &= !(1u128 << radar_up_b);
        } else {
            bits &= !(1u128 << radar_up_b);
            bits &= !(1u128 << radar_ext_b);
        }
        // DozerAIUpdate and BuildAssistant own the construction phase bits.
        // They can change before the percent moves, and also during selling.
        // Wave 504/507: garrisoned residual for structures.
        // C++ DockUpdate.cpp:306-337 owns DOCKING / DOCKING_BEGINNING /
        // DOCKING_ACTIVE / DOCKING_ENDING on the host model_condition_bits;
        // do not overwrite them from coarse AIState.
        {
            use crate::game_logic::host_enum_table_residual::garrisoned_model_bit;
            let g_b = garrisoned_model_bit();
            if self.is_structure && self.occupant_count > 0 {
                bits |= 1u128 << g_b;
            } else {
                bits &= !(1u128 << g_b);
            }
            // cnc-7nw: RIDER1..8 are owned by the logic host object and pass
            // through untouched here.  C++ never derives them from occupancy:
            // RiderChangeContain.cpp:199 sets the exact per-slot authored
            // `m_modelConditionFlagType` for the entering rider's RiderN
            // template slot, and RiderChangeContain.cpp:269 clears exactly
            // that slot's mask when it leaves (WeaponSet.h:74-81 maps
            // WEAPONSET_RIDER1..8 onto MODELCONDITION_RIDER1..8).  Riders in
            // non-contiguous slots therefore accumulate non-contiguous bits
            // (slots 1+3 → RIDER1+RIDER3) in Object::model_condition_bits —
            // never RIDER1..n contiguously from occupant count, and ordinary
            // transports never raise RIDER bits at all.
            let _ = (self.combat_cycle_rider, &self.ai_state);
        }
        // C++ WaveGuideUpdate.cpp:647 owns MODELCONDITION_FLOODED, and C++
        // AIStates.cpp:1626,1817-1834 + Chinook rappel own CLIMBING / RAPPELLING
        // on the host model_condition_bits; pass them through untouched rather
        // than re-deriving them from cell_is_underwater / cell_is_cliff.
        let _ = (
            self.cell_is_underwater,
            self.cell_is_cliff,
            self.airborne_target,
            self.is_unit,
        );

        // Wave 505: parachuting / jet exhaust / using-weapon pose residual bits.
        {
            use crate::game_logic::host_enum_table_residual::{
                jetexhaust_model_bit, parachuting_model_bit,
            };
            let para_b = parachuting_model_bit();
            if self.parachuting && self.parachute_open {
                bits |= 1u128 << para_b;
            } else {
                bits &= !(1u128 << para_b);
            }
            let jet_b = jetexhaust_model_bit();
            // C++ JetAIUpdate::update owns JETEXHAUST (velocity>0 && ALLOW_AIR_LOCO).
            // Do not invent exhaust from ground taxi or zero-velocity hover.
            if !matches!(self.object_type, PresentationObjectType::Aircraft) {
                bits &= !(1u128 << jet_b);
            }
            // C++ Object.cpp:4697-4750 & WeaponSet.cpp:339-342:
            // USING_WEAPON_{A,B,C} is set iff conditionToSet != WSF_NONE.
            // READY_TO_FIRE while attacking without aiming/firing (e.g. pursuit)
            // maps to WSF_NONE so pursuing units do not hold the weapon pose.
            {
                use crate::game_logic::host_enum_table_residual::{
                    using_weapon_a_model_bit, using_weapon_b_model_bit, using_weapon_c_model_bit,
                };
                let a = using_weapon_a_model_bit();
                let b = using_weapon_b_model_bit();
                let c = using_weapon_c_model_bit();
                bits &= !(1u128 << a);
                bits &= !(1u128 << b);
                bits &= !(1u128 << c);
                let use_b = match self.active_weapon_slot {
                    WeaponSlotType::Primary => a,
                    WeaponSlotType::Secondary => b,
                    WeaponSlotType::Tertiary => c,
                };
                let infantry_moving =
                    matches!(self.object_type, PresentationObjectType::Infantry) && self.moving;
                let using_weapon = if infantry_moving {
                    false
                } else if self.fired_this_frame() || self.is_firing_weapon {
                    true
                } else if !self.attacking {
                    false
                } else {
                    match self.weapon_fire_status {
                        Some(
                            WeaponFireStatus::BetweenFiringShots
                            | WeaponFireStatus::ReloadingClip
                            | WeaponFireStatus::PreAttack,
                        ) => true,
                        Some(WeaponFireStatus::ReadyToFire) | None => self.is_aiming_weapon,
                        Some(WeaponFireStatus::OutOfAmmo) => false,
                    }
                };
                if using_weapon {
                    bits |= 1u128 << use_b;
                }
            }
        }
        bits
    }
}
