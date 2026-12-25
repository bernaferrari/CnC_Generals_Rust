//! C++ AttackStateMachine synchronous aim operations.

use super::*;

pub(in super::super) fn fire_enter(
    state: &mut AIAttackFireWeaponState,
    ai: &mut dyn AiStateRuntime,
) -> Result<StateReturnType, String> {
    if ai.get_mood_matrix_action_adjustment(MoodMatrixAction::Attack)
        & mood_matrix_adjustment::ACTION_OK
        == 0
    {
        return Ok(StateReturnType::Failure);
    }
    let owner = owner(&state.base, ai)?;
    let target = victim(&state.base, ai)?;
    let target_id = target
        .as_ref()
        .map(|target| {
            target
                .read()
                .map(|target| target.get_id())
                .map_err(|_| "attack fire victim poisoned")
        })
        .transpose()?;
    let mut source = owner.write().map_err(|_| "attack fire owner poisoned")?;
    if let Some(id) = target_id {
        if let Some(team) = source.get_team() {
            let mut team = team.write().map_err(|_| "attack fire team poisoned")?;
            seed_team_target_if_attack_common(&mut team, id);
        }
    }
    source.set_status(
        ObjectStatusMaskType::from_status(ObjectStatusTypes::IsFiringWeapon),
        true,
    );
    ai.world_mut()
        .ok_or("attack fire world missing")?
        .pre_fire_current_weapon(&mut source, target_id)?;
    Ok(StateReturnType::Continue)
}

pub(in super::super) fn fire_exit(
    state: &mut AIAttackFireWeaponState,
    _: StateExitType,
    ai: &mut dyn AiStateRuntime,
) -> Result<(), String> {
    let owner = owner(&state.base, ai)?;
    let mut source = owner.write().map_err(|_| "attack fire owner poisoned")?;
    // AIStates.cpp:5297-5311: flags are cleared before the weapon status test.
    source.clear_status(ObjectStatusMaskType::from_status(
        ObjectStatusTypes::IsFiringWeapon,
    ));
    source.clear_status(ObjectStatusMaskType::from_status(
        ObjectStatusTypes::IgnoringStealth,
    ));
    let frame = ai.world().ok_or("attack fire world missing")?.frame();
    if let Some(weapon) = source.weapon_set.get_current_weapon_mut() {
        if weapon.observe_status_at(frame) == WeaponStatus::PreAttack {
            source.cancel_pre_attack_for_current_weapon();
        }
    }
    Ok(())
}
