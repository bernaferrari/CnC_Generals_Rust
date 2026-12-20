use super::*;

// ---------------------------------------------------------------------------
// in_weapon_range_object helper (negation of out_of_weapon_range_object)
// Used by portable structure chase conditions in the attack state machine.
// C++ Reference: AIStates.cpp:1135 inWeaponRangeObject()
// ---------------------------------------------------------------------------

/// Returns true when the owner IS within weapon range of the goal object.
/// This is the logical inverse of `out_of_weapon_range_object_state`.
/// C++ Reference: AIStates.cpp:1135 inWeaponRangeObject()
pub(crate) fn in_weapon_range_object_state(base: &State) -> Result<bool, String> {
    let out_of_range = out_of_weapon_range_object_state(base)?;
    Ok(!out_of_range)
}

pub(crate) fn out_of_weapon_range_object_state(base: &State) -> Result<bool, String> {
    out_of_weapon_range_object_with_target(base, None)
}

pub(in super::super) fn out_of_weapon_range_object_with_target(
    base: &State,
    target: Option<&Object>,
) -> Result<bool, String> {
    let owner = base
        .get_machine_owner()
        .ok_or_else(|| "attack condition missing owner".to_string())?;
    let target_id = base
        .get_machine_goal_object_id()
        .ok_or_else(|| "attack condition missing target".to_string())?;
    let owner_guard = owner
        .read()
        .map_err(|_| "attack condition owner lock poisoned".to_string())?;
    let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
        return Ok(false);
    };
    if weapon.has_leech_range() {
        return Ok(false);
    }
    // The condition already holds the source Object. C++ passes that pointer
    // directly; resolving it through the registry would reacquire this guard.
    let in_range = if let Some(target) = target.filter(|target| target.get_id() == target_id) {
        weapon.is_within_attack_range_for_objects(&owner_guard, Some(target), None)
    } else {
        attack_range_for_borrowed_owner(weapon, &owner_guard, target_id)
    };
    Ok(!in_range)
}

pub(crate) fn out_of_weapon_range_position_state(base: &State) -> Result<bool, String> {
    let owner = base
        .get_machine_owner()
        .ok_or_else(|| "attack condition missing owner".to_string())?;
    let owner_guard = owner
        .read()
        .map_err(|_| "attack condition owner lock poisoned".to_string())?;
    let Some(pos) = base.get_machine_goal_position() else {
        return Ok(false);
    };
    let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
        return Ok(false);
    };
    Ok(!weapon.is_within_attack_range_for_objects(&owner_guard, None, Some(&pos)))
}

/// Resolve only the goal; the source is the Object already held by the state.
/// Self-target range uses the same borrow, preserving Object identity.
pub(super) fn attack_range_for_borrowed_owner(weapon: &Weapon, owner: &Object, target_id: ObjectID) -> bool {
    if target_id == owner.get_id() {
        return weapon.is_within_attack_range_for_objects(owner, Some(owner), None);
    }
    OBJECT_REGISTRY
        .with_object(target_id, |target| {
            weapon.is_within_attack_range_for_objects(owner, Some(target), None)
        })
        .unwrap_or(false)
}

pub(crate) fn want_to_squish_target_state(base: &State) -> Result<bool, String> {
    want_to_squish_target_with_target(base, None)
}

pub(in super::super) fn want_to_squish_target_with_target(
    base: &State,
    target: Option<&Object>,
) -> Result<bool, String> {
    // Wave 257: empty dual-world → Ok(false).
    if dual_world_registry_unavailable() {
        return Ok(false);
    }

    let owner = base
        .get_machine_owner()
        .ok_or_else(|| "attack condition missing owner".to_string())?;
    let target_id = base
        .get_machine_goal_object_id()
        .ok_or_else(|| "attack condition missing target".to_string())?;
    let owner_guard = owner
        .read()
        .map_err(|_| "attack condition owner lock poisoned".to_string())?;
    let target = AttackGoal::resolve(Some(target_id), target)
        .ok_or("attack condition missing target")?;
    let target = target.read("attack condition target lock poisoned")?;
    if target.get_contained_by().is_some() {
        return Ok(false);
    }

    let turret = owner_guard.ai_fire_which_turret;
    if turret == TurretType::Invalid {
        return Ok(false);
    }

    let is_computer = owner_guard
        .with_controlling_player(|player_guard| {
            player_guard.get_player_type() == PlayerType::Computer
        })
        .unwrap_or(false);
    if !is_computer {
        return Ok(false);
    }

    if owner_guard.get_crusher_level() == 0 {
        return Ok(false);
    }

    if !target.is_kind_of(KindOf::Infantry) {
        return Ok(false);
    }

    Ok(true)
}

pub(crate) fn cannot_possibly_attack_object_state(
    base: &State,
    user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    cannot_possibly_attack_object_with_target(base, user_data, None)
}

pub(in super::super) fn cannot_possibly_attack_object_with_target(
    base: &State,
    user_data: &StateTransitionUserData,
    target: Option<&Object>,
) -> Result<bool, String> {
    // Wave 257: empty dual-world → Ok(false).
    if dual_world_registry_unavailable() {
        return Ok(false);
    }

    let owner = base
        .get_machine_owner()
        .ok_or_else(|| "attack condition missing owner".to_string())?;
    let target_id = base
        .get_machine_goal_object_id()
        .ok_or_else(|| "attack condition missing target".to_string())?;
    let owner_guard = owner
        .read()
        .map_err(|_| "attack condition owner lock poisoned".to_string())?;
    let target = AttackGoal::resolve(Some(target_id), target)
        .ok_or("attack condition missing target")?;
    let target = target.read("attack condition target lock poisoned")?;
    if !owner_guard.is_able_to_attack() {
        return Ok(true);
    }

    let attack_type = user_data
        .data
        .as_ref()
        .and_then(|payload| payload.downcast_ref::<AttackContinuationData>())
        .map(|data| data.attack_type)
        .unwrap_or(AbleToAttackType::NewTarget);

    let cmd_source = owner_guard.ai_fire_last_command_source;

    let result = owner_guard.get_able_to_attack_specific_object_for_objects(
        attack_type,
        &target,
        cmd_source,
    );
    Ok(!matches!(
        result,
        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
    ))
}

