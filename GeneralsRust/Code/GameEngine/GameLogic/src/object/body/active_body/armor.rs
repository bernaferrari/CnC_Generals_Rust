use super::*;

impl ActiveBody {
    /// Validate armor and damage FX against the active template.
    ///
    /// `&mut self` because C++ `m_curArmor` is a plain member. `estimate_damage`
    /// is `&self` (trait / C++ const) and resolves a temporary armor instead.
    pub(super) fn validate_armor_and_damage_fx(&mut self) -> BodyResult<()> {
        if !self.state.armor_flags_dirty && self.armor.template().is_some() {
            return Ok(());
        }

        // Retain the exact selected flags for cache publication, but only on
        // the dirty path that actually resolves a new armor choice.
        let flags = self.state.armor_set_flags.clone();
        let (desired_armor_name, damage_fx_name) = self.with_module_data(|data| {
            Self::resolve_armor_choice(
                self.engine_template.as_ref(),
                &flags,
                data.default_armor_template.as_ref(),
            )
        });

        self.apply_named_armor(desired_armor_name)?;

        if let Some(fx_name) = &damage_fx_name {
            let missing = match &self.definitions {
                Some(definitions) => definitions.damage_fx(fx_name.as_str()).is_none(),
                None => get_damage_fx_store()
                    .map(|store| store.find_damage_fx(fx_name.as_str()).is_none())
                    .unwrap_or(true),
            };
            if missing {
                log::trace!(
                    "Missing damage FX '{}' referenced by armor template",
                    fx_name.as_str()
                );
            }
        }

        {
            let state = &mut self.state;
            state.resolved_armor_flags = flags;
            state.armor_flags_dirty = false;
            state.current_damage_fx_name = damage_fx_name;
        }

        Ok(())
    }

    /// Armor name and damage-FX name C++ `validateArmorAndDamageFX` would install.
    pub(super) fn resolve_armor_choice(
        engine_template: Option<&Arc<dyn ThingTemplate>>,
        flags: &ArmorSetBitFlags,
        default_name: Option<&AsciiString>,
    ) -> (Option<AsciiString>, Option<AsciiString>) {
        let mut desired_armor_name: Option<AsciiString> = None;
        let mut damage_fx_name: Option<AsciiString> = None;

        if let Some(template) = engine_template {
            if let Some(set) = template.find_armor_template_set(flags) {
                // C++ ActiveBody.cpp:249-256. A set with no armor template
                // clears m_curArmor. Do not substitute the module default.
                desired_armor_name = set
                    .armor_template_name()
                    .map(|s| AsciiString::from(s.as_str()));
                damage_fx_name = set.damage_fx_name().map(|s| AsciiString::from(s.as_str()));
                return (desired_armor_name, damage_fx_name);
            }
        }

        if desired_armor_name.is_none() {
            desired_armor_name = default_name.cloned();
        }

        (desired_armor_name, damage_fx_name)
    }

    /// Borrow the current armor when valid, or resolve the same temporary armor
    /// `validate_armor_and_damage_fx` would store without mutating the cache.
    /// Used by the immutable `estimate_damage` path.
    pub(super) fn armor_resolved_for_read(&self) -> BodyResult<Cow<'_, Armor>> {
        if !self.state.armor_flags_dirty && self.armor.template().is_some() {
            return Ok(Cow::Borrowed(&self.armor));
        }
        let (name, _) = self.with_module_data(|data| {
            Self::resolve_armor_choice(
                self.engine_template.as_ref(),
                &self.state.armor_set_flags,
                data.default_armor_template.as_ref(),
            )
        });
        match name {
            Some(armor_name) => {
                let template = self
                    .find_armor_template(&armor_name)
                    .ok_or(BodyError::ArmorTemplateNotFound(armor_name))?;
                Ok(Cow::Owned(Armor::from_template(template)))
            }
            None => Ok(Cow::Owned(Armor::default())),
        }
    }

    /// Replace the current armor with the template referenced by name.
    pub fn set_armor_by_name(&mut self, name: AsciiString) -> BodyResult<()> {
        self.apply_named_armor(Some(name))?;
        {
            let state = &mut self.state;
            state.resolved_armor_flags = state.armor_set_flags.clone();
            state.armor_flags_dirty = false;
            state.current_damage_fx_name = None;
        }
        Ok(())
    }

    /// Replace the current armor with an explicit template reference.
    pub fn set_armor_template(&mut self, template: Arc<ArmorTemplate>) -> BodyResult<()> {
        self.apply_armor_template(template, None)?;
        {
            let state = &mut self.state;
            state.resolved_armor_flags = state.armor_set_flags.clone();
            state.armor_flags_dirty = false;
            state.current_damage_fx_name = None;
        }
        self.armor_template_name = None;
        Ok(())
    }

    fn apply_armor_template(
        &mut self,
        template: Arc<ArmorTemplate>,
        name: Option<AsciiString>,
    ) -> BodyResult<()> {
        self.armor = Armor::from_template(template);
        if let Some(name) = name {
            self.armor_template_name = Some(name);
        }
        Ok(())
    }

    fn apply_named_armor(&mut self, name: Option<AsciiString>) -> BodyResult<()> {
        if let Some(armor_name) = &name {
            let template = self
                .find_armor_template(armor_name)
                .ok_or_else(|| BodyError::ArmorTemplateNotFound(armor_name.clone()))?;
            self.apply_armor_template(template, Some(armor_name.clone()))
        } else {
            self.armor.clear();
            self.armor_template_name = None;
            Ok(())
        }
    }

    fn find_armor_template(&self, name: &AsciiString) -> Option<Arc<ArmorTemplate>> {
        if let Some(definitions) = &self.definitions {
            return definitions.armor(name.as_str());
        }
        let world = match &self.armor_world {
            Some(owner) => owner.upgrade()?,
            // Detached compatibility bodies can be created before admission.
            None => try_active_services()?,
        };
        find_armor_for_body(&world, name)
    }

    pub(super) fn adjust_damage_by_armor(&self, damage_type: DamageType, amount: f32) -> f32 {
        // C++ ArmorTemplate::adjustDamage multiplies, then clamps < 0 to 0.
        // Returning early kept healing amounts negative and skipped that clamp.
        // Poison used to skip armor and return `amount` unchanged (a fake
        // unarmored result). The armor value is owned, so this is the real one.
        self.armor.adjust_damage(damage_type, amount)
    }

    /// Retrieve the name of the currently applied armor template, if any.
    pub fn current_armor_template_name(&self) -> Option<AsciiString> {
        self.armor_template_name.clone()
    }

    /// Retrieve the active damage FX name, if any.
    pub fn current_damage_fx_name(&self) -> Option<AsciiString> {
        self.state.current_damage_fx_name.clone()
    }
}
