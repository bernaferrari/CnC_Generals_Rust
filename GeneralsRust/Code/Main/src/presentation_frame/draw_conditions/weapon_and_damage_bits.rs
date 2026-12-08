use super::*;
impl DrawConditionFacts {
    pub(super) fn weapon_and_damage_bits(&self, mut bits: u128) -> u128 {
        // Weapon-set model bits are already synchronized from the complete
        // native condition bitset in the source model-condition bank. Preserve
        // that bank rather than reconstructing exclusive tiers or veterancy.
        {
            use crate::game_logic::host_enum_table_residual::{
                armed_model_bit, armorset_crateupgrade_one_model_bit,
                armorset_crateupgrade_two_model_bit, enemynear_model_bit,
            };
            let ac1 = armorset_crateupgrade_one_model_bit();
            let ac2 = armorset_crateupgrade_two_model_bit();
            let en_b = enemynear_model_bit();
            let arm_b = armed_model_bit();
            for b in [ac1, ac2, en_b, arm_b] {
                bits &= !(1u128 << b);
            }
            match self.armor_crate_upgrade {
                1 => bits |= 1u128 << ac1,
                2 => bits |= 1u128 << ac2,
                _ => {}
            }
            if self.enemy_near {
                bits |= 1u128 << en_b;
            }
            if self.armed {
                bits |= 1u128 << arm_b;
            }
        }
        {
            use crate::game_logic::host_enum_table_residual::{
                exploded_bouncing_model_bit, exploded_flailing_model_bit, jetafterburner_model_bit,
                splatted_model_bit,
            };
            let flail = 1u128 << exploded_flailing_model_bit();
            let bounce = 1u128 << exploded_bouncing_model_bit();
            let splat = 1u128 << splatted_model_bit();
            // SlowDeathBehavior.cpp:286,395–403 owns these flags through flail
            // and landing. Shockwave only supplies a pose when none is authored.
            if bits & (flail | bounce | splat) == 0
                && (self.shock_stun_frames > 0 || self.shock_was_airborne)
            {
                if self.shock_was_airborne && self.shock_allow_bounce && !self.shock_grounded_once {
                    bits |= bounce;
                } else if self.shock_was_airborne && !self.shock_grounded_once {
                    bits |= flail;
                } else if self.shock_grounded_once && self.destroyed {
                    bits |= splat;
                } else if self.shock_stun_frames > 0 {
                    bits |= flail;
                }
            }
            // Keep live JETAFTERBURNER from PauseBeforeTakeoff; crash still forces it.
            if self.jet_slow_death_active {
                bits |= 1u128 << jetafterburner_model_bit();
            }
        }
        // Wave 520: AnimationSteeringUpdate CENTER/LEFT/RIGHT turn model-condition residual.
        {
            use crate::game_logic::host_enum_table_residual::{
                center_to_left_model_bit, center_to_right_model_bit, left_to_center_model_bit,
                right_to_center_model_bit,
            };
            let ctl = center_to_left_model_bit();
            let ctr = center_to_right_model_bit();
            let ltc = left_to_center_model_bit();
            let rtc = right_to_center_model_bit();
            for b in [ctl, ctr, ltc, rtc] {
                bits &= !(1u128 << b);
            }
            match self.anim_steer_turn {
                SteeringAnimation::CenterToRight => bits |= 1u128 << ctr,
                SteeringAnimation::CenterToLeft => bits |= 1u128 << ctl,
                SteeringAnimation::LeftToCenter => bits |= 1u128 << ltc,
                SteeringAnimation::RightToCenter => bits |= 1u128 << rtc,
                SteeringAnimation::Invalid => {}
            }
        }

        // Wave 507: over-water residual bit.
        {
            use crate::game_logic::host_enum_table_residual::over_water_model_bit;
            let water_b = over_water_model_bit();
            if self.over_water {
                bits |= 1u128 << water_b;
            } else {
                bits &= !(1u128 << water_b);
            }
            // cnc-7nw: RIDER1..8 pass through untouched from the host object's
            // native model-condition bits. C++ never derives them from
            // occupancy: RiderChangeContain.cpp:199 sets the exact per-slot
            // authored `m_modelConditionFlagType` for the entering rider's
            // RiderN template slot, and RiderChangeContain.cpp:269 clears
            // exactly that slot's mask when it leaves (WeaponSet.h:74-81 maps
            // WEAPONSET_RIDER1..8 onto MODELCONDITION_RIDER1..8). Riders in
            // non-contiguous slots accumulate non-contiguous bits (slots 1+3
            // -> RIDER1+RIDER3), never RIDER1..n contiguously from occupant
            // count, and ordinary transports never raise RIDER bits at all.
        }
        // Wave 508: body-damage / disguised / stunned model-condition residual.
        {
            use crate::game_logic::host_enum_table_residual::{disguised_model_bit, stunned_model_bit};
            use generals_sim::object::BodyDamageType;
            use generals_sim::object::body::apply_body_damage_model_bits;
            let body = BodyDamageType::from_ordinal(self.body_damage_state);
            bits = apply_body_damage_model_bits(bits, body);
            let dis_b = disguised_model_bit();
            if self.disguised {
                bits |= 1u128 << dis_b;
            } else {
                bits &= !(1u128 << dis_b);
            }
            let stun_b = stunned_model_bit();
            use crate::game_logic::host_enum_table_residual::{
                post_collapse_model_bit, second_life_model_bit, special_damaged_model_bit,
                stunned_flailing_model_bit,
            };
            let flail_b = stunned_flailing_model_bit();
            let life_b = second_life_model_bit();
            let post_b = post_collapse_model_bit();
            let spec_b = special_damaged_model_bit();
            for b in [stun_b, flail_b, life_b, post_b, spec_b] {
                bits &= !(1u128 << b);
            }
            // C++ shockwave stun model conditions (Object.cpp:1834,
            // PhysicsUpdate.cpp:765-770, 671-682): applying the shock sets ONLY
            // STUNNED_FLAILING; the first ground contact while stunned swaps it
            // to STUNNED; settling clears it. EMP/paralyzed/hacked/underpowered
            // disables never stamp STUNNED — their look is tint + lightning icon.
            if self.shock_stun_frames > 0 {
                if self.shock_grounded_once {
                    bits |= 1u128 << stun_b;
                } else {
                    bits |= 1u128 << flail_b;
                }
            }
            if self.second_life {
                bits |= 1u128 << life_b;
            }
            // A real StructureTopple update sets POST_COLLAPSE only in its
            // completion phase and clears RUBBLE while Body remains dead.
            if self.structure_topple_matrix.is_some() {
                if self.model_condition_bits & (1u128 << post_b) != 0 {
                    bits |= 1u128 << post_b;
                    bits &=
                        !(1u128 << crate::game_logic::host_enum_table_residual::rubble_model_bit());
                }
            } else if self.is_structure
                && self.destroyed
                && self.body_damage_state >= BodyDamageType::Rubble.ordinal()
            {
                bits |= 1u128 << post_b;
            }
            // Special damaged: really-damaged structures still standing.
            if self.is_structure && body == BodyDamageType::ReallyDamaged && !self.destroyed {
                bits |= 1u128 << spec_b;
            }
        }
        bits
    }
}
