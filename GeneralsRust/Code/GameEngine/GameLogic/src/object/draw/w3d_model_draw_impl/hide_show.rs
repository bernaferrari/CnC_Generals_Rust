
fn muzzle_flash_sub_object_name(prefix: &str, barrel_index: usize) -> String {
    // C++ hides `Get_Sub_Object_On_Bone(muzzleFlashBone)` only. The numbered
    // mesh is that child. The bare prefix is a different sub-object.
    format!("{prefix}{:02}", barrel_index + 1)
}

impl W3DModelDraw {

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
}
