/// Compose authored ConditionState HideShowVec with runtime `m_subObjectVec` overrides.
///
/// C++ `doHideShowSubObjs` applies the state's list first, then if `m_subObjectVec`
/// is non-empty calls `updateSubObjects()` so UpgradeSubObject / A10 payload wins.
fn compose_hide_show_list(
    state_list: &[HideShowSubObjInfo],
    overrides: &[HideShowSubObjInfo],
) -> Vec<HideShowSubObjInfo> {
    let mut composed = state_list.to_vec();
    for override_entry in overrides {
        let key = override_entry.sub_obj_name.as_str();
        if key.is_empty() {
            continue;
        }
        if let Some(index) = composed.iter().position(|entry| {
            entry
                .sub_obj_name
                .as_str()
                .eq_ignore_ascii_case(key)
        }) {
            composed.remove(index);
        }
        // C++ applies the whole state list, then m_subObjectVec. Last write
        // wins, including bone children of this name, so the override must
        // sit after every state entry.
        composed.push(override_entry.clone());
    }
    composed
}

fn muzzle_flash_sub_object_name(prefix: &str, barrel_index: usize) -> String {
    // C++ hides `Get_Sub_Object_On_Bone(muzzleFlashBone)` only. The numbered
    // mesh is that child. The bare prefix is a different sub-object.
    format!("{prefix}{:02}", barrel_index + 1)
}

impl W3DModelDraw {
    fn composed_sub_object_visibility(&self) -> Vec<HideShowSubObjInfo> {
        let state = self.current_state();
        let state_list = state.as_ref().map(|state| state.hide_show_list.as_slice()).unwrap_or(&[]);
        let clip: Vec<HideShowSubObjInfo> =
            self.projectile_clip_hides.iter().flatten().cloned().collect();
        let with_clip = compose_hide_show_list(state_list, &clip);
        let with_unsaved = compose_hide_show_list(&with_clip, &self.unsaved_subobject_hides);
        let with_saved = compose_hide_show_list(&with_unsaved, &self.sub_object_vec);
        compose_hide_show_list(&with_saved, &self.muzzle_flash_hides)
    }

    fn note_muzzle_flash(&mut self, name: &str, show: bool) {
        let key = name.to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        if let Some(entry) = self.muzzle_flash_hides.iter_mut().find(|entry| {
            entry.sub_obj_name.as_str().eq_ignore_ascii_case(&key)
        }) {
            entry.hide = !show;
            self.sub_objects_dirty = true;
            return;
        }
        self.muzzle_flash_hides.push(HideShowSubObjInfo {
            sub_obj_name: AsciiString::from(key.as_str()),
            hide: !show,
        });
        self.sub_objects_dirty = true;
    }

    fn hide_all_muzzle_flashes(&mut self) {
        let names = {
            let Some(state) = self.current_state() else {
                return;
            };
            if !state.barrels_are_valid() {
                return;
            }
            let mut names = Vec::new();
            for wslot in 0..WEAPONSLOT_COUNT {
                let prefix = state.weapon_muzzle_flash[wslot].as_str();
                if prefix.is_empty() {
                    continue;
                }
                for (barrel_index, barrel) in state.weapon_barrels[wslot].iter().enumerate() {
                    if barrel.muzzle_flash_bone != 0 {
                        names.push(muzzle_flash_sub_object_name(prefix, barrel_index));
                    }
                }
            }
            names
        };
        self.muzzle_flash_hides.clear();
        for name in names {
            self.note_muzzle_flash(&name, false);
        }
    }

    fn set_muzzle_flash_hidden(&mut self, slot: usize, barrel_index: usize, hidden: bool) {
        let name = {
            let Some(state) = self.current_state() else {
                return;
            };
            let prefix = state.weapon_muzzle_flash[slot].as_str();
            if prefix.is_empty() {
                return;
            }
            muzzle_flash_sub_object_name(prefix, barrel_index)
        };
        self.note_muzzle_flash(&name, !hidden);
    }
}
