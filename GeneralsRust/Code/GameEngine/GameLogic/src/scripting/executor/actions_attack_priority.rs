//! Attack-priority sets, object lists, unmanned cleanup, and related world flags
//!
//! Split from `scripting/executor.rs` for module-size parity.
//! Observable script behavior is unchanged.

use super::*;

impl ScriptActionDispatcher<'_> {
    // ============================================================================
    // ATTACK PRIORITY ACTION IMPLEMENTATIONS
    // ============================================================================

    pub(crate) fn do_set_stopping_distance(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let team_name = self.resolve_team_name_token(&self.get_string_param(action, 0)?);
        let distance = self.get_real_param(action, 1)?;
        log::debug!(
            "Setting team '{}' stopping distance to {}",
            team_name,
            distance
        );
        if distance < 0.5 {
            return Ok(ScriptActionResult::Success);
        }

        let Some(team_arc) = self.get_team_by_name(&team_name).ok() else {
            return Ok(ScriptActionResult::Success);
        };
        let members = team_arc
            .read()
            .ok()
            .map(|team| team.get_members().to_vec())
            .unwrap_or_default();

        for member_id in members {
            let Some(member_obj) = TheGameLogic::find_object_by_id(member_id) else {
                continue;
            };
            let ai_arc = member_obj
                .read()
                .ok()
                .and_then(|obj| obj.get_ai_update_interface());
            let Some(ai_arc) = ai_arc else {
                return Ok(ScriptActionResult::Success);
            };
            let Ok(mut ai_guard) = ai_arc.lock() else {
                return Ok(ScriptActionResult::Success);
            };
            let mut has_loco = false;
            ai_guard.with_cur_locomotor_mut(&mut |loco| {
                has_loco = true;
                loco.set_close_enough_dist(distance);
            });
            if !has_loco {
                return Ok(ScriptActionResult::Success);
            }
        }

        Ok(ScriptActionResult::Success)
    }

    // ============================================================================
    // OBJECT LIST ACTION IMPLEMENTATIONS
    // ============================================================================

    pub(crate) fn do_object_list_add_object_type(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let list_name = self.get_string_param(action, 0)?;
        let object_type = self.get_string_param(action, 1)?;
        let engine = self.context.borrowed_engine();
        let list_key = list_name.to_string();
        let mut list = engine
            .get_object_types(&list_key)
            .unwrap_or_else(|| ObjectTypes::with_list_name(AsciiString::from(&list_key)));
        list.add_object_type(AsciiString::from(object_type.as_str()));
        engine.set_object_types(list_key, list);
        log::debug!("Adding '{}' to object list '{}'", object_type, list_name);
        Ok(ScriptActionResult::Success)
    }

    pub(crate) fn do_object_list_remove_object_type(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let list_name = self.get_string_param(action, 0)?;
        let object_type = self.get_string_param(action, 1)?;
        let engine = self.context.borrowed_engine();
        if let Some(mut list) = engine.get_object_types(&list_name) {
            list.remove_object_type(&AsciiString::from(object_type.as_str()));
            engine.set_object_types(list_name.to_string(), list);
        }
        log::debug!(
            "Removing '{}' from object list '{}'",
            object_type,
            list_name
        );
        Ok(ScriptActionResult::Success)
    }

    pub(crate) fn do_object_allow_bonuses(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let allow = self.get_int_param(action, 0)? != 0;
        let _ = self.context.with_engine_mut(|engine| {
            engine.set_objects_should_receive_difficulty_bonus(allow);
        });
        log::debug!("Object allow bonuses: {}", allow);
        Ok(ScriptActionResult::Success)
    }

    pub(crate) fn do_delete_all_unmanned(
        &mut self,
        _action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        if OBJECT_REGISTRY.is_empty() {
            return Ok(ScriptActionResult::Success);
        }
        let mut to_destroy = Vec::new();
        for obj_id in OBJECT_REGISTRY.get_all_object_ids() {
            let obj = match OBJECT_REGISTRY.get_object(obj_id) {
                Some(v) => v,
                None => continue,
            };
            let guard = match obj.read() {
                Ok(v) => v,
                Err(_) => continue,
            };
            if true {
                if guard.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned) {
                    to_destroy.push(guard.get_id());
                }
            }
        }
        if !to_destroy.is_empty() {
            if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
                for obj_id in to_destroy {
                    logic.destroy_object(obj_id);
                }
            }
        }
        log::debug!("Deleting all unmanned");
        Ok(ScriptActionResult::Success)
    }

    pub(crate) fn do_scripting_override_hulk_lifetime(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let frames = generals_sim::scripting::script_hulk_lifetime_frames(action)?;
        TheGameLogic::set_hulk_max_lifetime_override(frames);
        Ok(ScriptActionResult::Success)
    }
}
