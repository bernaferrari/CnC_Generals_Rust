//! C++ WeaponTemplate field dispatch and token conversion.
use super::*;
use crate::common::ini::{INI, parse_decimal_integer_prefix};

impl WeaponTemplate {
    pub(super) fn apply_field(&mut self, base_key: &str, value: &str) -> WeaponResult<()> {
        match base_key {
            "DamageType" => {
                self.damage_type_index = scan_index(value, DAMAGE_TYPE_NAMES, "DamageType")?;
            }
            "DamageStatusType" => {
                self.damage_status_type =
                    scan_index(value, OBJECT_STATUS_NAMES, "DamageStatusType")?;
            }
            "DeathType" => {
                self.death_type_index = scan_index(value, DEATH_TYPE_NAMES, "DeathType")?;
            }
            "PrimaryDamage" => {
                self.primary_damage = parse_f32_field(base_key, value)?;
            }
            "SecondaryDamage" => {
                self.secondary_damage = parse_f32_field(base_key, value)?;
            }
            "PrimaryDamageRadius" => {
                self.damage_radius = parse_f32_field(base_key, value)?;
            }
            "AttackRange" => {
                self.range = parse_f32_field(base_key, value)?;
            }
            "MinimumAttackRange" => {
                self.min_range = parse_f32_field(base_key, value)?;
            }
            "WeaponSpeed" => {
                // C++ Weapon.cpp:163 `INI::parseVelocityReal` stores dist/frame
                // (`ConvertVelocityInSecsToFrames`, multiply by rounded 1/30). The ctor
                // default 999999 is already in that unit and is not scaled.
                let token = value.split_whitespace().next().unwrap_or(value);
                self.projectile_speed = INI::parse_velocity_real(token).map_err(|_| {
                    WeaponError::ParseError(format!(
                        "Invalid {} value '{}': expected distance per second",
                        base_key, value
                    ))
                })?;
            }
            "AcceptableAimDelta" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.acceptable_aim_delta = INI::parse_angle_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid AcceptableAimDelta '{}'", value))
                })?;
            }
            "AntiAirborneVehicle"
            | "AntiGround"
            | "AntiProjectile"
            | "AntiSmallMissile"
            | "AntiMine"
            | "AntiAirborneInfantry"
            | "AntiBallisticMissile"
            | "AntiParachute" => {
                apply_anti_mask_bit(&mut self.anti_mask, base_key, value)?;
            }
            "MinWeaponSpeed" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.min_weapon_speed = INI::parse_velocity_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid MinWeaponSpeed '{}'", value))
                })?;
            }
            "ScaleWeaponSpeed" => {
                self.scale_weapon_speed = parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "WeaponRecoil" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.weapon_recoil = INI::parse_angle_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid WeaponRecoil '{}'", value))
                })?;
            }
            "MinTargetPitch" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.min_target_pitch = INI::parse_angle_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid MinTargetPitch '{}'", value))
                })?;
            }
            "MaxTargetPitch" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.max_target_pitch = INI::parse_angle_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid MaxTargetPitch '{}'", value))
                })?;
            }
            "RadiusDamageAngle" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.radius_damage_angle = INI::parse_angle_real(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid RadiusDamageAngle '{}'", value))
                })?;
            }
            "FireSoundLoopTime" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.fire_sound_loop_time =
                    INI::parse_duration_unsigned_int(token).map_err(|_| {
                        WeaponError::ParseError(format!("Invalid FireSoundLoopTime '{}'", value))
                    })?;
            }
            "ContinuousFireCoast" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.continuous_fire_coast =
                    INI::parse_duration_unsigned_int(token).map_err(|_| {
                        WeaponError::ParseError(format!("Invalid ContinuousFireCoast '{}'", value))
                    })?;
            }
            "AutoReloadWhenIdle" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.auto_reload_when_idle =
                    INI::parse_duration_unsigned_int(token).map_err(|_| {
                        WeaponError::ParseError(format!("Invalid AutoReloadWhenIdle '{}'", value))
                    })?;
            }
            "ClipReloadTime" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.clip_reload_time = INI::parse_duration_unsigned_int(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid ClipReloadTime '{}'", value))
                })?;
            }
            "FireFX" => {
                let name = fx_list_name(value)?;
                for slot in &mut self.fire_fx {
                    *slot = Some(name.clone());
                }
            }
            "ProjectileDetonationFX" => {
                let name = fx_list_name(value)?;
                for slot in &mut self.projectile_detonate_fx {
                    *slot = Some(name.clone());
                }
            }
            "VeterancyFireFX" => {
                let (level, name) = vet_fx_list(value)?;
                self.fire_fx[level] = Some(name);
            }
            "VeterancyProjectileDetonationFX" => {
                let (level, name) = vet_fx_list(value)?;
                self.projectile_detonate_fx[level] = Some(name);
            }
            "FireOCL" => fill_all_names(&mut self.fire_ocl, value)?,
            "ProjectileDetonationOCL" => fill_all_names(&mut self.projectile_detonate_ocl, value)?,
            "ProjectileExhaust" => fill_all_names(&mut self.projectile_exhaust, value)?,
            "VeterancyFireOCL" => {
                let (level, name) = vet_fx_list(value)?;
                self.fire_ocl[level] = Some(name);
            }
            "VeterancyProjectileDetonationOCL" => {
                let (level, name) = vet_fx_list(value)?;
                self.projectile_detonate_ocl[level] = Some(name);
            }
            "VeterancyProjectileExhaust" => {
                let (level, name) = vet_fx_list(value)?;
                self.projectile_exhaust[level] = Some(name);
            }
            "ClipSize" => {
                self.clip_size = parse_i32_field(base_key, value)?;
            }
            "ContinuousFireOne" => {
                self.continuous_fire_one = parse_i32_field(base_key, value)?;
            }
            "ContinuousFireTwo" => {
                self.continuous_fire_two = parse_i32_field(base_key, value)?;
            }
            "ShotsPerBarrel" => {
                self.shots_per_barrel = parse_i32_field(base_key, value)?;
            }
            "HistoricBonusTime" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.historic_bonus_time =
                    INI::parse_duration_unsigned_int(token).map_err(|_| {
                        WeaponError::ParseError(format!("Invalid HistoricBonusTime '{}'", value))
                    })?;
            }
            "HistoricBonusRadius" => {
                self.historic_bonus_radius = parse_f32_field(base_key, value)?;
            }
            "HistoricBonusCount" => {
                self.historic_bonus_count = parse_i32_field(base_key, value)?;
            }
            "PreAttackDelay" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.pre_attack_delay = INI::parse_duration_unsigned_int(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid PreAttackDelay '{}'", value))
                })?;
            }
            "ContinueAttackRange" => {
                self.continue_attack_range = parse_f32_field(base_key, value)?;
            }
            "SuspendFXDelay" => {
                let token = value.split_whitespace().next().unwrap_or(value);
                self.suspend_fx_delay = INI::parse_duration_unsigned_int(token).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid SuspendFXDelay '{}'", value))
                })?;
            }
            "DelayBetweenShots" => {
                let (min_delay, max_delay) = parse_shot_delay(value)?;
                self.min_delay_between_shots = min_delay;
                self.max_delay_between_shots = max_delay;
            }
            "DamageDealtAtSelfPosition" => {
                self.damage_dealt_at_self_position =
                    parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "LeechRangeWeapon" => {
                self.leech_range_weapon = parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "PlayFXWhenStealthed" => {
                self.play_fx_when_stealthed = parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "MissileCallsOnDie" => {
                self.die_on_detonate = parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "CapableOfFollowingWaypoints" => {
                self.capable_of_following_waypoints =
                    parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "ShowsAmmoPips" => {
                self.shows_ammo_pips = parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "AllowAttackGarrisonedBldgs" => {
                self.allow_attack_garrisoned_bldgs =
                    parse_bool(value).map_err(WeaponError::ParseError)?;
            }
            "AutoReloadsClip" => {
                self.reload_type =
                    scan_index(value, &["YES", "NO", "RETURN_TO_BASE"], "AutoReloadsClip")?;
            }
            "RadiusDamageAffects" => {
                self.affects_mask = parse_bit_string(
                    value,
                    &[
                        "SELF",
                        "ALLIES",
                        "ENEMIES",
                        "NEUTRALS",
                        "SUICIDE",
                        "NOT_SIMILAR",
                        "NOT_AIRBORNE",
                    ],
                    self.affects_mask,
                    "RadiusDamageAffects",
                )?;
            }
            "ProjectileCollidesWith" => {
                self.collide_mask = parse_bit_string(
                    value,
                    &[
                        "ALLIES",
                        "ENEMIES",
                        "STRUCTURES",
                        "SHRUBBERY",
                        "PROJECTILES",
                        "WALLS",
                        "SMALL_MISSILES",
                        "BALLISTIC_MISSILES",
                        "CONTROLLED_STRUCTURES",
                    ],
                    self.collide_mask,
                    "ProjectileCollidesWith",
                )?;
            }
            "PreAttackType" => {
                self.prefire_type = scan_index(
                    value,
                    &["PER_SHOT", "PER_ATTACK", "PER_CLIP"],
                    "PreAttackType",
                )?;
            }
            "ShockWaveAmount" => {
                self.shockwave_amount = parse_f32_field(base_key, value)?;
            }
            "ShockWaveRadius" => {
                self.shockwave_radius = parse_f32_field(base_key, value)?;
            }
            "ShockWaveTaperOff" => {
                self.shockwave_taper_off = parse_f32_field(base_key, value)?;
            }
            "ProjectileStreamName" => {
                self.projectile_stream_name =
                    value.split_whitespace().next().unwrap_or("").to_string();
            }
            "LaserName" => {
                self.laser_name = value.split_whitespace().next().unwrap_or("").to_string();
            }
            "LaserBoneName" => {
                self.laser_bone_name = value.split_whitespace().next().unwrap_or("").to_string();
            }
            "HistoricBonusWeapon" => {
                let name = value.split_whitespace().next().unwrap_or("");
                if name.is_empty() {
                    return Err(WeaponError::ParseError(
                        "Invalid HistoricBonusWeapon: missing token".to_string(),
                    ));
                }
                self.historic_bonus_weapon = Some(name.to_string());
            }
            "SecondaryDamageRadius" => {
                self.secondary_damage_radius = parse_f32_field(base_key, value)?;
            }
            "RequestAssistRange" => {
                self.request_assist_range = parse_f32_field(base_key, value)?;
            }
            "ScatterRadius" => {
                self.scatter_radius = parse_f32_field(base_key, value)?;
            }
            "ScatterTargetScalar" => {
                self.scatter_target_scalar = parse_f32_field(base_key, value)?;
            }
            "ScatterRadiusVsInfantry" => {
                self.infantry_inaccuracy_dist = parse_f32_field(base_key, value)?;
            }
            "ProjectileObject" => {
                // Weapon.cpp:170,1706. The post-parse None sentinel clears
                // the inherited projectile on a map override.
                let name = value.split_whitespace().next().unwrap_or_default();
                self.effects.projectile_object = if name.eq_ignore_ascii_case("None") {
                    AsciiString::from("")
                } else {
                    AsciiString::from(name)
                };
            }
            "FireSound" => {
                self.effects.sound_effect = AsciiString::from(value);
            }
            "WeaponBonus" => {
                let mut tokens = value.split_whitespace();
                let condition = tokens.next().unwrap_or("");
                let field = tokens.next().unwrap_or("");
                let percent = tokens.next().unwrap_or("");
                let condition = if condition.eq_ignore_ascii_case("DEMORALIZED") {
                    "DEMORALIZED_OBSOLETE"
                } else {
                    condition
                };
                let condition = scan_index(condition, WEAPON_BONUS_CONDITIONS, "WeaponBonus")?;
                let field = scan_index(field, WEAPON_BONUS_FIELDS, "WeaponBonus")?;
                let percent = INI::parse_percent_to_real(percent).map_err(|_| {
                    WeaponError::ParseError(format!("Invalid WeaponBonus percent '{}'", value))
                })?;
                self.weapon_bonus[condition as usize][field as usize] = percent;
            }
            "ScatterTarget" => {
                self.scatter_targets.push(parse_scatter_coord(value)?);
            }
            _ => {
                if is_cpp_weapon_template_field(base_key) {
                    validate_unmodeled_cpp_weapon_field(base_key, value)?;
                    self.properties
                        .insert(base_key.to_string(), value.to_owned());
                } else {
                    return Err(WeaponError::ParseError(format!(
                        "Unknown weapon field '{}'",
                        base_key
                    )));
                }
            }
        }
        Ok(())
    }
}

fn scan_index(value: &str, names: &[&str], field: &str) -> WeaponResult<i32> {
    let token = value.split_whitespace().next().unwrap_or(value);
    let upper = token.to_ascii_uppercase();
    for (index, name) in names.iter().enumerate() {
        if upper == *name {
            return Ok(index as i32);
        }
    }
    Err(WeaponError::ParseError(format!(
        "Invalid {} value '{}'",
        field, token
    )))
}

/// C++ INI::scanInt uses sscanf("%d"), including its decimal-prefix rule.
pub(super) fn shot_delay_msecs(token: &str) -> WeaponResult<i32> {
    parse_decimal_integer_prefix(token).ok_or_else(|| {
        let token = token.trim_start_matches(|c: char| c.is_ascii_whitespace());
        WeaponError::ParseError(format!("Invalid DelayBetweenShots '{token}'"))
    })
}

fn delay_frames(token: &str) -> WeaponResult<i32> {
    let msecs = shot_delay_msecs(token)?;
    Ok(INI::convert_duration_msecs_to_frames(msecs as f32).ceil() as i32)
}

pub(super) fn parse_shot_delay(value: &str) -> WeaponResult<(i32, i32)> {
    let tokens: Vec<&str> = value
        .split(|c: char| c.is_whitespace() || c == ':')
        .filter(|token| !token.is_empty())
        .collect();
    let Some(first) = tokens.first().copied() else {
        return Err(WeaponError::ParseError(
            "Invalid DelayBetweenShots: missing token".to_string(),
        ));
    };
    if first.eq_ignore_ascii_case("Min") {
        let Some(min_token) = tokens.get(1) else {
            return Err(WeaponError::ParseError(
                "Invalid DelayBetweenShots: missing Min".to_string(),
            ));
        };
        let min_delay = delay_frames(min_token)?;
        if tokens
            .get(2)
            .is_some_and(|token| token.eq_ignore_ascii_case("Max"))
        {
            let Some(max_token) = tokens.get(3) else {
                return Err(WeaponError::ParseError(
                    "Invalid DelayBetweenShots: missing Max".to_string(),
                ));
            };
            Ok((min_delay, delay_frames(max_token)?))
        } else {
            Ok((min_delay, min_delay))
        }
    } else {
        let frames = delay_frames(first)?;
        Ok((frames, frames))
    }
}

const WEAPON_BONUS_CONDITIONS: &[&str] = &[
    "GARRISONED",
    "HORDE",
    "CONTINUOUS_FIRE_MEAN",
    "CONTINUOUS_FIRE_FAST",
    "NATIONALISM",
    "PLAYER_UPGRADE",
    "DRONE_SPOTTING",
    "DEMORALIZED_OBSOLETE",
    "ENTHUSIASTIC",
    "VETERAN",
    "ELITE",
    "HERO",
    "BATTLEPLAN_BOMBARDMENT",
    "BATTLEPLAN_HOLDTHELINE",
    "BATTLEPLAN_SEARCHANDDESTROY",
    "SUBLIMINAL",
    "SOLO_HUMAN_EASY",
    "SOLO_HUMAN_NORMAL",
    "SOLO_HUMAN_HARD",
    "SOLO_AI_EASY",
    "SOLO_AI_NORMAL",
    "SOLO_AI_HARD",
    "TARGET_FAERIE_FIRE",
    "FANATICISM",
    "FRENZY_ONE",
    "FRENZY_TWO",
    "FRENZY_THREE",
];
const WEAPON_BONUS_FIELDS: &[&str] = &["DAMAGE", "RADIUS", "RANGE", "RATE_OF_FIRE", "PRE_ATTACK"];

pub(super) fn parse_scatter_coord(value: &str) -> WeaponResult<(f32, f32)> {
    // Weapon.cpp338–348 delegates to INI::parseCoord2D. Its getNextSubToken
    // uses m_sepsColon (" \n\r\t=:") for both the label and its number,
    // so retail "X: 0.000 Y: 0.133" and compact "X:0 Y:0" are equivalent.
    let mut tokens = value
        .split([' ', '\n', '\r', '\t', '=', ':'])
        .filter(|token| !token.is_empty());
    let mut coordinate = |label: &str| -> WeaponResult<f32> {
        if !tokens
            .next()
            .is_some_and(|token| token.eq_ignore_ascii_case(label))
        {
            return Err(WeaponError::ParseError(format!(
                "Invalid ScatterTarget '{}': expected {}",
                value, label,
            )));
        }
        tokens
            .next()
            .and_then(|token| token.parse::<f32>().ok())
            .ok_or_else(|| WeaponError::ParseError(format!("Invalid ScatterTarget '{}'", value)))
    };
    Ok((coordinate("X")?, coordinate("Y")?))
}

const DAMAGE_TYPE_NAMES: &[&str] = &[
    "EXPLOSION",
    "CRUSH",
    "ARMOR_PIERCING",
    "SMALL_ARMS",
    "GATTLING",
    "RADIATION",
    "FLAME",
    "LASER",
    "SNIPER",
    "POISON",
    "HEALING",
    "UNRESISTABLE",
    "WATER",
    "DEPLOY",
    "SURRENDER",
    "HACK",
    "KILL_PILOT",
    "PENALTY",
    "FALLING",
    "MELEE",
    "DISARM",
    "HAZARD_CLEANUP",
    "PARTICLE_BEAM",
    "TOPPLING",
    "INFANTRY_MISSILE",
    "AURORA_BOMB",
    "LAND_MINE",
    "JET_MISSILES",
    "STEALTHJET_MISSILES",
    "MOLOTOV_COCKTAIL",
    "COMANCHE_VULCAN",
    "SUBDUAL_MISSILE",
    "SUBDUAL_VEHICLE",
    "SUBDUAL_BUILDING",
    "SUBDUAL_UNRESISTABLE",
    "MICROWAVE",
    "KILL_GARRISONED",
    "STATUS",
];
const DEATH_TYPE_NAMES: &[&str] = &[
    "NORMAL",
    "NONE",
    "CRUSHED",
    "BURNED",
    "EXPLODED",
    "POISONED",
    "TOPPLED",
    "FLOODED",
    "SUICIDED",
    "LASERED",
    "DETONATED",
    "SPLATTED",
    "POISONED_BETA",
    "EXTRA_2",
    "EXTRA_3",
    "EXTRA_4",
    "EXTRA_5",
    "EXTRA_6",
    "EXTRA_7",
    "EXTRA_8",
    "POISONED_GAMMA",
];
const OBJECT_STATUS_NAMES: &[&str] = &[
    "NONE",
    "DESTROYED",
    "CAN_ATTACK",
    "UNDER_CONSTRUCTION",
    "UNSELECTABLE",
    "NO_COLLISIONS",
    "NO_ATTACK",
    "AIRBORNE_TARGET",
    "PARACHUTING",
    "REPULSOR",
    "HIJACKED",
    "AFLAME",
    "BURNED",
    "WET",
    "IS_FIRING_WEAPON",
    "IS_BRAKING",
    "STEALTHED",
    "DETECTED",
    "CAN_STEALTH",
    "SOLD",
    "UNDERGOING_REPAIR",
    "RECONSTRUCTING",
    "MASKED",
    "IS_ATTACKING",
    "USING_ABILITY",
    "IS_AIMING_WEAPON",
    "NO_ATTACK_FROM_AI",
    "IGNORING_STEALTH",
    "IS_CARBOMB",
    "DECK_HEIGHT_OFFSET",
    "STATUS_RIDER1",
    "STATUS_RIDER2",
    "STATUS_RIDER3",
    "STATUS_RIDER4",
    "STATUS_RIDER5",
    "STATUS_RIDER6",
    "STATUS_RIDER7",
    "STATUS_RIDER8",
    "FAERIE_FIRE",
    "KILLING_SELF",
    "REASSIGN_PARKING",
    "BOOBY_TRAPPED",
    "IMMOBILE",
    "DISGUISED",
    "DEPLOYED",
];

fn parse_bit_string(value: &str, names: &[&str], mut bits: u32, field: &str) -> WeaponResult<u32> {
    let mut found_normal = false;
    let mut found_add_or_sub = false;
    for token in value.split_whitespace() {
        if token.eq_ignore_ascii_case("NONE") {
            if found_normal || found_add_or_sub {
                return Err(WeaponError::ParseError(format!(
                    "Invalid {} value: mixed NONE",
                    field
                )));
            }
            return Ok(0);
        }
        let (op, name) = if let Some(rest) = token.strip_prefix('+') {
            if found_normal {
                return Err(WeaponError::ParseError(format!(
                    "Invalid {} value: mixed +/-",
                    field
                )));
            }
            found_add_or_sub = true;
            (1i32, rest)
        } else if let Some(rest) = token.strip_prefix('-') {
            if found_normal {
                return Err(WeaponError::ParseError(format!(
                    "Invalid {} value: mixed +/-",
                    field
                )));
            }
            found_add_or_sub = true;
            (-1, rest)
        } else {
            if found_add_or_sub {
                return Err(WeaponError::ParseError(format!(
                    "Invalid {} value: mixed +/-",
                    field
                )));
            }
            if !found_normal {
                bits = 0;
                found_normal = true;
            }
            (1, token)
        };
        let upper = name.to_ascii_uppercase();
        let Some(index) = names.iter().position(|candidate| *candidate == upper) else {
            return Err(WeaponError::ParseError(format!(
                "Invalid {} value '{}'",
                field, token
            )));
        };
        let bit = 1u32 << index;
        if op < 0 {
            bits &= !bit;
        } else {
            bits |= bit;
        }
    }
    Ok(bits)
}

/// C++ `INI::scanReal` (INI.cpp:1577) is `sscanf(token, "%f")`: it accepts the
/// longest decimal floating prefix and only rejects a token with no digits.
pub(super) fn parse_f32_field(field_name: &str, value: &str) -> WeaponResult<f32> {
    let token = value.split_whitespace().next().unwrap_or(value);
    token
        .parse::<f32>()
        .ok()
        .or_else(|| scan_real_decimal_prefix(token))
        .ok_or_else(|| WeaponError::ParseError(format!("Invalid {} value '{}'", field_name, value)))
}

fn scan_real_decimal_prefix(token: &str) -> Option<f32> {
    let bytes = token.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let int_end = digits(end);
    let mut mantissa_digits = int_end - end;
    end = int_end;
    if bytes.get(end) == Some(&b'.') {
        let frac_end = digits(end + 1);
        mantissa_digits += frac_end - end - 1;
        end = frac_end;
    }
    if mantissa_digits == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exp_end = digits(end + 1 + sign);
        if exp_end > end + 1 + sign {
            end = exp_end;
        }
    }
    token[..end].parse::<f32>().ok()
}

fn parse_u32_field(field_name: &str, value: &str) -> WeaponResult<u32> {
    let token = value.split_whitespace().next().unwrap_or(value);
    token.parse::<u32>().map_err(|e| {
        WeaponError::ParseError(format!("Invalid {} value '{}': {}", field_name, value, e))
    })
}

fn parse_i32_field(field_name: &str, value: &str) -> WeaponResult<i32> {
    let token = value.split_whitespace().next().unwrap_or(value);
    token.parse::<i32>().map_err(|e| {
        WeaponError::ParseError(format!("Invalid {} value '{}': {}", field_name, value, e))
    })
}

fn validate_unmodeled_cpp_weapon_field(field_name: &str, value: &str) -> WeaponResult<()> {
    if value.trim().is_empty() {
        return Err(WeaponError::ParseError(format!(
            "Invalid {} value: missing token",
            field_name
        )));
    }
    Ok(())
}

fn apply_anti_mask_bit(mask: &mut u32, field: &str, value: &str) -> WeaponResult<()> {
    let bit = match field {
        "AntiAirborneVehicle" => 0x01,
        "AntiGround" => 0x02,
        "AntiProjectile" => 0x04,
        "AntiSmallMissile" => 0x08,
        "AntiMine" => 0x10,
        "AntiAirborneInfantry" => 0x20,
        "AntiBallisticMissile" => 0x40,
        "AntiParachute" => 0x80,
        _ => {
            return Err(WeaponError::ParseError(format!(
                "Unknown anti mask '{}'",
                field
            )));
        }
    };
    let token = value.split_whitespace().next().unwrap_or(value);
    match token {
        "Yes" | "yes" | "YES" => *mask |= bit,
        "No" | "no" | "NO" => *mask &= !bit,
        _ => {
            return Err(WeaponError::ParseError(format!(
                "Invalid {} value '{}': expected Yes or No",
                field, value
            )));
        }
    }
    Ok(())
}

fn fx_list_name(value: &str) -> WeaponResult<String> {
    let name = value.split_whitespace().next().unwrap_or("").to_string();
    if name.is_empty() {
        return Err(WeaponError::ParseError(
            "Invalid FX list: missing token".to_string(),
        ));
    }
    Ok(name)
}

fn fill_all_names(slots: &mut [Option<String>; 4], value: &str) -> WeaponResult<()> {
    let name = fx_list_name(value)?;
    for slot in slots {
        *slot = Some(name.clone());
    }
    Ok(())
}

fn vet_fx_list(value: &str) -> WeaponResult<(usize, String)> {
    let mut tokens = value.split_whitespace();
    let level = tokens.next().unwrap_or("");
    let name = tokens.next().unwrap_or("").to_string();
    let index = match level.to_ascii_uppercase().as_str() {
        "REGULAR" => 0,
        "VETERAN" => 1,
        "ELITE" => 2,
        "HEROIC" => 3,
        _ => {
            return Err(WeaponError::ParseError(format!(
                "Invalid veterancy '{}'",
                level
            )));
        }
    };
    if name.is_empty() {
        return Err(WeaponError::ParseError(
            "Invalid veterancy FX list: missing name".to_string(),
        ));
    }
    Ok((index, name))
}
