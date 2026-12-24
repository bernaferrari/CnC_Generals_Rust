use super::*;
impl DrawConditionFacts {
    pub(super) fn weapon_and_damage_bits(&self, mut bits: u128) -> u128 {
        // Weapon-set model bits are already synchronized from the complete
        // native condition bitset in the source model-condition bank. Preserve
        // that bank rather than reconstructing exclusive tiers or veterancy.
        {
            use crate::game_logic::host_enum_table_residual::{
                armorset_crateupgrade_one_model_bit, armorset_crateupgrade_two_model_bit,
                enemynear_model_bit,
            };
            let ac1 = armorset_crateupgrade_one_model_bit();
            let ac2 = armorset_crateupgrade_two_model_bit();
            let en_b = enemynear_model_bit();
            for b in [ac1, ac2, en_b] {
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
            // C++ MODELCONDITION_ARMED (ModelState.h:163) has no automatic
            // producer anywhere in GeneralsMD/Code; do not synthesize it from
            // armed-rider transports.
            let _ = self.armed;
        }
        // SlowDeathBehavior.cpp:286,395–403 and PhysicsUpdate.cpp:865–866
        // own EXPLODED_FLAILING, EXPLODED_BOUNCING and SPLATTED. Keep those
        // bits from the object. Airborne motion or permission to bounce alone
        // cannot select a death animation. Shock uses STUNNED_* below.
        if self.jet_slow_death_active {
            bits |= 1u128 << crate::game_logic::host_enum_table_residual::jetafterburner_model_bit();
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
            // C++ ActiveBody.cpp:1219: a building that is still going up is
            // short of health, not damaged.
            let body = if self.under_construction && !self.destroyed {
                BodyDamageType::Pristine
            } else {
                BodyDamageType::from_ordinal(self.body_damage_state)
            };
            bits = apply_body_damage_model_bits(bits, body);
            let dis_b = disguised_model_bit();
            if self.disguised {
                bits |= 1u128 << dis_b;
            } else {
                bits &= !(1u128 << dis_b);
            }
            let stun_b = stunned_model_bit();
            use crate::game_logic::host_enum_table_residual::{
                post_collapse_model_bit, second_life_model_bit, stunned_flailing_model_bit,
            };
            let flail_b = stunned_flailing_model_bit();
            let life_b = second_life_model_bit();
            let post_b = post_collapse_model_bit();
            // C++ HelicopterSlowDeathUpdate.cpp:444 is the sole producer of
            // SPECIAL_DAMAGED; preserve it from model_condition_bits and never
            // fabricate it for really-damaged structures.
            for b in [stun_b, flail_b, life_b, post_b] {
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
            // StructureTopple and StructureCollapse completion are the only
            // object-bank POST_COLLAPSE producers; both clear RUBBLE while
            // Body remains dead. The body-state derivation above re-stamps
            // RUBBLE from hit points, so completion must override it here.
            if self.model_condition_bits & (1u128 << post_b) != 0 {
                bits |= 1u128 << post_b;
                bits &=
                    !(1u128 << crate::game_logic::host_enum_table_residual::rubble_model_bit());
            } else if self.is_structure
                && self.destroyed
                && self.body_damage_state >= BodyDamageType::Rubble.ordinal()
            {
                bits |= 1u128 << post_b;
            }
        }
        bits
    }
}