pub(super) enum AttackGoal<'a> {
    Borrowed(&'a Object),
    Registered(Arc<RwLock<Object>>),
}

pub(super) enum AttackGoalRead<'a> {
    Borrowed(&'a Object),
    Registered(RwLockReadGuard<'a, Object>),
}

impl std::ops::Deref for AttackGoalRead<'_> {
    type Target = Object;

    fn deref(&self) -> &Object {
        match self {
            Self::Borrowed(actor) => actor,
            Self::Registered(actor) => actor,
        }
    }
}

impl<'a> AttackGoal<'a> {
    pub(super) fn resolve(id: Option<ObjectID>, borrowed: Option<&'a Object>) -> Option<Self> {
        let id = id?;
        if let Some(actor) = borrowed.filter(|actor| actor.get_id() == id) {
            return Some(Self::Borrowed(actor));
        }
        TheGameLogic::find_object_by_id(id)
            .or_else(|| OBJECT_REGISTRY.get_object(id))
            .map(Self::Registered)
    }

    pub(super) fn read(&self, error: &'static str) -> Result<AttackGoalRead<'_>, String> {
        match self {
            Self::Borrowed(actor) => Ok(AttackGoalRead::Borrowed(actor)),
            Self::Registered(actor) => actor
                .read()
                .map(AttackGoalRead::Registered)
                .map_err(|_| error.to_string()),
        }
    }
}

pub(crate) fn out_of_weapon_range_object_aim(
    state: &AIAttackAimAtTargetState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    out_of_weapon_range_object_state(state.base_state())
}

pub(crate) fn out_of_weapon_range_object_fire(
    state: &AIAttackFireWeaponState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    out_of_weapon_range_object_state(state.base_state())
}

pub(crate) fn out_of_weapon_range_position_aim(
    state: &AIAttackAimAtTargetState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    out_of_weapon_range_position_state(state.base_state())
}

pub(crate) fn out_of_weapon_range_position_fire(
    state: &AIAttackFireWeaponState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    out_of_weapon_range_position_state(state.base_state())
}

pub(crate) fn want_to_squish_target_aim(
    state: &AIAttackAimAtTargetState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    want_to_squish_target_state(state.base_state())
}

pub(crate) fn want_to_squish_target_fire(
    state: &AIAttackFireWeaponState,
    _user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    want_to_squish_target_state(state.base_state())
}

pub(crate) fn cannot_possibly_attack_object_aim(
    state: &AIAttackAimAtTargetState,
    user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    cannot_possibly_attack_object_state(state.base_state(), user_data)
}

pub(crate) fn cannot_possibly_attack_object_fire(
    state: &AIAttackFireWeaponState,
    user_data: &StateTransitionUserData,
) -> Result<bool, String> {
    cannot_possibly_attack_object_state(state.base_state(), user_data)
}

pub(crate) const ATTACK_MIN_RECOMPUTE_TIME: u32 = 10;

pub(crate) fn attack_view_blocked(
    source: &Object,
    victim: Option<&Object>,
    victim_pos: &Coord3D,
) -> bool {
    the_ai()
        .read()
        .ok()
        .and_then(|ai| {
            let pathfinder = ai.pathfinder()?;
            let guard = pathfinder.read().ok()?;
            Some(guard.is_attack_view_blocked_by_obstacle(
                source,
                source.get_position(),
                victim,
                victim_pos,
            ))
        })
        .unwrap_or(false)
}

pub(crate) fn attack_can_pursue(source: &Object, weapon: &Weapon, victim: &Object) -> bool {
    if victim.get_physics().is_none() {
        return false;
    }

    if source.ai_fire_which_turret == TurretType::Invalid {
        return false;
    }

    let ai_store = the_ai();
    let ai_crushes_infantry = ai_store
        .read()
        .ok()
        .map(|ai| ai.get_ai_data().ai_crushes_infantry)
        .unwrap_or(true);
    if ai_crushes_infantry {
        let is_computer = source
            .with_controlling_player(|player_guard| {
                player_guard.get_player_type() == PlayerType::Computer
            })
            .unwrap_or(false);
        if is_computer && source.get_crusher_level() > 0 && victim.is_kind_of(KindOf::Infantry) {
            return true;
        }
    }

    if weapon.is_too_close_for_objects(source, victim) {
        return false;
    }

    let our_max_speed = source.ai_fire_locomotor_speed;
    if our_max_speed <= 0.0 {
        return false;
    }

    let victim_speed = victim
        .get_physics()
        .and_then(|physics| {
            physics
                .access()
                .ok()
                .map(|guard| guard.get_forward_speed_2d_with_object(victim))
        })
        .unwrap_or(0.0);

    if victim_speed >= our_max_speed {
        return false;
    }
    if victim_speed < our_max_speed / 10.0 {
        return false;
    }

    let source_pos = source.get_position();
    let victim_pos = victim.get_position();
    let dx = victim_pos.x - source_pos.x;
    let dy = victim_pos.y - source_pos.y;
    let (victim_dir_x, victim_dir_y) = victim.get_unit_direction_vector_2d();
    if dx * victim_dir_x + dy * victim_dir_y < 0.0 {
        return false;
    }

    true
}
